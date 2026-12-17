use crate::audio::resample::{
    downmix_to_mono, f32_to_i16, rms_level, AudioResampler, HighPassFilter, VadChunk, VadChunker,
};
use crate::audio::wakelock::WakeLockGuard;
#[allow(unused_imports)]
use crate::error::{AppError, AppResult};
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Serialize;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub kind: String, // "mic" | "loopback"
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioLevelPayload {
    pub meeting_id: String,
    pub mic_level: f32,
    pub system_level: f32,
    pub elapsed_secs: i64,
    pub is_paused: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioCaptureWarningPayload {
    pub meeting_id: String,
    pub kind: String, // "system" | "mic"
    pub message: String,
}

#[allow(dead_code)]
fn emit_capture_warning(app: &AppHandle, meeting_id: &str, kind: &str, message: impl Into<String>) {
    let _ = app.emit(
        "audio-capture-warning",
        AudioCaptureWarningPayload {
            meeting_id: meeting_id.to_string(),
            kind: kind.to_string(),
            message: message.into(),
        },
    );
}

const FOLA_MAGIC: &[u8; 4] = b"FOLA";

/// Streaming parser for framed PCM Float32 packets emitted by `folio-sck-audio`:
/// `[b"FOLA", sample_rate: u32 LE, sample_count: u32 LE, samples: [f32 LE; sample_count]]`.
#[allow(dead_code)]
#[derive(Default)]
struct FolaPacketParser {
    buf: Vec<u8>,
}

#[allow(dead_code)]
impl FolaPacketParser {
    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(16_384),
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    fn next_packet(&mut self) -> Option<(u32, Vec<f32>)> {
        loop {
            let pos = self.buf.windows(4).position(|w| w == FOLA_MAGIC);
            let Some(pos) = pos else {
                // Retain up to 3 trailing bytes in case "FOLA" spans a read boundary.
                let keep = self.buf.len().min(3);
                let drop_len = self.buf.len().saturating_sub(keep);
                if drop_len > 0 {
                    self.buf.drain(..drop_len);
                }
                return None;
            };
            if pos > 0 {
                self.buf.drain(..pos);
            }
            if self.buf.len() < 12 {
                return None;
            }

            let sample_rate = u32::from_le_bytes([
                self.buf[4],
                self.buf[5],
                self.buf[6],
                self.buf[7],
            ]);
            let sample_count = u32::from_le_bytes([
                self.buf[8],
                self.buf[9],
                self.buf[10],
                self.buf[11],
            ]);

            if !(8_000..=192_000).contains(&sample_rate) || !(1..=192_000).contains(&sample_count) {
                // False magic match or corrupted header; advance 1 byte and keep scanning.
                self.buf.drain(..1);
                continue;
            }

            let total_len = 12 + (sample_count as usize) * 4;
            if self.buf.len() < total_len {
                return None;
            }

            let mut samples = Vec::with_capacity(sample_count as usize);
            for chunk in self.buf[12..total_len].chunks_exact(4) {
                samples.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
            self.buf.drain(..total_len);
            return Some((sample_rate, samples));
        }
    }
}

/// Stateful resampler to 16 kHz that seamlessly re-initializes if the input sample rate changes
/// mid-stream (e.g. Bluetooth HFP <-> A2DP profile transitions).
#[allow(dead_code)]
struct DynamicResampler {
    current_rate: u32,
    resampler: Option<AudioResampler>,
}

#[allow(dead_code)]
impl DynamicResampler {
    fn new() -> Self {
        Self {
            current_rate: 0,
            resampler: None,
        }
    }

    fn process(&mut self, sample_rate: u32, samples: &[f32]) -> Vec<f32> {
        if sample_rate == 0 || samples.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if self.current_rate != sample_rate || self.resampler.is_none() {
            if let Some(ref mut prev) = self.resampler {
                out.extend(prev.flush());
            }
            self.current_rate = sample_rate;
            self.resampler = Some(AudioResampler::new(sample_rate, 16_000));
        }
        if let Some(ref mut r) = self.resampler {
            out.extend(r.process(samples));
        }
        out
    }

    fn flush(&mut self) -> Vec<f32> {
        if let Some(ref mut r) = self.resampler {
            r.flush()
        } else {
            Vec::new()
        }
    }
}

pub struct RecordingHandle {
    pub meeting_id: String,
    pub wav_path: PathBuf,
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    recorded_frames: Arc<AtomicU64>,
    threads: Vec<JoinHandle<()>>,
    _wake_lock: WakeLockGuard,
}

impl RecordingHandle {
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        self.stop_flag.clone()
    }

    pub fn pause_flag(&self) -> Arc<AtomicBool> {
        self.pause_flag.clone()
    }

    pub fn set_paused(&self, paused: bool) {
        self.pause_flag.store(paused, Ordering::SeqCst);
    }

    pub fn is_paused(&self) -> bool {
        self.pause_flag.load(Ordering::SeqCst)
    }

    pub fn stop(self) -> (PathBuf, i64) {
        self.stop_flag.store(true, Ordering::SeqCst);
        for h in self.threads {
            let _ = h.join();
        }
        let elapsed = (self.recorded_frames.load(Ordering::Relaxed) / 16_000) as i64;
        (self.wav_path, elapsed)
    }
}

#[allow(dead_code)]
#[allow(clippy::too_many_arguments)]
fn spawn_stereo_mixer(
    app: AppHandle,
    meeting_id: String,
    wav_path: PathBuf,
    mic_buf: Arc<Mutex<VecDeque<f32>>>,
    sys_buf: Arc<Mutex<VecDeque<f32>>>,
    mic_lvl: Arc<Mutex<f32>>,
    sys_lvl: Arc<Mutex<f32>>,
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    recorded_frames: Arc<AtomicU64>,
    vad_tx: mpsc::UnboundedSender<VadChunk>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let Ok(mut writer) = WavWriter::create(&wav_path, spec) else {
            return;
        };

        let mut mic_vad = VadChunker::new(16_000);
        let mut sys_vad = VadChunker::new(16_000);
        let mut last_emit = Instant::now();
        let mut last_mic_activity = Instant::now();
        let mut last_sys_activity = Instant::now();
        let mut was_paused = false;

        while !stop_flag.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20));

            let paused = pause_flag.load(Ordering::Relaxed);
            if paused {
                if !was_paused {
                    if let Some(chunk) = mic_vad.flush("mic") {
                        let _ = vad_tx.send(chunk);
                    }
                    if let Some(chunk) = sys_vad.flush("system") {
                        let _ = vad_tx.send(chunk);
                    }
                    was_paused = true;
                }
                {
                    let mut mic_q = mic_buf.lock().unwrap();
                    mic_q.clear();
                }
                {
                    let mut sys_q = sys_buf.lock().unwrap();
                    sys_q.clear();
                }
                *mic_lvl.lock().unwrap() = 0.0;
                *sys_lvl.lock().unwrap() = 0.0;
                last_mic_activity = Instant::now();
                last_sys_activity = Instant::now();

                if last_emit.elapsed() >= Duration::from_millis(150) {
                    last_emit = Instant::now();
                    let _ = app.emit(
                        "audio-level",
                        AudioLevelPayload {
                            meeting_id: meeting_id.clone(),
                            mic_level: 0.0,
                            system_level: 0.0,
                            elapsed_secs: (recorded_frames.load(Ordering::Relaxed) / 16_000) as i64,
                            is_paused: true,
                        },
                    );
                }
                continue;
            }
            was_paused = false;

            let (mic_samples, sys_samples, got_mic, got_sys) = {
                let mut mic_q = mic_buf.lock().unwrap();
                let mut sys_q = sys_buf.lock().unwrap();
                let mic_len = mic_q.len();
                let sys_len = sys_q.len();
                let matched = mic_len.min(sys_len).min(3200);
                if matched > 0 {
                    let m: Vec<f32> = mic_q.drain(..matched).collect();
                    let s: Vec<f32> = sys_q.drain(..matched).collect();
                    if mic_q.len() > 6400 {
                        let excess = mic_q.len() - 3200;
                        mic_q.drain(..excess);
                    }
                    if sys_q.len() > 6400 {
                        let excess = sys_q.len() - 3200;
                        sys_q.drain(..excess);
                    }
                    (m, s, true, true)
                } else if mic_len >= 2560 && sys_len == 0 {
                    let take = mic_len.min(1600);
                    let m: Vec<f32> = mic_q.drain(..take).collect();
                    let s = vec![0.0f32; take];
                    (m, s, true, false)
                } else if sys_len >= 2560 && mic_len == 0 {
                    let take = sys_len.min(1600);
                    let s: Vec<f32> = sys_q.drain(..take).collect();
                    let m = vec![0.0f32; take];
                    (m, s, false, true)
                } else {
                    (Vec::new(), Vec::new(), false, false)
                }
            };

            if got_mic {
                last_mic_activity = Instant::now();
            }
            if got_sys {
                last_sys_activity = Instant::now();
            }

            let len = mic_samples.len();
            if len > 0 {
                for i in 0..len {
                    let _ = writer.write_sample(f32_to_i16(mic_samples[i]));
                    let _ = writer.write_sample(f32_to_i16(sys_samples[i]));
                }
                recorded_frames.fetch_add(len as u64, Ordering::Relaxed);

                for chunk in mic_vad.push("mic", &mic_samples) {
                    let _ = vad_tx.send(chunk);
                }
                for chunk in sys_vad.push("system", &sys_samples) {
                    let _ = vad_tx.send(chunk);
                }
            }

            if last_emit.elapsed() >= Duration::from_millis(80) {
                last_emit = Instant::now();
                let mic_level = if last_mic_activity.elapsed() > Duration::from_millis(300) {
                    0.0
                } else {
                    *mic_lvl.lock().unwrap()
                };
                let system_level = if last_sys_activity.elapsed() > Duration::from_millis(300) {
                    0.0
                } else {
                    *sys_lvl.lock().unwrap()
                };
                let _ = app.emit(
                    "audio-level",
                    AudioLevelPayload {
                        meeting_id: meeting_id.clone(),
                        mic_level,
                        system_level,
                        elapsed_secs: (recorded_frames.load(Ordering::Relaxed) / 16_000) as i64,
                        is_paused: false,
                    },
                );
            }
        }

        if !pause_flag.load(Ordering::Relaxed) {
            // Drain any remaining tail samples cleanly once capture stops
            let (mut rem_mic, mut rem_sys) = {
                let mut mic_q = mic_buf.lock().unwrap();
                let mut sys_q = sys_buf.lock().unwrap();
                (mic_q.drain(..).collect::<Vec<f32>>(), sys_q.drain(..).collect::<Vec<f32>>())
            };
            let rem_len = rem_mic.len().max(rem_sys.len());
            if rem_len > 0 {
                rem_mic.resize(rem_len, 0.0);
                rem_sys.resize(rem_len, 0.0);
                for i in 0..rem_len {
                    let _ = writer.write_sample(f32_to_i16(rem_mic[i]));
                    let _ = writer.write_sample(f32_to_i16(rem_sys[i]));
                }
                recorded_frames.fetch_add(rem_len as u64, Ordering::Relaxed);
                for chunk in mic_vad.push("mic", &rem_mic) {
                    let _ = vad_tx.send(chunk);
                }
                for chunk in sys_vad.push("system", &rem_sys) {
                    let _ = vad_tx.send(chunk);
                }
            }
        }

        if let Some(chunk) = mic_vad.flush("mic") {
            let _ = vad_tx.send(chunk);
        }
        if let Some(chunk) = sys_vad.flush("system") {
            let _ = vad_tx.send(chunk);
        }
        let _ = writer.finalize();
    })
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use wasapi::{
        get_default_device, DeviceCollection, Direction, SampleType, StreamMode,
    };

    pub fn list_devices() -> Vec<AudioDeviceInfo> {
        let mut out = Vec::new();
        let _ = wasapi::initialize_mta();

        let default_mic_id = get_default_device(&Direction::Capture)
            .ok()
            .and_then(|d| d.get_id().ok());
        let default_render_id = get_default_device(&Direction::Render)
            .ok()
            .and_then(|d| d.get_id().ok());

        if let Ok(col) = DeviceCollection::new(&Direction::Capture) {
            if let Ok(count) = col.get_nbr_devices() {
                for i in 0..count {
                    if let Ok(dev) = col.get_device_at_index(i) {
                        let id = dev.get_id().unwrap_or_default();
                        let name = dev
                            .get_friendlyname()
                            .unwrap_or_else(|_| "Microphone".into());
                        let is_default = default_mic_id.as_deref() == Some(id.as_str());
                        out.push(AudioDeviceInfo {
                            id,
                            name,
                            kind: "mic".into(),
                            is_default,
                        });
                    }
                }
            }
        }

        if let Ok(col) = DeviceCollection::new(&Direction::Render) {
            if let Ok(count) = col.get_nbr_devices() {
                for i in 0..count {
                    if let Ok(dev) = col.get_device_at_index(i) {
                        let id = dev.get_id().unwrap_or_default();
                        let name = dev
                            .get_friendlyname()
                            .unwrap_or_else(|_| "System Output".into());
                        let is_default = default_render_id.as_deref() == Some(id.as_str());
                        out.push(AudioDeviceInfo {
                            id,
                            name,
                            kind: "loopback".into(),
                            is_default,
                        });
                    }
                }
            }
        }

        out
    }

    fn open_device_by_id_or_default(
        direction: &Direction,
        device_id: &str,
    ) -> AppResult<wasapi::Device> {
        if !device_id.trim().is_empty() {
            if let Ok(col) = DeviceCollection::new(direction) {
                if let Ok(count) = col.get_nbr_devices() {
                    for i in 0..count {
                        if let Ok(dev) = col.get_device_at_index(i) {
                            if dev.get_id().ok().as_deref() == Some(device_id) {
                                return Ok(dev);
                            }
                        }
                    }
                }
            }
        }
        get_default_device(direction)
            .map_err(|e| AppError::Audio(format!("No audio device available: {e}")))
    }

    fn decode_wasapi_bytes_to_mono_f32(
        bytes: &[u8],
        channels: usize,
        bits_per_sample: usize,
        sample_type: &SampleType,
    ) -> Vec<f32> {
        let mut floats = Vec::new();
        match (sample_type, bits_per_sample) {
            (SampleType::Float, 32) => {
                for chunk in bytes.chunks_exact(4) {
                    let v = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                    floats.push(v);
                }
            }
            (SampleType::Int, 16) => {
                for chunk in bytes.chunks_exact(2) {
                    let v = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / i16::MAX as f32;
                    floats.push(v);
                }
            }
            (SampleType::Int, 32) => {
                for chunk in bytes.chunks_exact(4) {
                    let v = i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as f32
                        / i32::MAX as f32;
                    floats.push(v);
                }
            }
            _ => {
                for chunk in bytes.chunks_exact(2) {
                    let v = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / i16::MAX as f32;
                    floats.push(v);
                }
            }
        }
        downmix_to_mono(&floats, channels.max(1))
    }

    fn spawn_wasapi_reader(
        app: AppHandle,
        meeting_id: String,
        direction: Direction,
        device_id: String,
        target_buf: Arc<Mutex<VecDeque<f32>>>,
        latest_level: Arc<Mutex<f32>>,
        stop_flag: Arc<AtomicBool>,
        pause_flag: Arc<AtomicBool>,
    ) -> JoinHandle<()> {
        std::thread::spawn(move || {
            let _ = wasapi::initialize_mta();
            let is_loopback = matches!(direction, Direction::Render);
            let warn_kind = if is_loopback { "system" } else { "mic" };
            let label = if is_loopback {
                "System audio (loopback)"
            } else {
                "Microphone"
            };

            let device = match open_device_by_id_or_default(&direction, &device_id) {
                Ok(d) => d,
                Err(e) => {
                    emit_capture_warning(
                        &app,
                        &meeting_id,
                        warn_kind,
                        format!("Failed to open {label} device: {e}. Check Settings → Audio & Detection."),
                    );
                    return;
                }
            };
            let device_name = device
                .get_friendlyname()
                .unwrap_or_else(|_| label.to_string());

            let mut audio_client = match device.get_iaudioclient() {
                Ok(c) => c,
                Err(e) => {
                    emit_capture_warning(
                        &app,
                        &meeting_id,
                        warn_kind,
                        format!("Failed to activate {label} ({device_name}): {e}"),
                    );
                    return;
                }
            };
            let desired_format = match audio_client.get_mixformat() {
                Ok(f) => f,
                Err(e) => {
                    emit_capture_warning(
                        &app,
                        &meeting_id,
                        warn_kind,
                        format!("Failed to read audio format for {label} ({device_name}): {e}"),
                    );
                    return;
                }
            };

            let src_rate = desired_format.get_samplespersec();
            let channels = desired_format.get_nchannels() as usize;
            let bits = desired_format.get_bitspersample() as usize;
            let sample_type = desired_format
                .get_subformat()
                .unwrap_or(SampleType::Float);
            let frame_bytes = (bits / 8).max(1) * channels.max(1);
            let (def_period, _) = audio_client.get_device_period().unwrap_or((100_000, 100_000));

            let event_mode = StreamMode::EventsShared {
                autoconvert: false,
                buffer_duration_hns: def_period.max(200_000),
            };

            let mut h_event = None;
            let mut init_err: Option<String> = None;

            match audio_client.initialize_client(&desired_format, &Direction::Capture, &event_mode) {
                Ok(()) => match audio_client.set_get_eventhandle() {
                    Ok(ev) => {
                        h_event = Some(ev);
                    }
                    Err(e) => {
                        init_err = Some(e.to_string());
                    }
                },
                Err(e) => {
                    init_err = Some(e.to_string());
                }
            }

            if h_event.is_none() {
                audio_client = match device.get_iaudioclient() {
                    Ok(c) => c,
                    Err(e) => {
                        emit_capture_warning(
                            &app,
                            &meeting_id,
                            warn_kind,
                            format!(
                                "Failed to initialize {label} ({device_name}): {}. Check Settings → Audio & Detection.",
                                init_err.unwrap_or_else(|| e.to_string())
                            ),
                        );
                        return;
                    }
                };
                let polling_mode = StreamMode::PollingShared {
                    autoconvert: false,
                    buffer_duration_hns: (def_period * 4).max(1_000_000),
                };
                if let Err(e) =
                    audio_client.initialize_client(&desired_format, &Direction::Capture, &polling_mode)
                {
                    emit_capture_warning(
                        &app,
                        &meeting_id,
                        warn_kind,
                        format!(
                            "Failed to initialize {label} ({device_name}): {e}. Check Settings → Audio & Detection."
                        ),
                    );
                    return;
                }
            }

            let capture_client = match audio_client.get_audiocaptureclient() {
                Ok(c) => c,
                Err(e) => {
                    emit_capture_warning(
                        &app,
                        &meeting_id,
                        warn_kind,
                        format!("Failed to create capture client for {label} ({device_name}): {e}"),
                    );
                    return;
                }
            };
            if let Err(e) = audio_client.start_stream() {
                emit_capture_warning(
                    &app,
                    &meeting_id,
                    warn_kind,
                    format!("Failed to start {label} ({device_name}): {e}"),
                );
                return;
            }

            let mut byte_queue: VecDeque<u8> = VecDeque::new();
            let mut resampler = AudioResampler::new(src_rate, 16_000);
            let mut hpf = HighPassFilter::new(80.0, 16_000);
            let mut last_loopback_tick = Instant::now();

            while !stop_flag.load(Ordering::Relaxed) {
                if let Some(ref ev) = h_event {
                    let _ = ev.wait_for_event(25);
                } else {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }

                let paused = pause_flag.load(Ordering::Relaxed);
                let mut got_audio = false;
                while let Ok(Some(frames)) = capture_client.get_next_packet_size() {
                    if frames == 0 {
                        break;
                    }
                    if let Ok(buf_flags) = capture_client.read_from_device_to_deque(&mut byte_queue) {
                        if !byte_queue.is_empty() {
                            if paused {
                                byte_queue.clear();
                                *latest_level.lock().unwrap() = 0.0;
                                continue;
                            }
                            got_audio = true;
                            let bytes: Vec<u8> = byte_queue.drain(..).collect();
                            if buf_flags.silent {
                                let silent_mono = vec![0.0f32; bytes.len() / frame_bytes];
                                let samples_16k = resampler.process(&silent_mono);
                                *latest_level.lock().unwrap() = 0.0;
                                if !samples_16k.is_empty() {
                                    target_buf.lock().unwrap().extend(samples_16k);
                                }
                            } else {
                                let mono = decode_wasapi_bytes_to_mono_f32(
                                    &bytes,
                                    channels,
                                    bits,
                                    &sample_type,
                                );
                                let mut samples_16k = resampler.process(&mono);
                                if !is_loopback && !samples_16k.is_empty() {
                                    hpf.process_in_place(&mut samples_16k);
                                }
                                if !samples_16k.is_empty() {
                                    *latest_level.lock().unwrap() = rms_level(&samples_16k);
                                    target_buf.lock().unwrap().extend(samples_16k);
                                }
                            }
                        }
                    } else {
                        break;
                    }
                }

                if paused {
                    *latest_level.lock().unwrap() = 0.0;
                    last_loopback_tick = Instant::now();
                } else if got_audio && is_loopback {
                    last_loopback_tick = Instant::now();
                } else if !got_audio && is_loopback {
                    // Loopback streams stay silent when no app is playing audio; emit elapsed zeros so L/R stay aligned
                    *latest_level.lock().unwrap() = 0.0;
                    let elapsed_ms = last_loopback_tick.elapsed().as_millis() as usize;
                    if elapsed_ms >= 20 {
                        let zeros = (elapsed_ms * 16).min(1600);
                        let mut q = target_buf.lock().unwrap();
                        if q.len() < 3200 {
                            q.extend(std::iter::repeat_n(0.0f32, zeros));
                        }
                        last_loopback_tick = Instant::now();
                    }
                }
            }

            let mut tail = resampler.flush();
            if !is_loopback && !tail.is_empty() {
                hpf.process_in_place(&mut tail);
            }
            if !tail.is_empty() {
                target_buf.lock().unwrap().extend(tail);
            }

            let _ = audio_client.stop_stream();
        })
    }

    pub fn start_dual_capture(
        app: AppHandle,
        meeting_id: String,
        wav_path: PathBuf,
        mic_device_id: String,
        loopback_device_id: String,
        vad_tx: mpsc::UnboundedSender<VadChunk>,
    ) -> AppResult<RecordingHandle> {
        if let Some(parent) = wav_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        let pause_flag = Arc::new(AtomicBool::new(false));
        let recorded_frames = Arc::new(AtomicU64::new(0));
        let mic_buf = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let sys_buf = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let mic_lvl = Arc::new(Mutex::new(0.0f32));
        let sys_lvl = Arc::new(Mutex::new(0.0f32));

        let t_mic = spawn_wasapi_reader(
            app.clone(),
            meeting_id.clone(),
            Direction::Capture,
            mic_device_id,
            mic_buf.clone(),
            mic_lvl.clone(),
            stop_flag.clone(),
            pause_flag.clone(),
        );
        let t_sys = spawn_wasapi_reader(
            app.clone(),
            meeting_id.clone(),
            Direction::Render,
            loopback_device_id,
            sys_buf.clone(),
            sys_lvl.clone(),
            stop_flag.clone(),
            pause_flag.clone(),
        );

        let t_mix = spawn_stereo_mixer(
            app,
            meeting_id.clone(),
            wav_path.clone(),
            mic_buf,
            sys_buf,
            mic_lvl,
            sys_lvl,
            stop_flag.clone(),
            pause_flag.clone(),
            recorded_frames.clone(),
            vad_tx,
        );

        Ok(RecordingHandle {
            meeting_id,
            wav_path,
            stop_flag,
            pause_flag,
            recorded_frames,
            threads: vec![t_mic, t_sys, t_mix],
            _wake_lock: WakeLockGuard::acquire(),
        })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::io::{BufRead, BufReader, Read};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::sync::atomic::AtomicU64;
    use tauri::Manager;

    const SCK_HELPER_BYTES: &[u8] = include_bytes!(env!("FOLIO_SCK_HELPER"));

    fn is_virtual_loopback_name(name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        lower.contains("blackhole")
            || lower.contains("loopback")
            || lower.contains("soundflower")
    }

    pub fn list_devices() -> Vec<AudioDeviceInfo> {
        let mut out = Vec::new();
        let host = cpal::default_host();
        let default_name = host
            .default_input_device()
            .and_then(|d| d.name().ok());

        if let Ok(devs) = host.input_devices() {
            for dev in devs {
                if let Ok(name) = dev.name() {
                    let is_default = default_name.as_deref() == Some(name.as_str());
                    out.push(AudioDeviceInfo {
                        id: name.clone(),
                        name: name.clone(),
                        kind: "mic".into(),
                        is_default,
                    });
                    if is_virtual_loopback_name(&name) {
                        out.push(AudioDeviceInfo {
                            id: name.clone(),
                            name: format!("{name} (Virtual Audio)"),
                            kind: "loopback".into(),
                            is_default: false,
                        });
                    }
                }
            }
        }

        out.insert(
            0,
            AudioDeviceInfo {
                id: "sck-system-audio".into(),
                name: "System Audio (macOS ScreenCaptureKit)".into(),
                kind: "loopback".into(),
                is_default: true,
            },
        );
        out
    }

    fn resolve_sck_helper_binary(app_data_dir: Option<&Path>) -> Option<PathBuf> {
        if let Some(compiled) = option_env!("FOLIO_SCK_HELPER") {
            if !compiled.is_empty() {
                let p = PathBuf::from(compiled);
                if std::fs::metadata(&p)
                    .map(|m| m.is_file() && m.len() == SCK_HELPER_BYTES.len() as u64)
                    .unwrap_or(false)
                {
                    return Some(p);
                }
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                for cand in [
                    dir.join("folio-sck-audio"),
                    dir.join("../Resources/folio-sck-audio"),
                ] {
                    if std::fs::metadata(&cand)
                        .map(|m| m.is_file() && m.len() == SCK_HELPER_BYTES.len() as u64)
                        .unwrap_or(false)
                    {
                        return Some(cand);
                    }
                }
            }
        }

        let base_dir = app_data_dir
            .map(|p| p.to_path_buf())
            .or_else(|| dirs::data_dir().map(|d| d.join("com.folio.meetnotetaker")))?;
        let bin_dir = base_dir.join("bin");
        if std::fs::create_dir_all(&bin_dir).is_err() {
            return None;
        }
        let target = bin_dir.join("folio-sck-audio");
        if std::fs::read(&target).ok().as_deref() == Some(SCK_HELPER_BYTES) {
            let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
            return Some(target);
        }

        let tmp = bin_dir.join(format!("folio-sck-audio.tmp.{}", std::process::id()));
        if std::fs::write(&tmp, SCK_HELPER_BYTES).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return None;
        }
        if std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return None;
        }
        if std::fs::rename(&tmp, &target).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return None;
        }
        Some(target)
    }

    fn sleep_interruptible(stop_flag: &AtomicBool, total: Duration) {
        let start = Instant::now();
        while !stop_flag.load(Ordering::Relaxed) && start.elapsed() < total {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn spawn_cpal_input_reader(
        app: AppHandle,
        meeting_id: String,
        kind: &'static str,
        device_id: String,
        target_buf: Arc<Mutex<VecDeque<f32>>>,
        latest_level: Arc<Mutex<f32>>,
        stop_flag: Arc<AtomicBool>,
        pause_flag: Arc<AtomicBool>,
    ) -> JoinHandle<()> {
        std::thread::spawn(move || {
            let mut consecutive_failures = 0u32;
            let mut warned = false;

            while !stop_flag.load(Ordering::Relaxed) {
                let host = cpal::default_host();
                let follow_default = device_id.trim().is_empty();
                let device = if !follow_default {
                    host.input_devices()
                        .ok()
                        .and_then(|mut it| {
                            it.find(|d| d.name().ok().as_deref() == Some(device_id.as_str()))
                        })
                        .or_else(|| host.default_input_device())
                } else {
                    host.default_input_device()
                };

                let Some(device) = device else {
                    consecutive_failures += 1;
                    if consecutive_failures >= 5 && !warned {
                        warned = true;
                        emit_capture_warning(
                            &app,
                            &meeting_id,
                            kind,
                            "No microphone input device is available. Check your Bluetooth or system audio settings.",
                        );
                    }
                    sleep_interruptible(&stop_flag, Duration::from_millis(300));
                    continue;
                };

                let opened_name = device.name().ok();
                let Ok(supported) = device.default_input_config() else {
                    consecutive_failures += 1;
                    if consecutive_failures >= 5 && !warned {
                        warned = true;
                        emit_capture_warning(
                            &app,
                            &meeting_id,
                            kind,
                            "Failed to read input format from microphone device.",
                        );
                    }
                    sleep_interruptible(&stop_flag, Duration::from_millis(300));
                    continue;
                };

                let sample_format = supported.sample_format();
                let src_rate = supported.sample_rate().0;
                let channels = supported.channels() as usize;
                let config: cpal::StreamConfig = supported.into();

                let buf_clone = target_buf.clone();
                let lvl_clone = latest_level.clone();
                let resampler = Arc::new(Mutex::new(AudioResampler::new(src_rate, 16_000)));
                let hpf = Arc::new(Mutex::new(HighPassFilter::new(80.0, 16_000)));
                let resampler_cb = resampler.clone();
                let hpf_cb = hpf.clone();
                let stream_started = Instant::now();
                let last_cb_ms = Arc::new(AtomicU64::new(0));
                let last_cb_ms_cb = last_cb_ms.clone();
                let stream_errored = Arc::new(AtomicBool::new(false));
                let stream_errored_cb = stream_errored.clone();
                let pause_cb = pause_flag.clone();

                let push_f32 = move |interleaved: &[f32]| {
                    last_cb_ms_cb.store(
                        stream_started.elapsed().as_millis() as u64,
                        Ordering::Relaxed,
                    );
                    if pause_cb.load(Ordering::Relaxed) {
                        *lvl_clone.lock().unwrap() = 0.0;
                        return;
                    }
                    let mono = downmix_to_mono(interleaved, channels.max(1));
                    let mut samples_16k = resampler_cb.lock().unwrap().process(&mono);
                    if !samples_16k.is_empty() {
                        hpf_cb.lock().unwrap().process_in_place(&mut samples_16k);
                        *lvl_clone.lock().unwrap() = rms_level(&samples_16k);
                        buf_clone.lock().unwrap().extend(samples_16k);
                    }
                };

                let err_fn = move |err| {
                    eprintln!("cpal input stream error: {err}");
                    stream_errored_cb.store(true, Ordering::Relaxed);
                };

                let stream = match sample_format {
                    cpal::SampleFormat::F32 => {
                        let cb = push_f32.clone();
                        device.build_input_stream(
                            &config,
                            move |data: &[f32], _| cb(data),
                            err_fn,
                            None,
                        )
                    }
                    cpal::SampleFormat::I16 => {
                        let cb = push_f32.clone();
                        device.build_input_stream(
                            &config,
                            move |data: &[i16], _| {
                                let floats: Vec<f32> =
                                    data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
                                cb(&floats);
                            },
                            err_fn,
                            None,
                        )
                    }
                    cpal::SampleFormat::U16 => {
                        let cb = push_f32.clone();
                        device.build_input_stream(
                            &config,
                            move |data: &[u16], _| {
                                let floats: Vec<f32> = data
                                    .iter()
                                    .map(|&s| (s as f32 - 32768.0) / 32768.0)
                                    .collect();
                                cb(&floats);
                            },
                            err_fn,
                            None,
                        )
                    }
                    cpal::SampleFormat::I32 => {
                        let cb = push_f32.clone();
                        device.build_input_stream(
                            &config,
                            move |data: &[i32], _| {
                                let floats: Vec<f32> =
                                    data.iter().map(|&s| s as f32 / i32::MAX as f32).collect();
                                cb(&floats);
                            },
                            err_fn,
                            None,
                        )
                    }
                    _ => {
                        consecutive_failures += 1;
                        if consecutive_failures >= 5 && !warned {
                            warned = true;
                            emit_capture_warning(
                                &app,
                                &meeting_id,
                                kind,
                                format!("Unsupported audio sample format: {sample_format:?}"),
                            );
                        }
                        sleep_interruptible(&stop_flag, Duration::from_millis(300));
                        continue;
                    }
                };

                let Ok(stream) = stream else {
                    consecutive_failures += 1;
                    if consecutive_failures >= 5 && !warned {
                        warned = true;
                        emit_capture_warning(
                            &app,
                            &meeting_id,
                            kind,
                            "Unable to open microphone stream. Check Microphone permission in System Settings.",
                        );
                    }
                    sleep_interruptible(&stop_flag, Duration::from_millis(300));
                    continue;
                };

                if stream.play().is_err() {
                    consecutive_failures += 1;
                    if consecutive_failures >= 5 && !warned {
                        warned = true;
                        emit_capture_warning(
                            &app,
                            &meeting_id,
                            kind,
                            "Unable to start microphone stream.",
                        );
                    }
                    drop(stream);
                    sleep_interruptible(&stop_flag, Duration::from_millis(300));
                    continue;
                }

                consecutive_failures = 0;
                let mut tick = 0u32;

                while !stop_flag.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(20));
                    if stream_errored.load(Ordering::Relaxed) {
                        eprintln!("cpal input stream errored; reconnecting...");
                        break;
                    }
                    let elapsed_open_ms = stream_started.elapsed().as_millis() as u64;
                    let last_ms = last_cb_ms.load(Ordering::Relaxed);
                    if elapsed_open_ms > 3000 && elapsed_open_ms.saturating_sub(last_ms) > 2500 {
                        eprintln!("cpal input stream stalled (likely Bluetooth profile switch); reconnecting...");
                        break;
                    }
                    tick = tick.wrapping_add(1);
                    if follow_default && tick % 50 == 0 {
                        let current_default =
                            host.default_input_device().and_then(|d| d.name().ok());
                        if current_default.is_some() && current_default != opened_name {
                            eprintln!(
                                "default input device changed ({:?} -> {:?}); reconnecting...",
                                opened_name, current_default
                            );
                            break;
                        }
                    }
                }

                drop(stream);
                let mut tail = resampler.lock().unwrap().flush();
                if !tail.is_empty() && !pause_flag.load(Ordering::Relaxed) {
                    hpf.lock().unwrap().process_in_place(&mut tail);
                    target_buf.lock().unwrap().extend(tail);
                }

                if !stop_flag.load(Ordering::Relaxed) {
                    sleep_interruptible(&stop_flag, Duration::from_millis(300));
                }
            }
        })
    }

    fn spawn_sck_system_reader(
        app: AppHandle,
        meeting_id: String,
        app_data_dir: Option<PathBuf>,
        target_buf: Arc<Mutex<VecDeque<f32>>>,
        latest_level: Arc<Mutex<f32>>,
        stop_flag: Arc<AtomicBool>,
        pause_flag: Arc<AtomicBool>,
    ) -> JoinHandle<()> {
        std::thread::spawn(move || {
            let Some(helper) = resolve_sck_helper_binary(app_data_dir.as_deref()) else {
                emit_capture_warning(
                    &app,
                    &meeting_id,
                    "system",
                    "macOS system audio helper could not be initialized. Reinstall or check app permissions.",
                );
                return;
            };

            const MAX_RESTARTS: usize = 8;
            let mut restarts = 0usize;

            while !stop_flag.load(Ordering::Relaxed) {
                let Ok(mut child) = Command::new(&helper)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                else {
                    emit_capture_warning(
                        &app,
                        &meeting_id,
                        "system",
                        "Failed to launch macOS system audio capture helper.",
                    );
                    return;
                };

                let Some(mut stdout) = child.stdout.take() else {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                };
                let stderr_pipe = child.stderr.take();

                let stderr_buf = Arc::new(Mutex::new(String::new()));
                let stderr_buf_c = stderr_buf.clone();
                let stderr_thread = std::thread::spawn(move || {
                    if let Some(err) = stderr_pipe {
                        let reader = BufReader::new(err);
                        for line in reader.lines().map_while(Result::ok) {
                            eprintln!("[sck] {line}");
                            let mut guard = stderr_buf_c.lock().unwrap();
                            if !guard.is_empty() {
                                guard.push('\n');
                            }
                            guard.push_str(&line);
                        }
                    }
                });

                let buf_clone = target_buf.clone();
                let lvl_clone = latest_level.clone();
                let pause_reader = pause_flag.clone();
                let stdout_thread = std::thread::spawn(move || {
                    let mut raw = [0u8; 8192];
                    let mut parser = FolaPacketParser::new();
                    let mut resampler = DynamicResampler::new();
                    loop {
                        match stdout.read(&mut raw) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                parser.push(&raw[..n]);
                                while let Some((rate, mono)) = parser.next_packet() {
                                    if pause_reader.load(Ordering::Relaxed) {
                                        *lvl_clone.lock().unwrap() = 0.0;
                                        continue;
                                    }
                                    let samples_16k = resampler.process(rate, &mono);
                                    if !samples_16k.is_empty() {
                                        *lvl_clone.lock().unwrap() = rms_level(&samples_16k);
                                        buf_clone.lock().unwrap().extend(samples_16k);
                                    }
                                }
                            }
                        }
                    }
                    let tail = resampler.flush();
                    if !tail.is_empty() && !pause_reader.load(Ordering::Relaxed) {
                        buf_clone.lock().unwrap().extend(tail);
                    }
                });

                let mut exited_early = None;
                while !stop_flag.load(Ordering::Relaxed) {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            exited_early = Some(status);
                            break;
                        }
                        Ok(None) => std::thread::sleep(Duration::from_millis(30)),
                        Err(_) => break,
                    }
                }

                if stop_flag.load(Ordering::Relaxed) && exited_early.is_none() {
                    let pid_str = child.id().to_string();
                    let _ = Command::new("kill").args(["-TERM", &pid_str]).status();
                    let wait_start = Instant::now();
                    let mut waited = false;
                    while wait_start.elapsed() < Duration::from_millis(500) {
                        if let Ok(Some(_)) = child.try_wait() {
                            waited = true;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    if !waited {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                } else if exited_early.is_none() {
                    let _ = child.wait();
                }

                let _ = stdout_thread.join();
                let _ = stderr_thread.join();

                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }

                let status_code = exited_early.and_then(|s| s.code());
                let stderr_text = stderr_buf.lock().unwrap().trim().to_string();
                let stderr_lower = stderr_text.to_ascii_lowercase();
                let is_perm_denied = status_code == Some(2)
                    || stderr_lower.contains("sck_permission_denied")
                    || stderr_lower.contains("-3801")
                    || stderr_lower.contains("declined")
                    || stderr_lower.contains("not permitted");

                if is_perm_denied {
                    emit_capture_warning(
                        &app,
                        &meeting_id,
                        "system",
                        "System audio capture needs macOS Screen & System Audio Recording permission. Open System Settings → Privacy & Security → Screen & System Audio Recording, enable Folio, and restart the app.",
                    );
                    break;
                }

                restarts += 1;
                if restarts > MAX_RESTARTS {
                    let detail = if stderr_text.is_empty() {
                        format!("exit status {:?}", status_code)
                    } else {
                        stderr_text
                    };
                    emit_capture_warning(
                        &app,
                        &meeting_id,
                        "system",
                        format!("System audio capture stopped unexpectedly ({detail})."),
                    );
                    break;
                }

                eprintln!(
                    "[sck] helper exited early (code={:?}, stderr={stderr_text}); restarting ({restarts}/{MAX_RESTARTS})...",
                    status_code
                );
                sleep_interruptible(&stop_flag, Duration::from_millis(500));
            }
        })
    }

    pub fn start_dual_capture(
        app: AppHandle,
        meeting_id: String,
        wav_path: PathBuf,
        mic_device_id: String,
        loopback_device_id: String,
        vad_tx: mpsc::UnboundedSender<VadChunk>,
    ) -> AppResult<RecordingHandle> {
        if let Some(parent) = wav_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let app_data_dir = app.path().app_data_dir().ok();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let pause_flag = Arc::new(AtomicBool::new(false));
        let recorded_frames = Arc::new(AtomicU64::new(0));
        let mic_buf = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let sys_buf = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let mic_lvl = Arc::new(Mutex::new(0.0f32));
        let sys_lvl = Arc::new(Mutex::new(0.0f32));

        let t_mic = spawn_cpal_input_reader(
            app.clone(),
            meeting_id.clone(),
            "mic",
            mic_device_id,
            mic_buf.clone(),
            mic_lvl.clone(),
            stop_flag.clone(),
            pause_flag.clone(),
        );

        let use_virtual_loopback =
            !loopback_device_id.trim().is_empty() && loopback_device_id != "sck-system-audio";
        let t_sys = if use_virtual_loopback {
            spawn_cpal_input_reader(
                app.clone(),
                meeting_id.clone(),
                "system",
                loopback_device_id,
                sys_buf.clone(),
                sys_lvl.clone(),
                stop_flag.clone(),
                pause_flag.clone(),
            )
        } else {
            spawn_sck_system_reader(
                app.clone(),
                meeting_id.clone(),
                app_data_dir,
                sys_buf.clone(),
                sys_lvl.clone(),
                stop_flag.clone(),
                pause_flag.clone(),
            )
        };

        let t_mix = spawn_stereo_mixer(
            app,
            meeting_id.clone(),
            wav_path.clone(),
            mic_buf,
            sys_buf,
            mic_lvl,
            sys_lvl,
            stop_flag.clone(),
            pause_flag.clone(),
            recorded_frames.clone(),
            vad_tx,
        );

        Ok(RecordingHandle {
            meeting_id,
            wav_path,
            stop_flag,
            pause_flag,
            recorded_frames,
            threads: vec![t_mic, t_sys, t_mix],
            _wake_lock: WakeLockGuard::acquire(),
        })
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    use super::*;

    pub fn list_devices() -> Vec<AudioDeviceInfo> {
        vec![
            AudioDeviceInfo {
                id: "default-mic".into(),
                name: "Default Microphone".into(),
                kind: "mic".into(),
                is_default: true,
            },
            AudioDeviceInfo {
                id: "default-loopback".into(),
                name: "System Audio (macOS CoreAudio/ScreenCaptureKit)".into(),
                kind: "loopback".into(),
                is_default: true,
            },
        ]
    }

    pub fn start_dual_capture(
        _app: AppHandle,
        _meeting_id: String,
        _wav_path: PathBuf,
        _mic_device_id: String,
        _loopback_device_id: String,
        _vad_tx: mpsc::UnboundedSender<VadChunk>,
    ) -> AppResult<RecordingHandle> {
        Err(AppError::Audio(
            "Live capture on this OS requires the CoreAudio/ScreenCaptureKit backend. Import an audio file instead.".into(),
        ))
    }
}

pub fn list_audio_devices() -> Vec<AudioDeviceInfo> {
    platform::list_devices()
}

pub fn start_dual_capture(
    app: AppHandle,
    meeting_id: String,
    wav_path: PathBuf,
    mic_device_id: String,
    loopback_device_id: String,
    vad_tx: mpsc::UnboundedSender<VadChunk>,
) -> AppResult<RecordingHandle> {
    platform::start_dual_capture(
        app,
        meeting_id,
        wav_path,
        mic_device_id,
        loopback_device_id,
        vad_tx,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_fola_packet(sample_rate: u32, samples: &[f32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + samples.len() * 4);
        out.extend_from_slice(FOLA_MAGIC);
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        for &s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    #[test]
    fn fola_parser_handles_fragmentation_noise_and_invalid_headers() {
        let mut parser = FolaPacketParser::new();

        let p1 = build_fola_packet(48_000, &[0.25, -0.5, 0.75]);
        let p2 = build_fola_packet(16_000, &[0.1, -0.2]);

        // Leading stray noise + false FOLA header with invalid sample rate (0) + valid p1 + valid p2
        let mut stream = Vec::new();
        stream.extend_from_slice(b"junk framework log\n");
        stream.extend_from_slice(b"FOLA");
        stream.extend_from_slice(&0u32.to_le_bytes()); // invalid sample rate
        stream.extend_from_slice(&4u32.to_le_bytes());
        stream.extend_from_slice(&p1);
        stream.extend_from_slice(&p2);

        // Feed in small irregular slices (including 1-byte and 3-byte slices across boundaries)
        let mut decoded = Vec::new();
        for chunk in stream.chunks(5) {
            parser.push(chunk);
            while let Some(pkt) = parser.next_packet() {
                decoded.push(pkt);
            }
        }

        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded[0].0, 48_000);
        assert_eq!(decoded[0].1, vec![0.25, -0.5, 0.75]);
        assert_eq!(decoded[1].0, 16_000);
        assert_eq!(decoded[1].1, vec![0.1, -0.2]);
    }

    #[test]
    fn dynamic_resampler_handles_sample_rate_switch() {
        let mut resampler = DynamicResampler::new();
        // 48 kHz -> 16 kHz (0.5s = 24000 samples -> ~8000 samples)
        let in_48k: Vec<f32> = (0..24_000)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 48_000.0).sin() * 0.4)
            .collect();
        let mut out = resampler.process(48_000, &in_48k);
        // Switch mid-stream to 16 kHz (Bluetooth HFP profile switch): 0.5s = 8000 samples
        let in_16k: Vec<f32> = (0..8_000)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 16_000.0).sin() * 0.4)
            .collect();
        out.extend(resampler.process(16_000, &in_16k));
        out.extend(resampler.flush());

        // Total ~1.0s at 16 kHz -> ~16000 samples
        assert!(
            (15_900..=16_100).contains(&out.len()),
            "expected ~16000 samples after 48k->16k switch, got {}",
            out.len()
        );
    }
}
