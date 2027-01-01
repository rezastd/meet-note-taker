use crate::audio::resample::{f32_to_i16, VadChunk};
use crate::db::{AppSettings, Database, MeetingDetail, TranscriptSegment};
use crate::error::{AppError, AppResult};
use crate::export::{sync_to_obsidian, sync_to_obsidian_with_previous_title};
use crate::llm::client::{complete_chat_once, stream_chat_completion_cancelable, StreamRegistry};
use crate::llm::prompts::{
    build_enhance_messages, build_title_messages, is_default_meeting_title,
    sanitize_generated_title,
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
    build_whisper_prompt, encode_f32_mono_wav_bytes, normalize_for_filter,
    split_stereo_wav_channels, transcribe_wav_local_vad, transcribe_wav_local_with_prompt,
};
use crate::stt::openai_compat::transcribe_wav_openai_compat_with_prompt;
use crate::stt::whisper_server::WhisperServerHandle;
use crate::sync::SyncManager;
use crate::ConfigRevisions;
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, watch};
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
    let mut writer = WavWriter::create(path, spec).map_err(|e| AppError::Audio(e.to_string()))?;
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

fn is_redundant_live_repeat(norm_text: &str, abs_start: i64, prev: Option<&(i64, String)>) -> bool {
    let Some((prev_end_ms, prev_norm)) = prev else {
        return false;
    };
    if norm_text.is_empty() || abs_start > *prev_end_ms + 30_000 {
        return false;
    }
    let word_count = norm_text.split_whitespace().count();
    if word_count < 4 && norm_text.len() < 20 {
        return false;
    }
    norm_text == prev_norm
        || (norm_text.contains(prev_norm.as_str()) && prev_norm.len() * 100 >= norm_text.len() * 80)
        || (prev_norm.contains(norm_text) && norm_text.len() * 100 >= prev_norm.len() * 80)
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

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LiveSttConfig {
    use_local_live: bool,
    stt_provider: String,
    stt_base_url: String,
    stt_model: String,
    stt_live_model: String,
    stt_prompt: String,
    strict_local: bool,
    language: String,
    stt_api_key_rev: u64,
}

impl LiveSttConfig {
    fn from_state(settings: &AppSettings, meeting: &MeetingDetail, revs: ConfigRevisions) -> Self {
        let strict_local = settings.strict_local_only || meeting.local_only;
        let use_local_live =
            settings.live_stt_use_local || settings.stt_provider == "local" || strict_local;
        Self {
            use_local_live,
            stt_provider: settings.stt_provider.clone(),
            stt_base_url: settings.stt_base_url.clone(),
            stt_model: settings.stt_model.clone(),
            stt_live_model: settings.stt_live_model.clone(),
            stt_prompt: settings.stt_prompt.clone(),
            strict_local,
            language: meeting.language.clone(),
            stt_api_key_rev: revs.stt_api_key,
        }
    }
}

fn stt_active_status(cfg: &LiveSttConfig, local_label: Option<(&str, &str)>) -> (String, String) {
    if !cfg.use_local_live {
        if cfg.stt_provider == "gemini" {
            return (
                format!("gemini:{}:{}", cfg.stt_base_url, cfg.stt_model),
                format!("Live captions: {} (Gemini)", cfg.stt_model),
            );
        }
        return (
            format!("openai_compat:{}:{}", cfg.stt_base_url, cfg.stt_model),
            format!("Live captions: {} (API)", cfg.stt_model),
        );
    }
    if let Some((model_id, backend)) = local_label {
        return (
            format!("local:{model_id}:{backend}"),
            format!("Live captions: {model_id} ({backend})"),
        );
    }
    (
        format!("local:{}", cfg.stt_live_model),
        format!("Live captions: {} (local)", cfg.stt_live_model),
    )
}

async fn wait_for_stt_config_change(
    config_rx: &mut watch::Receiver<ConfigRevisions>,
    db: &Database,
    meeting_id: &str,
    current: &LiveSttConfig,
) -> bool {
    while config_rx.changed().await.is_ok() {
        let revs = *config_rx.borrow_and_update();
        let Ok(settings) = db.get_settings() else {
            continue;
        };
        let Ok(meeting) = db.get_meeting(meeting_id) else {
            return true;
        };
        if LiveSttConfig::from_state(&settings, &meeting, revs) != *current {
            return true;
        }
    }
    false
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
    mut config_rx: watch::Receiver<ConfigRevisions>,
) {
    tauri::async_runtime::spawn(async move {
        let tmp_dir = app_data_dir.join("tmp_live");
        let _ = std::fs::create_dir_all(&tmp_dir);
        let mut warned_missing_local = false;
        let mut server: Option<WhisperServerHandle> = None;
        let mut server_attempted_model: Option<String> = None;
        let mut last_status_tag: Option<String> = None;
        let mut prev_mic_tail = String::new();
        let mut prev_sys_tail = String::new();
        let mut last_mic_seg: Option<(i64, String)> = None;
        let mut last_sys_seg: Option<(i64, String)> = None;
        let mut recent_sys_pieces: VecDeque<RawTranscriptPiece> = VecDeque::with_capacity(24);

        loop {
            let first_chunk = tokio::select! {
                biased;
                changed = config_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let revs = *config_rx.borrow_and_update();
                    let Ok(settings) = db.get_settings() else {
                        continue;
                    };
                    let Ok(meeting) = db.get_meeting(&meeting_id) else {
                        return;
                    };
                    let cfg = LiveSttConfig::from_state(&settings, &meeting, revs);
                    if !cfg.use_local_live {
                        drop(server.take());
                        server_attempted_model = None;
                        warned_missing_local = false;
                        let (tag, msg) = stt_active_status(&cfg, None);
                        if last_status_tag.as_deref() != Some(tag.as_str()) {
                            last_status_tag = Some(tag);
                            let _ = app.emit(
                                "live-stt-status",
                                LiveSttStatusPayload {
                                    meeting_id: meeting_id.clone(),
                                    status: "active".into(),
                                    message: msg,
                                },
                            );
                        }
                    } else {
                        let best_model = resolve_best_live_whisper_model(
                            &app_data_dir,
                            &settings.stt_live_model,
                            &settings.stt_model,
                        );
                        if let Some(ref srv) = server {
                            if best_model.as_deref() != Some(srv.model_id()) {
                                drop(server.take());
                            }
                        }
                        server_attempted_model = None;
                        warned_missing_local = false;
                    }
                    continue;
                }
                chunk = rx.recv() => {
                    match chunk {
                        Some(c) => c,
                        None => break,
                    }
                }
            };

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
                for _attempt in 0..2 {
                    let revs = *config_rx.borrow_and_update();
                    let Ok(settings) = db.get_settings() else {
                        break;
                    };
                    let Ok(meeting) = db.get_meeting(&meeting_id) else {
                        return;
                    };
                    let cfg = LiveSttConfig::from_state(&settings, &meeting, revs);

                    let channel_tail = if chunk.channel == "mic" {
                        &prev_mic_tail
                    } else {
                        &prev_sys_tail
                    };
                    let glossary = db.list_glossary_terms().unwrap_or_default();
                    let effective_stt_prompt =
                        crate::db::merge_glossary_into_prompt(&settings.stt_prompt, &glossary);
                    let prompt = build_whisper_prompt(&effective_stt_prompt, channel_tail);

                    let mut cancelled_by_config = false;
                    let mut active_status_for_run: Option<(String, String)> = None;

                    let pieces_res = if cfg.use_local_live {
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
                                    tokio::select! {
                                        biased;
                                        changed = wait_for_stt_config_change(&mut config_rx, &db, &meeting_id, &cfg) => {
                                            if changed {
                                                cancelled_by_config = true;
                                            }
                                        }
                                        res = WhisperServerHandle::start(&app_data_dir, &model_id) => {
                                            if let Ok(srv) = res {
                                                let backend = if srv.using_gpu() {
                                                    "GPU server"
                                                } else {
                                                    "CPU server"
                                                };
                                                let (tag, msg) = stt_active_status(&cfg, Some((&model_id, backend)));
                                                if last_status_tag.as_deref() != Some(tag.as_str()) {
                                                    last_status_tag = Some(tag);
                                                    let _ = app.emit(
                                                        "live-stt-status",
                                                        LiveSttStatusPayload {
                                                            meeting_id: meeting_id.clone(),
                                                            status: "active".into(),
                                                            message: msg,
                                                        },
                                                    );
                                                }
                                                server = Some(srv);
                                            }
                                        }
                                    }
                                    if cancelled_by_config {
                                        drop(server.take());
                                        server_attempted_model = None;
                                        warned_missing_local = false;
                                        continue;
                                    }
                                }

                                if let Some(ref srv) = server {
                                    let backend = if srv.using_gpu() {
                                        "GPU server"
                                    } else {
                                        "CPU server"
                                    };
                                    active_status_for_run =
                                        Some(stt_active_status(&cfg, Some((&model_id, backend))));
                                    match encode_f32_mono_wav_bytes(&chunk.samples, 16_000) {
                                        Ok(wav_bytes) => {
                                            tokio::select! {
                                                biased;
                                                changed = wait_for_stt_config_change(&mut config_rx, &db, &meeting_id, &cfg) => {
                                                    if changed {
                                                        cancelled_by_config = true;
                                                    }
                                                    Err(AppError::Cancelled)
                                                }
                                                res = srv.transcribe_wav_bytes(wav_bytes, &meeting.language, &prompt) => res,
                                            }
                                        }
                                        Err(e) => Err(e),
                                    }
                                } else if has_cli {
                                    active_status_for_run =
                                        Some(stt_active_status(&cfg, Some((&model_id, "CLI"))));
                                    let chunk_wav = tmp_dir.join(format!("{}.wav", Uuid::new_v4()));
                                    if write_mono_chunk_wav(&chunk_wav, &chunk.samples).is_err() {
                                        let _ = std::fs::remove_file(&chunk_wav);
                                        break;
                                    }
                                    let data_dir_clone = app_data_dir.clone();
                                    let lang = meeting.language.clone();
                                    let prompt_c = prompt.clone();
                                    let mut handle = tokio::task::spawn_blocking(move || {
                                        let _guard = TempFileGuard(chunk_wav.clone());
                                        transcribe_wav_local_with_prompt(
                                            &data_dir_clone,
                                            &chunk_wav,
                                            &model_id,
                                            &lang,
                                            Some(&prompt_c),
                                        )
                                    });
                                    tokio::select! {
                                        biased;
                                        changed = wait_for_stt_config_change(&mut config_rx, &db, &meeting_id, &cfg) => {
                                            if changed {
                                                cancelled_by_config = true;
                                            }
                                            Err(AppError::Cancelled)
                                        }
                                        res = &mut handle => {
                                            res.unwrap_or_else(|e| Err(AppError::Stt(e.to_string())))
                                        }
                                    }
                                } else {
                                    Err(AppError::Stt("Failed to start whisper-server".into()))
                                }
                            }
                            _ => {
                                if !warned_missing_local {
                                    warned_missing_local = true;
                                    last_status_tag = None;
                                    let _ = app.emit(
                                        "live-stt-status",
                                        LiveSttStatusPayload {
                                            meeting_id: meeting_id.clone(),
                                            status: "warning".into(),
                                            message: "Live local Whisper runtime/model not installed. Open Models to install the Whisper runtime and a model for real-time captions; full transcription will run when recording stops.".into(),
                                        },
                                    );
                                }
                                break;
                            }
                        }
                    } else {
                        drop(server.take());
                        server_attempted_model = None;
                        warned_missing_local = false;
                        active_status_for_run = Some(stt_active_status(&cfg, None));

                        let chunk_wav = tmp_dir.join(format!("{}.wav", Uuid::new_v4()));
                        if write_mono_chunk_wav(&chunk_wav, &chunk.samples).is_err() {
                            let _ = std::fs::remove_file(&chunk_wav);
                            break;
                        }
                        let _guard = TempFileGuard(chunk_wav.clone());

                        tokio::select! {
                            biased;
                            changed = wait_for_stt_config_change(&mut config_rx, &db, &meeting_id, &cfg) => {
                                if changed {
                                    cancelled_by_config = true;
                                }
                                Err(AppError::Cancelled)
                            }
                            res = async {
                                if settings.stt_provider == "gemini" {
                                    transcribe_wav_gemini(
                                        &settings.stt_base_url,
                                        &settings.stt_model,
                                        &chunk_wav,
                                        &meeting.language,
                                        cfg.strict_local,
                                        None,
                                    )
                                    .await
                                    .map(|r| r.pieces)
                                } else {
                                    transcribe_wav_openai_compat_with_prompt(
                                        &settings.stt_base_url,
                                        &settings.stt_model,
                                        &chunk_wav,
                                        &meeting.language,
                                        settings.stt_prompt.trim(),
                                        cfg.strict_local,
                                        None,
                                    )
                                    .await
                                }
                            } => res,
                        }
                    };

                    if cancelled_by_config {
                        drop(server.take());
                        server_attempted_model = None;
                        warned_missing_local = false;
                        continue;
                    }

                    match pieces_res {
                        Ok(pieces) => {
                            if let Some((tag, msg)) = active_status_for_run {
                                if last_status_tag.as_deref() != Some(tag.as_str()) {
                                    last_status_tag = Some(tag);
                                    let _ = app.emit(
                                        "live-stt-status",
                                        LiveSttStatusPayload {
                                            meeting_id: meeting_id.clone(),
                                            status: "active".into(),
                                            message: msg,
                                        },
                                    );
                                }
                            }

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
                                    let norm = normalize_for_filter(txt);
                                    if is_redundant_live_repeat(
                                        &norm,
                                        abs_start,
                                        last_mic_seg.as_ref(),
                                    ) {
                                        if let Some((ref mut prev_end, _)) = last_mic_seg {
                                            *prev_end = (*prev_end).max(abs_end);
                                        }
                                        continue;
                                    }
                                    last_mic_seg = Some((abs_end, norm));
                                    append_tail(&mut prev_mic_tail, txt);
                                } else {
                                    let norm = normalize_for_filter(txt);
                                    if is_redundant_live_repeat(
                                        &norm,
                                        abs_start,
                                        last_sys_seg.as_ref(),
                                    ) {
                                        if let Some((ref mut prev_end, _)) = last_sys_seg {
                                            *prev_end = (*prev_end).max(abs_end);
                                        }
                                        continue;
                                    }
                                    last_sys_seg = Some((abs_end, norm));
                                    if recent_sys_pieces.len() >= 24 {
                                        recent_sys_pieces.pop_front();
                                    }
                                    recent_sys_pieces.push_back(abs_piece);
                                    append_tail(&mut prev_sys_tail, txt);
                                }
                                let corrected =
                                    crate::db::apply_glossary_replacements(txt, &glossary);
                                let seg = TranscriptSegment {
                                    id: Uuid::new_v4().to_string(),
                                    meeting_id: meeting_id.clone(),
                                    channel: chunk.channel.clone(),
                                    speaker_key: speaker_key.to_string(),
                                    start_ms: abs_start,
                                    end_ms: abs_end,
                                    text: corrected,
                                    is_final: false,
                                    pass: "live".into(),
                                };
                                if db.append_segment(&seg).is_ok() {
                                    let _ = app.emit("transcript-segment", &seg);
                                }
                            }
                        }
                        Err(e) => {
                            last_status_tag = None;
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
                    break;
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
    sync_manager: Option<Arc<SyncManager>>,
    allow_post_automation: bool,
) -> AppResult<()> {
    run_post_meeting_transcription_slice(
        app,
        db,
        app_data_dir,
        meeting_id,
        active_streams,
        sync_manager,
        allow_post_automation,
        None,
    )
    .await
}

/// Runs post-meeting transcription + diarization either over the full `meeting.audio_path`
/// (`resume_slice == None`) or incrementally over only a newly recorded resume slice
/// (`resume_slice == Some((part_wav_path, offset_ms))`), appending finalized segments
/// after existing ones and cleaning up the temporary `part_wav_path`.
#[allow(clippy::too_many_arguments)]
pub async fn run_post_meeting_transcription_slice(
    app: &AppHandle,
    db: &Arc<Database>,
    app_data_dir: &Path,
    meeting_id: &str,
    active_streams: Option<StreamRegistry>,
    sync_manager: Option<Arc<SyncManager>>,
    allow_post_automation: bool,
    resume_slice: Option<(PathBuf, i64)>,
) -> AppResult<()> {
    let _part_guard = resume_slice.as_ref().map(|(p, _)| TempFileGuard(p.clone()));
    let meeting = db.get_meeting(meeting_id)?;
    let settings = db.get_settings()?;
    let strict_local = settings.strict_local_only || meeting.local_only;

    let (source_audio_path, full_audio_path, resume_offset_ms) = match resume_slice {
        Some((part_wav, offset_ms)) => {
            if !part_wav.is_file() {
                return Err(AppError::Audio(
                    "Resumed audio slice is missing on disk.".into(),
                ));
            }
            let full_path = meeting.audio_path.as_deref().map(PathBuf::from);
            (part_wav, full_path, Some(offset_ms))
        }
        None => {
            let audio_path_str = meeting.audio_path.clone().ok_or_else(|| {
                AppError::Audio("No audio recording found for this meeting.".into())
            })?;
            let audio_path = PathBuf::from(&audio_path_str);
            if !audio_path.is_file() {
                return Err(AppError::Audio(
                    "Audio file is missing on disk (may have been removed by retention policy)."
                        .into(),
                ));
            }
            (audio_path.clone(), Some(audio_path), None)
        }
    };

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
    let audio_clone = source_audio_path.clone();
    let work_clone = work_dir.clone();
    let (mic_wav, sys_wav) =
        tokio::task::spawn_blocking(move || split_stereo_wav_channels(&audio_clone, &work_clone))
            .await
            .map_err(|e| AppError::Stt(e.to_string()))??;

    let use_gemini = settings.stt_provider == "gemini" && !strict_local;
    let use_openai = settings.stt_provider == "openai_compat" && !strict_local;
    let mut local_server = if !use_gemini && !use_openai && (mic_wav.is_some() || sys_wav.is_some())
    {
        WhisperServerHandle::start(app_data_dir, &settings.stt_model)
            .await
            .ok()
    } else {
        None
    };

    let glossary = db.list_glossary_terms().unwrap_or_default();
    let effective_stt_prompt =
        crate::db::merge_glossary_into_prompt(&settings.stt_prompt, &glossary);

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
                &effective_stt_prompt,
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
                &effective_stt_prompt,
                local_server.as_ref(),
            )
            .await?;
        }
    }

    let mut remote_pieces: Vec<RawTranscriptPiece> = Vec::new();
    let mut remote_turns: Vec<DiarizedTurn> = Vec::new();

    if let Some(ref sw) = sys_wav {
        emit_prog("transcribing_remote", "Transcribing remote audio track...");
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
                            message: format!(
                                "Transcribing remote audio (chunk {idx} of {total})..."
                            ),
                        },
                    );
                }
            };
            remote_pieces = transcribe_wav_openai_compat_with_prompt(
                &settings.stt_base_url,
                &settings.stt_model,
                sw,
                &meeting.language,
                &effective_stt_prompt,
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
                &effective_stt_prompt,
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
        } else {
            mic_wav.as_ref().map(|mw| (mw, false))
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

    let remote_channel = if resume_offset_ms.is_some() || meeting.source_type != "import" {
        "system"
    } else {
        "import"
    };

    let (mut speakers, mut merged) = merge_channel_transcripts_with_mic_diarization(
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

    if !glossary.is_empty() {
        for seg in &mut merged {
            seg.text = crate::db::apply_glossary_replacements(&seg.text, &glossary);
        }
    }

    if let Some(offset_ms) = resume_offset_ms {
        for seg in &mut merged {
            seg.start_ms += offset_ms;
            seg.end_ms += offset_ms;
        }
        db.append_final_segments(meeting_id, &speakers, &merged)?;
    } else {
        db.replace_final_segments(meeting_id, &speakers, &merged)?;
    }

    // Extract/match local speaker voiceprints before audio_retention removes the WAV.
    if crate::models::manager::is_voiceprint_extraction_ready(app_data_dir) {
        let db_vp = db.clone();
        let data_dir_vp = app_data_dir.to_path_buf();
        let mid_vp = meeting_id.to_string();
        let wav_vp = source_audio_path.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let _ = crate::stt::voiceprints::apply_voiceprint_matching(
                &db_vp,
                &data_dir_vp,
                &mid_vp,
                &wav_vp,
            );
        })
        .await;
    }

    db.set_meeting_audio_and_status(meeting_id, None, None, "ready")?;

    if settings.audio_retention == "after_transcription" {
        if let Some(ref audio_path) = full_audio_path {
            let _ = std::fs::remove_file(audio_path);
        }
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
        let data_dir_c = app_data_dir.to_path_buf();
        let streams_c = active_streams;
        let sync_c = sync_manager;
        let mid_c = meeting_id.to_string();
        tauri::async_runtime::spawn(async move {
            run_post_meeting_automation(app_c, db_c, data_dir_c, streams_c, sync_c, mid_c).await;
        });
    }

    Ok(())
}

async fn run_post_meeting_automation(
    app: AppHandle,
    db: Arc<Database>,
    app_data_dir: PathBuf,
    active_streams: Option<StreamRegistry>,
    sync_manager: Option<Arc<SyncManager>>,
    meeting_id: String,
) {
    // Attendee-based speaker naming hints run before LLM post-processing so
    // prompts/export see the resolved names.
    let _ = crate::calendar::apply_attendee_name_hints(&db, &meeting_id);

    run_post_meeting_llm(&app, &db, active_streams, &meeting_id).await;

    // Refresh cross-meeting retrieval chunks now that transcript + any
    // auto-enhanced notes are final (best-effort, blocking embedding inference).
    {
        let db_c = db.clone();
        let dir_c = app_data_dir;
        let mid_c = meeting_id.clone();
        let _ = tokio::task::spawn_blocking(move || {
            crate::llm::library_qa::rebuild_meeting_chunks_by_id(&db_c, &dir_c, &mid_c);
        })
        .await;
    }

    if let Some(sm) = sync_manager {
        sm.schedule_auto_sync(app, db, meeting_id, 0);
    }
}

async fn run_post_meeting_llm(
    app: &AppHandle,
    db: &Arc<Database>,
    active_streams: Option<StreamRegistry>,
    meeting_id: &str,
) {
    let Ok(meeting) = db.get_meeting(meeting_id) else {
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
                    meeting_id: meeting_id.to_string(),
                    stream_id: stream_id.clone(),
                    status: "started".into(),
                    message: None,
                },
            );

            let messages = build_enhance_messages(&meeting, &template);
            let res = stream_chat_completion_cancelable(
                app,
                &stream_id,
                meeting_id,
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
                        meeting_id,
                        None,
                        None,
                        Some(generated),
                        None,
                        None,
                        None,
                        None,
                        None,
                    ) {
                        // Best-effort extraction before Obsidian sync so the
                        // exported note includes the structured checklist.
                        let _ = crate::llm::action_items::extract_action_items_for_meeting(
                            db, meeting_id,
                        )
                        .await;
                        let updated = db.get_meeting(meeting_id).unwrap_or(updated);
                        if !settings.obsidian_vault_path.trim().is_empty() {
                            let _ = sync_to_obsidian_with_previous_title(
                                &updated,
                                &settings.obsidian_vault_path,
                                Some(&meeting.title),
                            );
                        }
                        let _ = app.emit(
                            "auto-enhance-status",
                            AutoEnhanceStatusPayload {
                                meeting_id: meeting_id.to_string(),
                                stream_id: stream_id.clone(),
                                status: "completed".into(),
                                message: None,
                            },
                        );
                        let _ = app.emit(
                            "meeting-updated",
                            MeetingUpdatedPayload {
                                meeting_id: meeting_id.to_string(),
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
                            meeting_id: meeting_id.to_string(),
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
                            meeting_id: meeting_id.to_string(),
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
                            meeting_id: meeting_id.to_string(),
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
        let Ok(latest) = db.get_meeting(meeting_id) else {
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
                let Ok(rechecked) = db.get_meeting(meeting_id) else {
                    return;
                };
                if !is_default_meeting_title(&rechecked.title) {
                    return;
                }
                let old_title = rechecked.title.clone();
                if let Ok(updated) = db.update_meeting_fields(
                    meeting_id,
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
                            meeting_id: meeting_id.to_string(),
                            reason: "auto-title".into(),
                            title: Some(clean_title),
                        },
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_stt_config_switches_between_local_and_third_party_and_respects_locks() {
        let db = Database::open_in_memory().unwrap();
        let mut settings = db.get_settings().unwrap();
        let mut meeting = db
            .create_meeting(None, "live", false, None, None, None)
            .unwrap();
        let revs = ConfigRevisions::default();

        // Default is local provider
        let cfg_local = LiveSttConfig::from_state(&settings, &meeting, revs);
        assert!(cfg_local.use_local_live);

        // Switching to Gemini with live_stt_use_local=false switches live STT to 3rd party
        settings.stt_provider = "gemini".into();
        settings.stt_base_url = "https://generativelanguage.googleapis.com/v1beta".into();
        settings.stt_model = "gemini-2.5-flash".into();
        let cfg_gemini = LiveSttConfig::from_state(&settings, &meeting, revs);
        assert!(!cfg_gemini.use_local_live);
        assert_ne!(cfg_local, cfg_gemini);
        let (tag_gem, msg_gem) = stt_active_status(&cfg_gemini, None);
        assert!(tag_gem.starts_with("gemini:"));
        assert!(msg_gem.contains("gemini-2.5-flash (Gemini)"));

        // Switching to OpenAI-compatible updates tag/message
        settings.stt_provider = "openai_compat".into();
        settings.stt_base_url = "https://api.openai.com/v1".into();
        settings.stt_model = "whisper-1".into();
        let cfg_openai = LiveSttConfig::from_state(&settings, &meeting, revs);
        assert!(!cfg_openai.use_local_live);
        assert_ne!(cfg_gemini, cfg_openai);
        let (tag_oai, msg_oai) = stt_active_status(&cfg_openai, None);
        assert!(tag_oai.starts_with("openai_compat:"));
        assert!(msg_oai.contains("whisper-1 (API)"));

        // Explicit live_stt_use_local override forces local live captions
        settings.live_stt_use_local = true;
        let cfg_override = LiveSttConfig::from_state(&settings, &meeting, revs);
        assert!(cfg_override.use_local_live);
        assert_ne!(cfg_openai, cfg_override);

        // Per-meeting local_only lock forces local live captions even when override is false
        settings.live_stt_use_local = false;
        meeting.local_only = true;
        let cfg_locked = LiveSttConfig::from_state(&settings, &meeting, revs);
        assert!(cfg_locked.use_local_live);
        assert!(cfg_locked.strict_local);

        // API key revision bump is detected as a config change
        meeting.local_only = false;
        let cfg_before_key = LiveSttConfig::from_state(&settings, &meeting, revs);
        let mut revs2 = revs;
        revs2.stt_api_key = 1;
        let cfg_after_key = LiveSttConfig::from_state(&settings, &meeting, revs2);
        assert_ne!(cfg_before_key, cfg_after_key);
    }

    #[test]
    fn redundant_live_repeat_suppresses_loop_but_keeps_short_backchannels() {
        let repeated = normalize_for_filter(
            "Masalah satu. Minta aja bilangin mereka, eh IDR ini yang ini doang. Cek sebelah dulu deh bentar. Di breakout room beda pak. Gimana sih? Oke.",
        );
        let prev = (100_000, repeated.clone());

        // Exact repeat within 30s is suppressed
        assert!(is_redundant_live_repeat(&repeated, 105_000, Some(&prev)));

        // Repeat > 30s later is allowed
        assert!(!is_redundant_live_repeat(&repeated, 131_000, Some(&prev)));

        // Distinct speech within 30s is allowed
        let next_utterance = normalize_for_filter("Sekarang kita lanjut bahas deployment staging.");
        assert!(!is_redundant_live_repeat(
            &next_utterance,
            105_000,
            Some(&prev)
        ));

        // Short genuine backchannels are never suppressed
        let short_prev = (100_000, "iya betul".to_string());
        assert!(!is_redundant_live_repeat(
            "iya betul",
            103_000,
            Some(&short_prev)
        ));
        let oke_prev = (100_000, "oke".to_string());
        assert!(!is_redundant_live_repeat("oke", 102_000, Some(&oke_prev)));
    }
}
