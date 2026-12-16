use crate::audio::resample::{f32_to_i16, VadChunk};
use crate::db::{Database, TranscriptSegment};
use crate::error::{AppError, AppResult};
use crate::models::manager::{resolve_best_live_whisper_model, resolve_whisper_cli};
use crate::stt::align::{merge_channel_transcripts, DiarizedTurn, RawTranscriptPiece};
use crate::stt::diarization::diarize_wav_local;
use crate::stt::gemini::transcribe_wav_gemini;
use crate::stt::local_whisper::{split_stereo_wav_channels, transcribe_wav_local};
use crate::stt::openai_compat::{
    transcribe_wav_openai_compat, transcribe_wav_openai_compat_with_progress,
};
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Serialize;
use std::collections::HashMap;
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

/// Consumes VAD chunks during live recording, transcribes them in near real-time using local Whisper
/// (or the configured 3rd-party STT), persists `pass = 'live'` segments, and emits `transcript-segment`.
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

        while let Some(mut chunk) = rx.recv().await {
            // If CPU falls behind on bursts, drop stale excess chunks so live transcript stays near real-time.
            let mut skipped = 0;
            while skipped < 2 {
                match rx.try_recv() {
                    Ok(newer) => {
                        chunk = newer;
                        skipped += 1;
                    }
                    Err(_) => break,
                }
            }

            let Ok(settings) = db.get_settings() else {
                continue;
            };
            let Ok(meeting) = db.get_meeting(&meeting_id) else {
                break;
            };
            let strict_local = settings.strict_local_only || meeting.local_only;
            let use_local_live =
                settings.live_stt_use_local || settings.stt_provider == "local" || strict_local;

            let chunk_wav = tmp_dir.join(format!("{}.wav", Uuid::new_v4()));
            if write_mono_chunk_wav(&chunk_wav, &chunk.samples).is_err() {
                continue;
            }

            let pieces_res = if use_local_live {
                let has_cli = resolve_whisper_cli(&app_data_dir).is_some();
                let best_model = resolve_best_live_whisper_model(
                    &app_data_dir,
                    &settings.stt_live_model,
                    &settings.stt_model,
                );
                match (has_cli, best_model) {
                    (true, Some(model_id)) => {
                        let data_dir_clone = app_data_dir.clone();
                        let wav_clone = chunk_wav.clone();
                        let lang = meeting.language.clone();
                        tokio::task::spawn_blocking(move || {
                            transcribe_wav_local(&data_dir_clone, &wav_clone, &model_id, &lang)
                        })
                        .await
                        .unwrap_or_else(|e| Err(AppError::Stt(e.to_string())))
                    }
                    _ => {
                        if !warned_missing_local {
                            warned_missing_local = true;
                            let _ = app.emit(
                                "live-stt-status",
                                LiveSttStatusPayload {
                                    meeting_id: meeting_id.clone(),
                                    status: "warning".into(),
                                    message: "Live local Whisper runtime/model not installed. Open Models to install Whisper Small for real-time captions; full transcription will run when recording stops.".into(),
                                },
                            );
                        }
                        let _ = std::fs::remove_file(&chunk_wav);
                        continue;
                    }
                }
            } else if settings.stt_provider == "gemini" {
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
                        let seg = TranscriptSegment {
                            id: Uuid::new_v4().to_string(),
                            meeting_id: meeting_id.clone(),
                            channel: chunk.channel.clone(),
                            speaker_key: speaker_key.to_string(),
                            start_ms: chunk.start_ms + p.start_ms,
                            end_ms: chunk.start_ms + p.end_ms.max(p.start_ms + 500),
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
    });
}

/// Runs the post-meeting high-accuracy transcription + multi-speaker diarization pass.
pub async fn run_post_meeting_transcription(
    app: &AppHandle,
    db: &Arc<Database>,
    app_data_dir: &Path,
    meeting_id: &str,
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

    let mut mic_pieces: Vec<RawTranscriptPiece> = Vec::new();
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
            mic_pieces = transcribe_wav_gemini(
                &settings.stt_base_url,
                &settings.stt_model,
                mw,
                &meeting.language,
                strict_local,
                Some(&cb),
            )
            .await?
            .pieces;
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
            mic_pieces = transcribe_wav_openai_compat_with_progress(
                &settings.stt_base_url,
                &settings.stt_model,
                mw,
                &meeting.language,
                strict_local,
                Some(&cb),
            )
            .await?;
        } else {
            let data_dir = app_data_dir.to_path_buf();
            let wav_c = mw.clone();
            let model_c = settings.stt_model.clone();
            let lang_c = meeting.language.clone();
            mic_pieces = tokio::task::spawn_blocking(move || {
                transcribe_wav_local(&data_dir, &wav_c, &model_c, &lang_c)
            })
            .await
            .map_err(|e| AppError::Stt(e.to_string()))??;
        }
    }

    let mut remote_pieces: Vec<RawTranscriptPiece> = Vec::new();
    let mut remote_turns: Vec<DiarizedTurn> = Vec::new();
    let mut gemini_speaker_names: HashMap<String, String> = HashMap::new();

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
            remote_pieces = transcribe_wav_openai_compat_with_progress(
                &settings.stt_base_url,
                &settings.stt_model,
                sw,
                &meeting.language,
                strict_local,
                Some(&cb),
            )
            .await?;
        } else {
            let data_dir = app_data_dir.to_path_buf();
            let wav_c = sw.clone();
            let model_c = settings.stt_model.clone();
            let lang_c = meeting.language.clone();
            remote_pieces = tokio::task::spawn_blocking(move || {
                transcribe_wav_local(&data_dir, &wav_c, &model_c, &lang_c)
            })
            .await
            .map_err(|e| AppError::Stt(e.to_string()))??;
        }

        if !use_gemini && settings.diarization_enabled {
            emit_prog("diarizing", "Identifying speakers locally...");
            let data_dir = app_data_dir.to_path_buf();
            let sw_clone = sw.clone();
            remote_turns =
                tokio::task::spawn_blocking(move || diarize_wav_local(&data_dir, &sw_clone))
                    .await
                    .map_err(|e| AppError::Stt(e.to_string()))?
                    .unwrap_or_default();
        }
    }

    let remote_channel = if meeting.source_type == "import" {
        "import"
    } else {
        "system"
    };

    let (mut speakers, merged) = merge_channel_transcripts(
        meeting_id,
        &mic_pieces,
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
    Ok(())
}
