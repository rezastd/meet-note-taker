use crate::audio::resample::{
    downmix_to_mono, f32_to_i16, resample_mono_f32, rms_level, VadChunk, VadChunker,
};
use crate::error::{AppError, AppResult};
use hound::{SampleFormat, WavSpec, WavWriter};
use serde::Serialize;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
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
}

pub struct RecordingHandle {
    pub meeting_id: String,
    pub wav_path: PathBuf,
    stop_flag: Arc<AtomicBool>,
    started_at: Instant,
    threads: Vec<JoinHandle<()>>,
}

impl RecordingHandle {
    pub fn stop(self) -> (PathBuf, i64) {
        self.stop_flag.store(true, Ordering::SeqCst);
        for h in self.threads {
            let _ = h.join();
        }
        let elapsed = self.started_at.elapsed().as_secs() as i64;
        (self.wav_path, elapsed)
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::ptr;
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

    fn decode_wasapi_bytes_to_mono_16k(
        bytes: &[u8],
        channels: usize,
        src_rate: u32,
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
        let mono = downmix_to_mono(&floats, channels.max(1));
        resample_mono_f32(&mono, src_rate, 16_000)
    }

    fn spawn_wasapi_reader(
        direction: Direction,
        device_id: String,
        target_buf: Arc<Mutex<VecDeque<f32>>>,
        latest_level: Arc<Mutex<f32>>,
        stop_flag: Arc<AtomicBool>,
    ) -> JoinHandle<()> {
        std::thread::spawn(move || {
            let _ = wasapi::initialize_mta();
            let device = match open_device_by_id_or_default(&direction, &device_id) {
                Ok(d) => d,
                Err(_) => return,
            };
            let mut audio_client = match device.get_iaudioclient() {
                Ok(c) => c,
                Err(_) => return,
            };
            let desired_format = match audio_client.get_mixformat() {
                Ok(f) => f,
                Err(_) => return,
            };

            let src_rate = desired_format.get_samplespersec();
            let channels = desired_format.get_nchannels() as usize;
            let bits = desired_format.get_bitspersample() as usize;
            let sample_type = desired_format
                .get_subformat()
                .unwrap_or(SampleType::Float);
            let block_align = desired_format.get_blockalign() as usize;

            let mode = StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: 200_000, // 20ms
            };

            // For Render device in Loopback mode, direction passed to initialize_client is Capture
            let init_dir = match direction {
                Direction::Render => Direction::Capture,
                Direction::Capture => Direction::Capture,
            };

            // Note: in wasapi 0.17, loopback capture uses a Render device initialized with Direction::Capture
            if audio_client
                .initialize_client(&desired_format, &init_dir, &mode)
                .is_err()
            {
                return;
            }
            let h_event = match audio_client.set_get_eventhandle() {
                Ok(h) => h,
                Err(_) => return,
            };
            let capture_client = match audio_client.get_audiocaptureclient() {
                Ok(c) => c,
                Err(_) => return,
            };
            if audio_client.start_stream().is_err() {
                return;
            }

            let mut byte_queue: VecDeque<u8> = VecDeque::new();
            let is_loopback = matches!(direction, Direction::Render);

            while !stop_flag.load(Ordering::Relaxed) {
                let wait_res = h_event.wait_for_event(40);
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }

                let mut got_audio = false;
                if wait_res.is_ok() {
                    if let Ok(Some(frames)) = capture_client.get_next_packet_size() {
                        if frames > 0 {
                            let _ = capture_client.read_from_device_to_deque(&mut byte_queue);
                            if !byte_queue.is_empty() {
                                got_audio = true;
                                let bytes: Vec<u8> = byte_queue.drain(..).collect();
                                let samples_16k = decode_wasapi_bytes_to_mono_16k(
                                    &bytes,
                                    channels,
                                    src_rate,
                                    bits,
                                    &sample_type,
                                );
                                if !samples_16k.is_empty() {
                                    *latest_level.lock().unwrap() = rms_level(&samples_16k);
                                    let mut q = target_buf.lock().unwrap();
                                    q.extend(samples_16k);
                                }
                            }
                        }
                    }
                }

                // Loopback streams stay silent when no app is playing audio; emit 20ms of zeros so L/R stay aligned
                if !got_audio && is_loopback {
                    *latest_level.lock().unwrap() = 0.0;
                    let mut q = target_buf.lock().unwrap();
                    if q.len() < 16_000 {
                        q.extend(std::iter::repeat_n(0.0f32, 320));
                    }
                }
                let _ = block_align;
                let _ = ptr::null::<u8>();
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
        let mic_buf = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let sys_buf = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let mic_lvl = Arc::new(Mutex::new(0.0f32));
        let sys_lvl = Arc::new(Mutex::new(0.0f32));

        let t_mic = spawn_wasapi_reader(
            Direction::Capture,
            mic_device_id,
            mic_buf.clone(),
            mic_lvl.clone(),
            stop_flag.clone(),
        );
        let t_sys = spawn_wasapi_reader(
            Direction::Render,
            loopback_device_id,
            sys_buf.clone(),
            sys_lvl.clone(),
            stop_flag.clone(),
        );

        let wav_path_clone = wav_path.clone();
        let stop_mixer = stop_flag.clone();
        let meeting_id_clone = meeting_id.clone();
        let started_at = Instant::now();

        let t_mix = std::thread::spawn(move || {
            let spec = WavSpec {
                channels: 2,
                sample_rate: 16_000,
                bits_per_sample: 16,
                sample_format: SampleFormat::Int,
            };
            let Ok(mut writer) = WavWriter::create(&wav_path_clone, spec) else {
                return;
            };

            let mut mic_vad = VadChunker::new(16_000);
            let mut sys_vad = VadChunker::new(16_000);
            let mut last_emit = Instant::now();

            while !stop_mixer.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(20));

                let mut mic_samples = Vec::new();
                {
                    let mut q = mic_buf.lock().unwrap();
                    let take = q.len().min(3200);
                    mic_samples.extend(q.drain(..take));
                }
                let mut sys_samples = Vec::new();
                {
                    let mut q = sys_buf.lock().unwrap();
                    let take = q.len().min(3200);
                    sys_samples.extend(q.drain(..take));
                }

                let len = mic_samples.len().max(sys_samples.len());
                if len > 0 {
                    mic_samples.resize(len, 0.0);
                    sys_samples.resize(len, 0.0);

                    for i in 0..len {
                        let _ = writer.write_sample(f32_to_i16(mic_samples[i]));
                        let _ = writer.write_sample(f32_to_i16(sys_samples[i]));
                    }

                    for chunk in mic_vad.push("mic", &mic_samples) {
                        let _ = vad_tx.send(chunk);
                    }
                    for chunk in sys_vad.push("system", &sys_samples) {
                        let _ = vad_tx.send(chunk);
                    }
                }

                if last_emit.elapsed() >= Duration::from_millis(80) {
                    last_emit = Instant::now();
                    let _ = app.emit(
                        "audio-level",
                        AudioLevelPayload {
                            meeting_id: meeting_id_clone.clone(),
                            mic_level: *mic_lvl.lock().unwrap(),
                            system_level: *sys_lvl.lock().unwrap(),
                            elapsed_secs: started_at.elapsed().as_secs() as i64,
                        },
                    );
                }
            }

            if let Some(chunk) = mic_vad.flush("mic") {
                let _ = vad_tx.send(chunk);
            }
            if let Some(chunk) = sys_vad.flush("system") {
                let _ = vad_tx.send(chunk);
            }
            let _ = writer.finalize();
        });

        Ok(RecordingHandle {
            meeting_id,
            wav_path,
            stop_flag,
            started_at,
            threads: vec![t_mic, t_sys, t_mix],
        })
    }
}

#[cfg(not(target_os = "windows"))]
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
