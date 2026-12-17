use crate::audio::resample::{f32_to_i16, VadChunk};
use crate::db::{Database, TranscriptSegment};
use crate::error::{AppError, AppResult};
use crate::export::{sync_to_obsidian, sync_to_obsidian_with_previous_title};
use crate::llm::client::{complete_chat_once, stream_chat_completion_cancelable, StreamRegistry};
use crate::llm::prompts::{
    build_enhance_messages, build_title_messages, is_default_meeting_title, sanitize_generated_title,
};
use crate::models::manager::{
    resolve_best_live_whisper_model, resolve_whisper_cli, resolve_whisper_server,
};
use crate::security::enforce_network_policy;
use crate::stt::align::{
    is_mic_echo_bleed, merge_channel_transcripts_with_mic_diarization, DiarizedTurn,
    RawTranscriptPiece,
};
use crate::stt::diarization::{diarize_wav_local, is_local_diarization_ready};
use crate::stt::gemini::transcribe_wav_gemini;
use crate::stt::local_whisper::{
    build_whisper_prompt, encode_f32_mono_wav_bytes, split_stereo_wav_channels,
    transcribe_wav_local_vad, transcribe_wav_local_with_prompt,
};
use crate::stt::openai_compat::{
    transcribe_wav_openai_compat, transcribe_wav_openai_compat_with_prompt,
};
use crate::stt::whisper_server::WhisperServerHandle;
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionProgressPayload {
    pub meeting_id: String,
    pub stage: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSttStatusPayload {
    pub meeting_id: String,
    pub status: String, // "active" | "warning" | "error"
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoEnhanceStatusPayload {
    pub meeting_id: String,
    pub stream_id: String,
    pub status: String, // "started" | "completed" | "cancelled" | "error"
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingUpdatedPayload {
    pub meeting_id: String,
    pub reason: String,
    pub title: Option<String>,
}

fn write_mono_chunk_wav(path: &Path, samples: &[f32]) -> AppResult<()> {
    let spec = WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer =
        WavWriter::create(path, spec).map_err(|e| AppError::Audio(e.to_string()))?;
    for s in samples {
        writer
            .write_sample(f32_to_i16(*s))
            .map_err(|e| AppError::Audio(e.to_string()))?;
    }
    writer
        .finalize()
        .map_err(|e| AppError::Audio(e.to_string()))?;
    Ok(())
}

fn append_tail(tail: &mut String, addition: &str) {
    let t = addition.trim();
    if t.is_empty() {
        return;
    }
    if !tail.is_empty() {
        tail.push(' ');
    }
    tail.push_str(t);
    let count = tail.chars().count();
    if count > 160 {
        *tail = tail.chars().skip(count - 160).collect();
    }
}

/// Consumes VAD chunks during live recording, transcribes them in near real-time using persistent
/// `whisper-server` (with `whisper-cli` fallback) or the configured 3rd-party STT, persists
/// `pass = 'live'` segments, and emits `transcript-segment`.
pub fn spawn_live_stt_worker(
    app: AppHandle,
    db: Arc<Database>,
    app_data_dir: PathBuf,
    meeting_id: String,
    mut rx: mpsc::UnboundedReceiver<VadChunk>,
) {
    tauri::async_runtime::spawn(async move {
        let tmp_dir = app_data_dir.join("tmp_live");
        let _ = std::fs::create_dir_all(&tmp_dir);
        let mut warned_missing_local = false;
        let mut server: Option<WhisperServerHandle> = None;
        let mut server_attempted_model: Option<String> = None;
        let mut prev_mic_tail = String::new();
        let mut prev_sys_tail = String::new();
        let mut recent_sys_pieces: VecDeque<RawTranscriptPiece> = VecDeque::with_capacity(24);

        while let Some(first_chunk) = rx.recv().await {
            let mut pending = vec![first_chunk];
            while let Ok(newer) = rx.try_recv() {
                pending.push(newer);
            }

            // If a persistent server is running, keep up unless backlog > 4; on CLI fallback keep newest.
            if server.is_some() {
                if pending.len() > 4 {
                    let keep_from = pending.len() - 2;
                    pending = pending.split_off(keep_from);
                }
            } else if pending.len() > 2 {
                let last = pending.pop().unwrap();
                pending = vec![last];
            }

            // Process system chunks before mic chunks so recent_sys_pieces is populated for echo filtering.
            pending.sort_by_key(|c| if c.channel == "system" { 0u8 } else { 1u8 });

            for chunk in pending {
                let Ok(settings) = db.get_settings() else {
                    continue;
                };
                let Ok(meeting) = db.get_meeting(&meeting_id) else {
                    return;
                };
                let strict_local = settings.strict_local_only || meeting.local_only;
                let use_local_live =
                    settings.live_stt_use_local || settings.stt_provider == "local" || strict_local;

                let channel_tail = if chunk.channel == "mic" {
                    &prev_mic_tail
                } else {
                    &prev_sys_tail
                };
                let prompt = build_whisper_prompt(&settings.stt_prompt, channel_tail);

                let pieces_res = if use_local_live {
                    let has_cli = resolve_whisper_cli(&app_data_dir).is_some();
                    let has_server_bin = resolve_whisper_server(&app_data_dir).is_some();
                    let best_model = resolve_best_live_whisper_model(
                        &app_data_dir,
                        &settings.stt_live_model,
                        &settings.stt_model,
                    );

                    match best_model {
                        Some(model_id) if has_server_bin || has_cli => {
                            let need_start = has_server_bin
                                && server
                                    .as_mut()
                                    .map(|s| !s.is_alive() || s.model_id() != model_id)
                                    .unwrap_or(true)
                                && server_attempted_model.as_deref() != Some(model_id.as_str());

                            if need_start {
                                drop(server.take());
                                server_attempted_model = Some(model_id.clone());
                                match WhisperServerHandle::start(&app_data_dir, &model_id).await {
                                    Ok(srv) => {
                                        let backend = if srv.using_gpu() {
                                            "GPU server"
                                        } else {
                                            "CPU server"
                                        };
                                        let _ = app.emit(
                                            "live-stt-status",
                                            LiveSttStatusPayload {
                                                meeting_id: meeting_id.clone(),
                                                status: "active".into(),
                                                message: format!("Live captions: {model_id} ({backend})"),
                                            },
                                        );
                                        server = Some(srv);
                                    }
                                    Err(_) => {
                                        // Falls back to whisper-cli for this recording session
                                    }
                                }
                            }

                            if let Some(ref srv) = server {
                                match encode_f32_mono_wav_bytes(&chunk.samples, 16_000) {
                                    Ok(wav_bytes) => {
                                        srv.transcribe_wav_bytes(
                                            wav_bytes,
                                            &meeting.language,
                                            &prompt,
                                        )
                                        .await
                                    }
                                    Err(e) => Err(e),
                                }
                            } else if has_cli {
                                let chunk_wav = tmp_dir.join(format!("{}.wav", Uuid::new_v4()));
                                if write_mono_chunk_wav(&chunk_wav, &chunk.samples).is_err() {
                                    continue;
                                }
                                let data_dir_clone = app_data_dir.clone();
                                let wav_clone = chunk_wav.clone();
                                let lang = meeting.language.clone();
                                let prompt_c = prompt.clone();
                                let res = tokio::task::spawn_blocking(move || {
                                    transcribe_wav_local_with_prompt(
                                        &data_dir_clone,
                                        &wav_clone,
                                        &model_id,
                                        &lang,
                                        Some(&prompt_c),
                                    )
                                })
                                .await
                                .unwrap_or_else(|e| Err(AppError::Stt(e.to_string())));
                                let _ = std::fs::remove_file(&chunk_wav);
                                res
                            } else {
                                Err(AppError::Stt("Failed to start whisper-server".into()))
                            }
                        }
                        _ => {
                            if !warned_missing_local {
                                warned_missing_local = true;
                                let _ = app.emit(
                                    "live-stt-status",
                                    LiveSttStatusPayload {
                                        meeting_id: meeting_id.clone(),
                                        status: "warning".into(),
                                        message: "Live local Whisper runtime/model not installed. Open Models to install the Whisper runtime and a model for real-time captions; full transcription will run when recording stops.".into(),
                                    },
                                );
                            }
                            continue;
                        }
                    }
                } else {
                    let chunk_wav = tmp_dir.join(format!("{}.wav", Uuid::new_v4()));
                    if write_mono_chunk_wav(&chunk_wav, &chunk.samples).is_err() {
                        continue;
                    }
                    let res = if settings.stt_provider == "gemini" {
                        transcribe_wav_gemini(
                            &settings.stt_base_url,
                            &settings.stt_model,
                            &chunk_wav,
                            &meeting.language,
                            strict_local,
                            None,
                        )
                        .await
                        .map(|r| r.pieces)
                    } else {
                        transcribe_wav_openai_compat(
                            &settings.stt_base_url,
                            &settings.stt_model,
                            &chunk_wav,
                            &meeting.language,
                            strict_local,
                        )
                        .await
                    };
                    let _ = std::fs::remove_file(&chunk_wav);
                    res
                };

                match pieces_res {
                    Ok(pieces) => {
                        let speaker_key = if chunk.channel == "mic" {
                            "you"
                        } else {
                            "remote_0"
                        };
                        let default_name = if chunk.channel == "mic" {
                            "You"
                        } else {
                            "Remote"
                        };
                        let _ = db.ensure_speaker(&meeting_id, speaker_key, default_name);

                        for p in pieces {
                            let txt = p.text.trim();
                            if txt.is_empty() {
                                continue;
                            }
                            let abs_start = chunk.start_ms + p.start_ms;
                            let abs_end = chunk.start_ms + p.end_ms.max(p.start_ms + 500);
                            let abs_piece = RawTranscriptPiece {
                                start_ms: abs_start,
                                end_ms: abs_end,
                                text: txt.to_string(),
                            };
                            if chunk.channel == "mic" {
                                if is_mic_echo_bleed(
                                    &abs_piece,
                                    recent_sys_pieces.make_contiguous(),
                                ) {
                                    continue;
                                }
                                append_tail(&mut prev_mic_tail, txt);
                            } else {
                                if recent_sys_pieces.len() >= 24 {
                                    recent_sys_pieces.pop_front();
                                }
                                recent_sys_pieces.push_back(abs_piece);
                                append_tail(&mut prev_sys_tail, txt);
                            }
                            let seg = TranscriptSegment {
                                id: Uuid::new_v4().to_string(),
                                meeting_id: meeting_id.clone(),
                                channel: chunk.channel.clone(),
                                speaker_key: speaker_key.to_string(),
                                start_ms: abs_start,
                                end_ms: abs_end,
                                text: txt.to_string(),
                                is_final: false,
                                pass: "live".into(),
                            };
                            if db.append_segment(&seg).is_ok() {
                                let _ = app.emit("transcript-segment", &seg);
                            }
                        }
                    }
                    Err(e) => {
                        let _ = app.emit(
                            "live-stt-status",
                            LiveSttStatusPayload {
                                meeting_id: meeting_id.clone(),
                                status: "error".into(),
                                message: e.to_string(),
                            },
                        );
                    }
                }
            }
        }
    });
}

/// Runs the post-meeting high-accuracy transcription + multi-speaker diarization pass.
pub async fn run_post_meeting_transcription(
    app: &AppHandle,
    db: &Arc<Database>,
    app_data_dir: &Path,
    meeting_id: &str,
    active_streams: Option<StreamRegistry>,
    allow_post_automation: bool,
) -> AppResult<()> {
    let meeting = db.get_meeting(meeting_id)?;
    let settings = db.get_settings()?;
    let strict_local = settings.strict_local_only || meeting.local_only;

    let audio_path_str = meeting
        .audio_path
        .clone()
        .ok_or_else(|| AppError::Audio("No audio recording found for this meeting.".into()))?;
    let audio_path = PathBuf::from(&audio_path_str);
    if !audio_path.is_file() {
        return Err(AppError::Audio(
            "Audio file is missing on disk (may have been removed by retention policy).".into(),
        ));
    }

    let emit_prog = |stage: &str, message: &str| {
        let _ = app.emit(
            "transcription-progress",
            TranscriptionProgressPayload {
                meeting_id: meeting_id.to_string(),
                stage: stage.to_string(),
                message: message.to_string(),
            },
        );
    };

    db.set_meeting_audio_and_status(meeting_id, None, None, "transcribing")?;
    emit_prog("splitting", "Preparing audio tracks...");

    let work_dir = app_data_dir.join("tmp_pass").join(meeting_id);
    let audio_clone = audio_path.clone();
    let work_clone = work_dir.clone();
    let (mic_wav, sys_wav) =
        tokio::task::spawn_blocking(move || split_stereo_wav_channels(&audio_clone, &work_clone))
            .await
            .map_err(|e| AppError::Stt(e.to_string()))??;

    let use_gemini = settings.stt_provider == "gemini" && !strict_local;
    let use_openai = settings.stt_provider == "openai_compat" && !strict_local;
    let mut local_server = if !use_gemini && !use_openai && (mic_wav.is_some() || sys_wav.is_some()) {
        WhisperServerHandle::start(app_data_dir, &settings.stt_model)
            .await
            .ok()
    } else {
        None
    };

    let mut mic_pieces: Vec<RawTranscriptPiece> = Vec::new();
    let mut mic_turns: Vec<DiarizedTurn> = Vec::new();
    let mut gemini_speaker_names: HashMap<String, String> = HashMap::new();

    if let Some(ref mw) = mic_wav {
        emit_prog("transcribing_mic", "Transcribing your microphone track...");
        if use_gemini {
            let app_c = app.clone();
            let mid_c = meeting_id.to_string();
            let cb = move |msg: &str| {
                let _ = app_c.emit(
                    "transcription-progress",
                    TranscriptionProgressPayload {
                        meeting_id: mid_c.clone(),
                        stage: "transcribing_mic".into(),
                        message: msg.to_string(),
                    },
                );
            };
            let g_res = transcribe_wav_gemini(
                &settings.stt_base_url,
                &settings.stt_model,
                mw,
                &meeting.language,
                strict_local,
                Some(&cb),
            )
            .await?;
            mic_pieces = g_res.pieces;
            if sys_wav.is_none() {
                mic_turns = g_res.turns;
                for (idx, name) in g_res.speaker_names {
                    gemini_speaker_names.insert(format!("speaker_{idx}"), name);
                }
            }
        } else if use_openai {
            let app_c = app.clone();
            let mid_c = meeting_id.to_string();
            let cb = move |idx: usize, total: usize| {
                if total > 1 {
                    let _ = app_c.emit(
                        "transcription-progress",
                        TranscriptionProgressPayload {
                            meeting_id: mid_c.clone(),
                            stage: "transcribing_mic".into(),
                            message: format!("Transcribing microphone (chunk {idx} of {total})..."),
                        },
                    );
                }
            };
            mic_pieces = transcribe_wav_openai_compat_with_prompt(
                &settings.stt_base_url,
                &settings.stt_model,
                mw,
                &meeting.language,
                &settings.stt_prompt,
                strict_local,
                Some(&cb),
            )
            .await?;
        } else {
            mic_pieces = transcribe_wav_local_vad(
                app_data_dir,
                mw,
                &settings.stt_model,
                &meeting.language,
                &settings.stt_prompt,
                local_server.as_ref(),
            )
            .await?;
        }
    }

    let mut remote_pieces: Vec<RawTranscriptPiece> = Vec::new();
    let mut remote_turns: Vec<DiarizedTurn> = Vec::new();

    if let Some(ref sw) = sys_wav {
        emit_prog(
            "transcribing_remote",
            "Transcribing remote audio track...",
        );
        if use_gemini {
            let app_c = app.clone();
            let mid_c = meeting_id.to_string();
            let cb = move |msg: &str| {
                let _ = app_c.emit(
                    "transcription-progress",
                    TranscriptionProgressPayload {
                        meeting_id: mid_c.clone(),
                        stage: "transcribing_remote".into(),
                        message: msg.to_string(),
                    },
                );
            };
            let g_res = transcribe_wav_gemini(
                &settings.stt_base_url,
                &settings.stt_model,
                sw,
                &meeting.language,
                strict_local,
                Some(&cb),
            )
            .await?;
            remote_pieces = g_res.pieces;
            remote_turns = g_res.turns;
            for (idx, name) in g_res.speaker_names {
                gemini_speaker_names.insert(format!("remote_{idx}"), name);
            }
        } else if use_openai {
            let app_c = app.clone();
            let mid_c = meeting_id.to_string();
            let cb = move |idx: usize, total: usize| {
                if total > 1 {
                    let _ = app_c.emit(
                        "transcription-progress",
                        TranscriptionProgressPayload {
                            meeting_id: mid_c.clone(),
                            stage: "transcribing_remote".into(),
                            message: format!("Transcribing remote audio (chunk {idx} of {total})..."),
                        },
                    );
                }
            };
            remote_pieces = transcribe_wav_openai_compat_with_prompt(
                &settings.stt_base_url,
                &settings.stt_model,
                sw,
                &meeting.language,
                &settings.stt_prompt,
                strict_local,
                Some(&cb),
            )
            .await?;
        } else {
            remote_pieces = transcribe_wav_local_vad(
                app_data_dir,
                sw,
                &settings.stt_model,
                &meeting.language,
                &settings.stt_prompt,
                local_server.as_ref(),
            )
            .await?;
        }
    }

    // Release local Whisper server VRAM/RAM before running diarization
    drop(local_server.take());

    if !use_gemini && settings.diarization_enabled {
        let diarize_target = if let Some(ref sw) = sys_wav {
            Some((sw, true))
        } else if let Some(ref mw) = mic_wav {
            Some((mw, false))
        } else {
            None
        };

        if let Some((target_wav, is_remote)) = diarize_target {
            if !is_local_diarization_ready(app_data_dir) {
                emit_prog(
                    "warning",
                    "Speaker diarization skipped: install sherpa-onnx runtime and diarization models in Models.",
                );
            } else {
                emit_prog("diarizing", "Identifying speakers locally...");
                let data_dir = app_data_dir.to_path_buf();
                let wav_clone = target_wav.clone();
                match tokio::task::spawn_blocking(move || diarize_wav_local(&data_dir, &wav_clone))
                    .await
                    .map_err(|e| AppError::Stt(e.to_string()))?
                {
                    Ok(turns) => {
                        if is_remote {
                            remote_turns = turns;
                        } else {
                            mic_turns = turns;
                        }
                    }
                    Err(e) => {
                        emit_prog("warning", &format!("Speaker diarization failed: {e}"));
                    }
                }
            }
        }
    }

    let remote_channel = if meeting.source_type == "import" {
        "import"
    } else {
        "system"
    };

    let (mut speakers, merged) = merge_channel_transcripts_with_mic_diarization(
        meeting_id,
        &mic_pieces,
        &mic_turns,
        &remote_pieces,
        &remote_turns,
        remote_channel,
    );

    if !gemini_speaker_names.is_empty() {
        for (key, name) in &mut speakers {
            if let Some(g_name) = gemini_speaker_names.get(key) {
                *name = g_name.clone();
            }
        }
    }

    db.replace_final_segments(meeting_id, &speakers, &merged)?;
    db.set_meeting_audio_and_status(meeting_id, None, None, "ready")?;

    if settings.audio_retention == "after_transcription" {
        let _ = std::fs::remove_file(&audio_path);
        db.clear_meeting_audio(meeting_id)?;
    }
    let _ = std::fs::remove_dir_all(&work_dir);

    emit_prog("completed", "Transcription & diarization complete");
    let _ = app.emit("transcription-complete", meeting_id);

    if !settings.obsidian_vault_path.trim().is_empty() {
        if let Ok(fresh) = db.get_meeting(meeting_id) {
            let _ = sync_to_obsidian(&fresh, &settings.obsidian_vault_path);
        }
    }

    if allow_post_automation {
        let app_c = app.clone();
        let db_c = db.clone();
        let streams_c = active_streams;
        let mid_c = meeting_id.to_string();
        tauri::async_runtime::spawn(async move {
            run_post_meeting_automation(app_c, db_c, streams_c, mid_c).await;
        });
    }

    Ok(())
}

async fn run_post_meeting_automation(
    app: AppHandle,
    db: Arc<Database>,
    active_streams: Option<StreamRegistry>,
    meeting_id: String,
) {
    let Ok(meeting) = db.get_meeting(&meeting_id) else {
        return;
    };
    let Ok(settings) = db.get_settings() else {
        return;
    };
    if meeting.segments.is_empty() || settings.llm_model.trim().is_empty() {
        return;
    }

    let strict_local = settings.strict_local_only || meeting.local_only;
    if enforce_network_policy(&settings.llm_base_url, strict_local).is_err() {
        return;
    }

    // 1. Auto-enhance notes
    if settings.auto_enhance_after_transcription {
        if let Ok(template) = db.get_template(&meeting.template_id) {
            let stream_id = format!("auto-enh-{}", Uuid::new_v4());
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            if let Some(ref reg) = active_streams {
                reg.lock().unwrap().insert(stream_id.clone(), tx);
            }

            let _ = app.emit(
                "auto-enhance-status",
                AutoEnhanceStatusPayload {
                    meeting_id: meeting_id.clone(),
                    stream_id: stream_id.clone(),
                    status: "started".into(),
                    message: None,
                },
            );

            let messages = build_enhance_messages(&meeting, &template);
            let res = stream_chat_completion_cancelable(
                &app,
                &stream_id,
                &meeting_id,
                &settings.llm_base_url,
                &settings.llm_model,
                messages,
                strict_local,
                Some(rx),
            )
            .await;

            if let Some(ref reg) = active_streams {
                reg.lock().unwrap().remove(&stream_id);
            }

            match res {
                Ok(generated) if !generated.trim().is_empty() => {
                    if let Ok(updated) = db.update_meeting_fields(
                        &meeting_id,
                        None,
                        None,
                        Some(generated),
                        None,
                        None,
                        None,
                        None,
                        None,
                    ) {
                        if !settings.obsidian_vault_path.trim().is_empty() {
                            let _ = sync_to_obsidian(&updated, &settings.obsidian_vault_path);
                        }
                        let _ = app.emit(
                            "auto-enhance-status",
                            AutoEnhanceStatusPayload {
                                meeting_id: meeting_id.clone(),
                                stream_id: stream_id.clone(),
                                status: "completed".into(),
                                message: None,
                            },
                        );
                        let _ = app.emit(
                            "meeting-updated",
                            MeetingUpdatedPayload {
                                meeting_id: meeting_id.clone(),
                                reason: "auto-enhance".into(),
                                title: None,
                            },
                        );
                    }
                }
                Ok(_) => {
                    let _ = app.emit(
                        "auto-enhance-status",
                        AutoEnhanceStatusPayload {
                            meeting_id: meeting_id.clone(),
                            stream_id,
                            status: "completed".into(),
                            message: None,
                        },
                    );
                }
                Err(AppError::Cancelled) => {
                    let _ = app.emit(
                        "auto-enhance-status",
                        AutoEnhanceStatusPayload {
                            meeting_id: meeting_id.clone(),
                            stream_id,
                            status: "cancelled".into(),
                            message: None,
                        },
                    );
                }
                Err(e) => {
                    let _ = app.emit(
                        "auto-enhance-status",
                        AutoEnhanceStatusPayload {
                            meeting_id: meeting_id.clone(),
                            stream_id,
                            status: "error".into(),
                            message: Some(e.to_string()),
                        },
                    );
                }
            }
        }
    }

    // 2. Auto-generate title if still using a default placeholder title
    if settings.auto_title_enabled {
        let Ok(latest) = db.get_meeting(&meeting_id) else {
            return;
        };
        if !is_default_meeting_title(&latest.title) {
            return;
        }
        let messages = build_title_messages(&latest);
        if let Ok(raw_title) = complete_chat_once(
            &settings.llm_base_url,
            &settings.llm_model,
            messages,
            strict_local,
        )
        .await
        {
            if let Some(clean_title) = sanitize_generated_title(&raw_title) {
                let Ok(rechecked) = db.get_meeting(&meeting_id) else {
                    return;
                };
                if !is_default_meeting_title(&rechecked.title) {
                    return;
                }
                let old_title = rechecked.title.clone();
                if let Ok(updated) = db.update_meeting_fields(
                    &meeting_id,
                    Some(clean_title.clone()),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                ) {
                    if !settings.obsidian_vault_path.trim().is_empty() {
                        let _ = sync_to_obsidian_with_previous_title(
                            &updated,
                            &settings.obsidian_vault_path,
                            Some(&old_title),
                        );
                    }
                    let _ = app.emit(
                        "meeting-updated",
                        MeetingUpdatedPayload {
                            meeting_id: meeting_id.clone(),
                            reason: "auto-title".into(),
                            title: Some(clean_title),
                        },
                    );
                }
            }
        }
    }
}
