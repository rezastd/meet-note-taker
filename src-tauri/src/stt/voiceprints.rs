//! Cross-meeting offline speaker memory (W3-8).
//!
//! Uses the already-downloaded `sherpa-onnx` shared library (`libsherpa-onnx-c-api`)
//! and `3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx` model via dynamic
//! loading (`libloading`) to compute L2-normalized speaker voiceprints locally.
//! Voiceprints never leave the local SQLite database.

use crate::calendar::is_generic_speaker_name;
use crate::db::{Database, TranscriptSegment, VoiceProfile, VoiceProfileRecord};
use crate::error::AppResult;
use crate::models::manager::{
    is_voiceprint_extraction_ready, resolve_sherpa_c_api_lib, resolve_speaker_embedding_model,
};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, CString};
use std::path::Path;

pub const AUTO_LABEL_MIN_SIMILARITY: f32 = 0.72;
pub const AUTO_LABEL_MIN_MARGIN: f32 = 0.08;
pub const SUGGEST_MIN_SIMILARITY: f32 = 0.55;
pub const SUGGEST_MIN_MARGIN: f32 = 0.05;
pub const MIN_CLEAN_TURN_MS: i64 = 1500;
const FALLBACK_MIN_TURN_MS: i64 = 500;
const MAX_TURNS_PER_SPEAKER: usize = 10;
const MAX_TOTAL_SPEAKER_MS: i64 = 60_000;

#[derive(Debug, Clone, PartialEq)]
pub enum VoiceMatchDecision {
    AutoLabel {
        profile_id: String,
        display_name: String,
        confidence: f32,
    },
    Suggest {
        profile_id: String,
        display_name: String,
        confidence: f32,
    },
    NoMatch,
}

pub fn l2_normalize(v: &[f32]) -> Option<Vec<f32>> {
    if v.is_empty() || v.iter().any(|x| !x.is_finite()) {
        return None;
    }
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm <= f32::EPSILON {
        return None;
    }
    Some(v.iter().map(|x| x / norm).collect())
}

pub fn average_normalized_embeddings(vectors: &[Vec<f32>]) -> Option<Vec<f32>> {
    let first = vectors.first()?;
    let dim = first.len();
    if dim == 0 {
        return None;
    }
    let mut sum = vec![0.0_f32; dim];
    let mut count = 0usize;
    for vec in vectors {
        if vec.len() != dim {
            continue;
        }
        if let Some(normed) = l2_normalize(vec) {
            for (acc, val) in sum.iter_mut().zip(normed) {
                *acc += val;
            }
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    l2_normalize(&sum)
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.is_empty() || a.len() != b.len() {
        return None;
    }
    let mut dot = 0.0_f32;
    let mut na = 0.0_f32;
    let mut nb = 0.0_f32;
    for (x, y) in a.iter().zip(b) {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    let denom = (na.sqrt()) * (nb.sqrt());
    if denom <= f32::EPSILON {
        return None;
    }
    Some(dot / denom)
}

/// Matches a speaker embedding against enrolled profiles using similarity and
/// runner-up margin rules so ambiguous matches never mislabel someone.
pub fn match_voice_embedding(
    embedding: &[f32],
    profiles: &[VoiceProfileRecord],
) -> VoiceMatchDecision {
    let mut scored: Vec<(f32, &VoiceProfileRecord)> = profiles
        .iter()
        .filter_map(|p| cosine_similarity(embedding, &p.embedding).map(|sim| (sim, p)))
        .collect();
    if scored.is_empty() {
        return VoiceMatchDecision::NoMatch;
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let (best_sim, best) = scored[0];
    let second_sim = scored.get(1).map(|(s, _)| *s);

    if best_sim >= AUTO_LABEL_MIN_SIMILARITY {
        if second_sim.is_none_or(|s| best_sim - s >= AUTO_LABEL_MIN_MARGIN) {
            return VoiceMatchDecision::AutoLabel {
                profile_id: best.id.clone(),
                display_name: best.display_name.clone(),
                confidence: best_sim,
            };
        }
        return VoiceMatchDecision::NoMatch;
    }

    if best_sim >= SUGGEST_MIN_SIMILARITY
        && second_sim.is_none_or(|s| best_sim - s >= SUGGEST_MIN_MARGIN)
    {
        return VoiceMatchDecision::Suggest {
            profile_id: best.id.clone(),
            display_name: best.display_name.clone(),
            confidence: best_sim,
        };
    }

    VoiceMatchDecision::NoMatch
}

/// Picks non-overlapping speech turns for `speaker_key` (`>= 1.5s`, up to 10
/// longest turns capped at 60s total; falls back to `>= 0.5s` non-overlapping
/// turns if their combined duration is at least `1.5s`).
pub fn select_clean_speaker_turns(
    segments: &[TranscriptSegment],
    speaker_key: &str,
) -> Vec<(i64, i64)> {
    let mut clean: Vec<(i64, i64)> = segments
        .iter()
        .filter(|s| s.speaker_key == speaker_key && s.end_ms > s.start_ms)
        .filter(|s| {
            !segments.iter().any(|other| {
                other.speaker_key != speaker_key
                    && other.end_ms > other.start_ms
                    && other.start_ms < s.end_ms
                    && other.end_ms > s.start_ms
            })
        })
        .map(|s| (s.start_ms.max(0), s.end_ms.max(0)))
        .collect();

    let pick = |mut list: Vec<(i64, i64)>| -> Vec<(i64, i64)> {
        list.sort_by_key(|(s, e)| std::cmp::Reverse(e - s));
        let mut chosen = Vec::new();
        let mut total = 0_i64;
        for (s, e) in list {
            let dur = e - s;
            if chosen.len() >= MAX_TURNS_PER_SPEAKER || total >= MAX_TOTAL_SPEAKER_MS {
                break;
            }
            let capped_end = if total + dur > MAX_TOTAL_SPEAKER_MS {
                s + (MAX_TOTAL_SPEAKER_MS - total)
            } else {
                e
            };
            if capped_end > s {
                total += capped_end - s;
                chosen.push((s, capped_end));
            }
        }
        chosen
    };

    let primary: Vec<(i64, i64)> = clean
        .iter()
        .copied()
        .filter(|(s, e)| e - s >= MIN_CLEAN_TURN_MS)
        .collect();
    if !primary.is_empty() {
        return pick(primary);
    }

    clean.retain(|(s, e)| e - s >= FALLBACK_MIN_TURN_MS);
    let fallback_total: i64 = clean.iter().map(|(s, e)| e - s).sum();
    if fallback_total >= MIN_CLEAN_TURN_MS {
        pick(clean)
    } else {
        Vec::new()
    }
}

#[repr(C)]
struct SherpaOnnxSpeakerEmbeddingExtractorConfig {
    model: *const c_char,
    num_threads: i32,
    debug: i32,
    provider: *const c_char,
}

#[repr(C)]
struct SherpaOnnxSpeakerEmbeddingExtractor {
    _private: [u8; 0],
}

#[repr(C)]
struct SherpaOnnxOnlineStream {
    _private: [u8; 0],
}

type FnCreateExtractor = unsafe extern "C" fn(
    *const SherpaOnnxSpeakerEmbeddingExtractorConfig,
) -> *const SherpaOnnxSpeakerEmbeddingExtractor;
type FnDestroyExtractor = unsafe extern "C" fn(*const SherpaOnnxSpeakerEmbeddingExtractor);
type FnExtractorDim = unsafe extern "C" fn(*const SherpaOnnxSpeakerEmbeddingExtractor) -> i32;
type FnCreateStream = unsafe extern "C" fn(
    *const SherpaOnnxSpeakerEmbeddingExtractor,
) -> *const SherpaOnnxOnlineStream;
type FnAcceptWaveform = unsafe extern "C" fn(*const SherpaOnnxOnlineStream, i32, *const f32, i32);
type FnInputFinished = unsafe extern "C" fn(*const SherpaOnnxOnlineStream);
type FnDestroyStream = unsafe extern "C" fn(*const SherpaOnnxOnlineStream);
type FnIsReady = unsafe extern "C" fn(
    *const SherpaOnnxSpeakerEmbeddingExtractor,
    *const SherpaOnnxOnlineStream,
) -> i32;
type FnComputeEmbedding = unsafe extern "C" fn(
    *const SherpaOnnxSpeakerEmbeddingExtractor,
    *const SherpaOnnxOnlineStream,
) -> *const f32;
type FnDestroyEmbedding = unsafe extern "C" fn(*const f32);

struct SherpaEmbeddingExtractor {
    extractor: *const SherpaOnnxSpeakerEmbeddingExtractor,
    destroy_extractor: FnDestroyExtractor,
    extractor_dim: FnExtractorDim,
    create_stream: FnCreateStream,
    accept_waveform: FnAcceptWaveform,
    input_finished: FnInputFinished,
    destroy_stream: FnDestroyStream,
    is_ready: FnIsReady,
    compute_embedding: FnComputeEmbedding,
    destroy_embedding: FnDestroyEmbedding,
    _lib: libloading::Library,
}

impl Drop for SherpaEmbeddingExtractor {
    fn drop(&mut self) {
        if !self.extractor.is_null() {
            // Destroy handle before `_lib` is dropped and unloads the shared library.
            unsafe { (self.destroy_extractor)(self.extractor) };
            self.extractor = std::ptr::null();
        }
    }
}

impl SherpaEmbeddingExtractor {
    fn load(lib_path: &Path, model_path: &Path) -> Option<Self> {
        let lib = unsafe { load_sherpa_library(lib_path) }.ok()?;
        unsafe {
            let create_extractor: FnCreateExtractor = *lib
                .get(b"SherpaOnnxCreateSpeakerEmbeddingExtractor\0")
                .ok()?;
            let destroy_extractor: FnDestroyExtractor = *lib
                .get(b"SherpaOnnxDestroySpeakerEmbeddingExtractor\0")
                .ok()?;
            let extractor_dim: FnExtractorDim =
                *lib.get(b"SherpaOnnxSpeakerEmbeddingExtractorDim\0").ok()?;
            let create_stream: FnCreateStream = *lib
                .get(b"SherpaOnnxSpeakerEmbeddingExtractorCreateStream\0")
                .ok()?;
            let accept_waveform: FnAcceptWaveform =
                *lib.get(b"SherpaOnnxOnlineStreamAcceptWaveform\0").ok()?;
            let input_finished: FnInputFinished =
                *lib.get(b"SherpaOnnxOnlineStreamInputFinished\0").ok()?;
            let destroy_stream: FnDestroyStream =
                *lib.get(b"SherpaOnnxDestroyOnlineStream\0").ok()?;
            let is_ready: FnIsReady = *lib
                .get(b"SherpaOnnxSpeakerEmbeddingExtractorIsReady\0")
                .ok()?;
            let compute_embedding: FnComputeEmbedding = *lib
                .get(b"SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding\0")
                .ok()?;
            let destroy_embedding: FnDestroyEmbedding = *lib
                .get(b"SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding\0")
                .ok()?;

            let model_c = CString::new(model_path.to_string_lossy().as_bytes()).ok()?;
            let provider_c = CString::new("cpu").ok()?;
            let cfg = SherpaOnnxSpeakerEmbeddingExtractorConfig {
                model: model_c.as_ptr(),
                num_threads: 1,
                debug: 0,
                provider: provider_c.as_ptr(),
            };
            let extractor = create_extractor(&cfg);
            if extractor.is_null() {
                return None;
            }
            Some(Self {
                extractor,
                destroy_extractor,
                extractor_dim,
                create_stream,
                accept_waveform,
                input_finished,
                destroy_stream,
                is_ready,
                compute_embedding,
                destroy_embedding,
                _lib: lib,
            })
        }
    }

    fn extract_pcm_embedding(&self, sample_rate: i32, samples: &[f32]) -> Option<Vec<f32>> {
        if samples.is_empty() || sample_rate <= 0 {
            return None;
        }
        unsafe {
            let dim = (self.extractor_dim)(self.extractor);
            if dim <= 0 {
                return None;
            }
            let stream = (self.create_stream)(self.extractor);
            if stream.is_null() {
                return None;
            }
            (self.accept_waveform)(stream, sample_rate, samples.as_ptr(), samples.len() as i32);
            (self.input_finished)(stream);
            let out = if (self.is_ready)(self.extractor, stream) == 1 {
                let ptr = (self.compute_embedding)(self.extractor, stream);
                if ptr.is_null() {
                    None
                } else {
                    let slice = std::slice::from_raw_parts(ptr, dim as usize);
                    let vec = slice.to_vec();
                    (self.destroy_embedding)(ptr);
                    l2_normalize(&vec)
                }
            } else {
                None
            };
            (self.destroy_stream)(stream);
            out
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn load_sherpa_library(path: &Path) -> Result<libloading::Library, libloading::Error> {
    // LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS so sibling onnxruntime.dll resolves.
    const FLAGS: u32 = 0x0000_0100 | 0x0000_1000;
    libloading::os::windows::Library::load_with_flags(path, FLAGS).map(libloading::Library::from)
}

#[cfg(not(target_os = "windows"))]
unsafe fn load_sherpa_library(path: &Path) -> Result<libloading::Library, libloading::Error> {
    libloading::Library::new(path)
}

fn read_wav_channel_f32(wav_path: &Path, channel_index: usize) -> Option<(i32, Vec<f32>)> {
    let mut reader = hound::WavReader::open(wav_path).ok()?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let pick_ch = channel_index.min(channels - 1);
    let sample_rate = spec.sample_rate as i32;

    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => {
            let max_amp = if spec.bits_per_sample <= 16 {
                32_768.0_f32
            } else {
                ((1_i64 << (spec.bits_per_sample - 1)) as f32).max(1.0)
            };
            reader
                .samples::<i32>()
                .enumerate()
                .filter_map(|(idx, s)| {
                    if idx % channels == pick_ch {
                        s.ok().map(|v| (v as f32) / max_amp)
                    } else {
                        None
                    }
                })
                .collect()
        }
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .enumerate()
            .filter_map(|(idx, s)| {
                if idx % channels == pick_ch {
                    s.ok()
                } else {
                    None
                }
            })
            .collect(),
    };
    Some((sample_rate, samples))
}

pub fn extract_speaker_embeddings_for_meeting(
    app_data_dir: &Path,
    wav_path: &Path,
    segments: &[TranscriptSegment],
    target_speakers: &[String],
) -> HashMap<String, Vec<f32>> {
    let mut out = HashMap::new();
    let (Some(lib_path), Some(model_path)) = (
        resolve_sherpa_c_api_lib(app_data_dir),
        resolve_speaker_embedding_model(app_data_dir),
    ) else {
        return out;
    };
    let Some(extractor) = SherpaEmbeddingExtractor::load(&lib_path, &model_path) else {
        return out;
    };

    let mut channel_cache: HashMap<usize, (i32, Vec<f32>)> = HashMap::new();
    for speaker_key in target_speakers {
        let turns = select_clean_speaker_turns(segments, speaker_key);
        if turns.is_empty() {
            continue;
        }
        let ch_idx = if speaker_key.starts_with("remote_") {
            1
        } else {
            0
        };
        if let std::collections::hash_map::Entry::Vacant(e) = channel_cache.entry(ch_idx) {
            if let Some(wav_data) = read_wav_channel_f32(wav_path, ch_idx) {
                e.insert(wav_data);
            } else {
                continue;
            }
        }
        let Some((sr, pcm)) = channel_cache.get(&ch_idx) else {
            continue;
        };
        let mut turn_embeddings = Vec::new();
        for (start_ms, end_ms) in turns {
            let start_idx = ((start_ms as f64 / 1000.0) * (*sr as f64)).round() as usize;
            let end_idx = ((end_ms as f64 / 1000.0) * (*sr as f64)).round() as usize;
            if start_idx >= end_idx || end_idx > pcm.len() {
                continue;
            }
            if let Some(emb) = extractor.extract_pcm_embedding(*sr, &pcm[start_idx..end_idx]) {
                turn_embeddings.push(emb);
            }
        }
        if let Some(centroid) = average_normalized_embeddings(&turn_embeddings) {
            out.insert(speaker_key.clone(), centroid);
        }
    }
    out
}

/// Applies voiceprint extraction and cross-meeting matching on a meeting.
/// High-confidence matches auto-label generic speakers (without claiming the
/// same profile twice in one meeting); medium-confidence matches store a
/// 1-click suggestion chip.
pub fn apply_voiceprint_matching(
    db: &Database,
    app_data_dir: &Path,
    meeting_id: &str,
    wav_path: &Path,
) -> AppResult<usize> {
    if !is_voiceprint_extraction_ready(app_data_dir) {
        return Ok(0);
    }
    let meeting = db.get_meeting(meeting_id)?;
    let target_keys: Vec<String> = meeting
        .speakers
        .iter()
        .filter(|s| s.speaker_key != "you")
        .map(|s| s.speaker_key.clone())
        .collect();
    if target_keys.is_empty() {
        return Ok(0);
    }

    let extracted = extract_speaker_embeddings_for_meeting(
        app_data_dir,
        wav_path,
        &meeting.segments,
        &target_keys,
    );
    let profiles = db.list_voice_profile_records()?;
    let mut claimed_profiles: HashSet<String> = HashSet::new();
    let mut applied = 0usize;

    for sp in &meeting.speakers {
        if sp.speaker_key == "you" {
            continue;
        }
        let Some(emb) = extracted.get(&sp.speaker_key) else {
            continue;
        };
        if !is_generic_speaker_name(&sp.display_name) || profiles.is_empty() {
            let _ =
                db.set_speaker_voice_metadata(meeting_id, &sp.speaker_key, Some(emb), None, None);
            continue;
        }
        let available: Vec<VoiceProfileRecord> = profiles
            .iter()
            .filter(|p| !claimed_profiles.contains(&p.id))
            .cloned()
            .collect();
        match match_voice_embedding(emb, &available) {
            VoiceMatchDecision::AutoLabel {
                profile_id,
                display_name,
                ..
            } => {
                claimed_profiles.insert(profile_id);
                db.set_speaker_voice_metadata(meeting_id, &sp.speaker_key, Some(emb), None, None)?;
                db.rename_speaker(meeting_id, &sp.speaker_key, &display_name)?;
                applied += 1;
            }
            VoiceMatchDecision::Suggest {
                display_name,
                confidence,
                ..
            } => {
                db.set_speaker_voice_metadata(
                    meeting_id,
                    &sp.speaker_key,
                    Some(emb),
                    Some(&display_name),
                    Some(confidence),
                )?;
            }
            VoiceMatchDecision::NoMatch => {
                db.set_speaker_voice_metadata(meeting_id, &sp.speaker_key, Some(emb), None, None)?;
            }
        }
    }

    Ok(applied)
}

/// Enrolls or updates a local voiceprint profile for a renamed speaker.
pub fn enroll_speaker_voice(
    db: &Database,
    app_data_dir: &Path,
    meeting_id: &str,
    speaker_key: &str,
    display_name: &str,
) -> AppResult<Option<VoiceProfile>> {
    let trimmed = display_name.trim();
    if speaker_key == "you" || trimmed.is_empty() || is_generic_speaker_name(trimmed) {
        return Ok(None);
    }

    let mut emb = db.get_speaker_voice_embedding(meeting_id, speaker_key)?;
    if emb.is_none() && is_voiceprint_extraction_ready(app_data_dir) {
        let meeting = db.get_meeting(meeting_id)?;
        if let Some(audio_path) = meeting.audio_path.as_deref() {
            let wav_path = Path::new(audio_path);
            if wav_path.is_file() {
                let keys = vec![speaker_key.to_string()];
                if let Some(extracted) = extract_speaker_embeddings_for_meeting(
                    app_data_dir,
                    wav_path,
                    &meeting.segments,
                    &keys,
                )
                .remove(speaker_key)
                {
                    let _ = db.set_speaker_voice_metadata(
                        meeting_id,
                        speaker_key,
                        Some(&extracted),
                        None,
                        None,
                    );
                    emb = Some(extracted);
                }
            }
        }
    }

    let Some(vector) = emb else {
        return Ok(None);
    };
    db.upsert_voice_profile(trimmed, &vector).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, name: &str, emb: Vec<f32>) -> VoiceProfileRecord {
        VoiceProfileRecord {
            id: id.into(),
            display_name: name.into(),
            embedding: l2_normalize(&emb).unwrap(),
            sample_count: 1,
            updated_at: "2026-12-31T00:00:00Z".into(),
        }
    }

    #[test]
    fn high_confidence_auto_label_and_margin_ambiguity_suppression() {
        let elena = profile("p1", "Elena", vec![1.0, 0.0, 0.0, 0.0]);
        let budi = profile("p2", "Budi", vec![0.0, 1.0, 0.0, 0.0]);
        let query_elena = l2_normalize(&[0.95, 0.1, 0.0, 0.0]).unwrap();
        assert!(matches!(
            match_voice_embedding(&query_elena, &[elena.clone(), budi]),
            VoiceMatchDecision::AutoLabel { display_name, .. } if display_name == "Elena"
        ));

        // Ambiguous: two close profiles within < 0.08 margin -> suppressed to NoMatch.
        let near_twin = profile("p3", "Elenita", vec![0.99, 0.14, 0.0, 0.0]);
        let between = l2_normalize(&[0.995, 0.07, 0.0, 0.0]).unwrap();
        assert_eq!(
            match_voice_embedding(&between, &[elena, near_twin]),
            VoiceMatchDecision::NoMatch
        );
    }

    #[test]
    fn medium_confidence_produces_suggestion_chip_and_low_is_ignored() {
        let elena = profile("p1", "Elena", vec![1.0, 0.0, 0.0, 0.0]);
        // cos([0.65, 0.76, 0, 0], [1, 0, 0, 0]) ≈ 0.65
        let medium = l2_normalize(&[0.65, 0.76, 0.0, 0.0]).unwrap();
        assert!(matches!(
            match_voice_embedding(&medium, std::slice::from_ref(&elena)),
            VoiceMatchDecision::Suggest { display_name, .. } if display_name == "Elena"
        ));

        let low = l2_normalize(&[0.2, 0.98, 0.0, 0.0]).unwrap();
        assert_eq!(
            match_voice_embedding(&low, &[elena]),
            VoiceMatchDecision::NoMatch
        );
    }

    #[test]
    fn selects_clean_non_overlapping_turns_over_threshold() {
        let mk = |speaker: &str, start_ms: i64, end_ms: i64| TranscriptSegment {
            id: format!("{speaker}-{start_ms}"),
            meeting_id: "m1".into(),
            channel: "system".into(),
            speaker_key: speaker.into(),
            start_ms,
            end_ms,
            text: "hi".into(),
            is_final: true,
            pass: "final".into(),
        };
        let segs = vec![
            mk("remote_0", 0, 3000), // overlaps remote_1 (2000..4000) -> excluded
            mk("remote_1", 2000, 4000),
            mk("remote_0", 5000, 7500), // clean 2.5s -> kept
            mk("remote_0", 8000, 8800), // clean 0.8s -> skipped (primary >= 1.5s exists)
        ];
        let picked = select_clean_speaker_turns(&segs, "remote_0");
        assert_eq!(picked, vec![(5000, 7500)]);
    }

    #[test]
    fn profile_deletion_cascades_and_clears_stale_suggestions() {
        let db = Database::open_in_memory().unwrap();
        let prof = db.upsert_voice_profile("Elena", &[1.0, 0.0, 0.0]).unwrap();
        let m = db
            .create_meeting(Some("Voice Test".into()), "live", true, None, None, None)
            .unwrap();
        db.ensure_speaker(&m.id, "remote_0", "Speaker 1").unwrap();
        db.set_speaker_voice_metadata(
            &m.id,
            "remote_0",
            Some(&[0.7, 0.7, 0.0]),
            Some("Elena"),
            Some(0.65),
        )
        .unwrap();

        let before = db.get_meeting(&m.id).unwrap();
        assert_eq!(
            before.speakers[0].suggested_speaker_name.as_deref(),
            Some("Elena")
        );

        assert!(db.delete_voice_profile(&prof.id).unwrap());
        let after = db.get_meeting(&m.id).unwrap();
        assert!(after.speakers[0].suggested_speaker_name.is_none());
        assert!(after.speakers[0].suggested_confidence.is_none());
    }
}
