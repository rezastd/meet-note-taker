use crate::audio::resample::{f32_to_i16, VadChunk};
use crate::db::{Database, TranscriptSegment};
use crate::error::{AppError, AppResult};
use crate::stt::align::{merge_channel_transcripts, RawTranscriptPiece};
use crate::stt::diarization::diarize_wav_local;
use crate::stt::local_whisper::{split_stereo_wav_channels, transcribe_wav_local};
use crate::stt::openai_compat::{
    transcribe_wav_openai_compat, transcribe_wav_openai_compat_with_progress,
};
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Serialize;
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

/// Consumes VAD chunks during live recording, transcribes them with the configured live STT backend,
/// persists `pass = 'live'` segments, and emits `transcript-segment` events to the UI.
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

        while let Some(chunk) = rx.recv().await {
            let Ok(settings) = db.get_settings() else {
                continue;
            };
            let Ok(meeting) = db.get_meeting(&meeting_id) else {
                break;
            };
            let strict_local = settings.strict_local_only || meeting.local_only;
            let chunk_wav = tmp_dir.join(format!("{}.wav", Uuid::new_v4()));
            if write_mono_chunk_wav(&chunk_wav, &chunk.samples).is_err() {
                continue;
            }

            let pieces_res = if settings.stt_provider == "openai_compat" && !strict_local {
                transcribe_wav_openai_compat(
                    &settings.stt_base_url,
                    &settings.stt_model,
                    &chunk_wav,
                    &meeting.language,
                    strict_local,
                )
                .await
            } else {
                let data_dir_clone = app_data_dir.clone();
                let wav_clone = chunk_wav.clone();
                let model = settings.stt_live_model.clone();
                let lang = meeting.language.clone();
                tokio::task::spawn_blocking(move || {
                    transcribe_wav_local(&data_dir_clone, &wav_clone, &model, &lang)
                })
                .await
                .unwrap_or_else(|e| Err(AppError::Stt(e.to_string())))
            };

            let _ = std::fs::remove_file(&chunk_wav);

            if let Ok(pieces) = pieces_res {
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
        }
    });
}

/// Runs the post-meeting high-accuracy transcription + local multi-speaker diarization pass.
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

    let use_openai = settings.stt_provider == "openai_compat" && !strict_local;

    let transcribe_track = |wav: PathBuf, stage_key: &'static str, track_label: &'static str| {
        let data_dir = app_data_dir.to_path_buf();
        let stt_model = settings.stt_model.clone();
        let stt_base_url = settings.stt_base_url.clone();
        let lang = meeting.language.clone();
        let app_for_prog = app.clone();
        let mid_for_prog = meeting_id.to_string();
        async move {
            if use_openai {
                let progress_cb = move |idx: usize, total: usize| {
                    if total > 1 {
                        let _ = app_for_prog.emit(
                            "transcription-progress",
                            TranscriptionProgressPayload {
                                meeting_id: mid_for_prog.clone(),
                                stage: stage_key.to_string(),
                                message: format!(
                                    "Transcribing {track_label} (chunk {idx} of {total})..."
                                ),
                            },
                        );
                    }
                };
                transcribe_wav_openai_compat_with_progress(
                    &stt_base_url,
                    &stt_model,
                    &wav,
                    &lang,
                    strict_local,
                    Some(&progress_cb),
                )
                .await
            } else {
                tokio::task::spawn_blocking(move || {
                    transcribe_wav_local(&data_dir, &wav, &stt_model, &lang)
                })
                .await
                .map_err(|e| AppError::Stt(e.to_string()))?
            }
        }
    };

    let mut mic_pieces: Vec<RawTranscriptPiece> = Vec::new();
    if let Some(ref mw) = mic_wav {
        emit_prog("transcribing_mic", "Transcribing your microphone track...");
        mic_pieces = transcribe_track(mw.clone(), "transcribing_mic", "microphone").await?;
    }

    let mut remote_pieces: Vec<RawTranscriptPiece> = Vec::new();
    let mut remote_turns = Vec::new();
    if let Some(ref sw) = sys_wav {
        emit_prog(
            "transcribing_remote",
            "Transcribing remote audio track...",
        );
        remote_pieces = transcribe_track(sw.clone(), "transcribing_remote", "remote audio").await?;

        if settings.diarization_enabled {
            emit_prog("diarizing", "Identifying speakers locally...");
            let data_dir = app_data_dir.to_path_buf();
            let sw_clone = sw.clone();
            remote_turns = tokio::task::spawn_blocking(move || diarize_wav_local(&data_dir, &sw_clone))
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

    let (speakers, merged) = merge_channel_transcripts(
        meeting_id,
        &mic_pieces,
        &remote_pieces,
        &remote_turns,
        remote_channel,
    );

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
