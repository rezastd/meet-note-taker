use crate::audio::resample::{
    downmix_to_mono, f32_to_i16, resample_mono_f32, rms_level, VadChunk, VadChunker,
};
use crate::audio::wakelock::WakeLockGuard;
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
    _wake_lock: WakeLockGuard,
}

impl RecordingHandle {
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        self.stop_flag.clone()
    }

    pub fn stop(self) -> (PathBuf, i64) {
        self.stop_flag.store(true, Ordering::SeqCst);
        for h in self.threads {
            let _ = h.join();
        }
        let elapsed = self.started_at.elapsed().as_secs() as i64;
        (self.wav_path, elapsed)
    }
}

#[allow(dead_code)]
fn spawn_stereo_mixer(
    app: AppHandle,
    meeting_id: String,
    wav_path: PathBuf,
    mic_buf: Arc<Mutex<VecDeque<f32>>>,
    sys_buf: Arc<Mutex<VecDeque<f32>>>,
    mic_lvl: Arc<Mutex<f32>>,
    sys_lvl: Arc<Mutex<f32>>,
    stop_flag: Arc<AtomicBool>,
    started_at: Instant,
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

        while !stop_flag.load(Ordering::Relaxed) {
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
                        meeting_id: meeting_id.clone(),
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
    })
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

        let started_at = Instant::now();
        let t_mix = spawn_stereo_mixer(
            app,
            meeting_id.clone(),
            wav_path.clone(),
            mic_buf,
            sys_buf,
            mic_lvl,
            sys_lvl,
            stop_flag.clone(),
            started_at,
            vad_tx,
        );

        Ok(RecordingHandle {
            meeting_id,
            wav_path,
            stop_flag,
            started_at,
            threads: vec![t_mic, t_sys, t_mix],
            _wake_lock: WakeLockGuard::acquire(),
        })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::io::Read;
    use std::process::{Command, Stdio};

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

    fn resolve_sck_helper_binary() -> Option<PathBuf> {
        if let Some(compiled) = option_env!("FOLIO_SCK_HELPER") {
            if !compiled.is_empty() {
                let p = PathBuf::from(compiled);
                if p.is_file() {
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
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
        None
    }

    fn spawn_cpal_input_reader(
        device_id: String,
        target_buf: Arc<Mutex<VecDeque<f32>>>,
        latest_level: Arc<Mutex<f32>>,
        stop_flag: Arc<AtomicBool>,
    ) -> JoinHandle<()> {
        std::thread::spawn(move || {
            let host = cpal::default_host();
            let device = if !device_id.trim().is_empty() {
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
                return;
            };
            let Ok(supported) = device.default_input_config() else {
                return;
            };

            let sample_format = supported.sample_format();
            let src_rate = supported.sample_rate().0;
            let channels = supported.channels() as usize;
            let config: cpal::StreamConfig = supported.into();

            let buf_clone = target_buf.clone();
            let lvl_clone = latest_level.clone();

            let push_f32 = move |interleaved: &[f32]| {
                let mono = downmix_to_mono(interleaved, channels.max(1));
                let samples_16k = resample_mono_f32(&mono, src_rate, 16_000);
                if !samples_16k.is_empty() {
                    *lvl_clone.lock().unwrap() = rms_level(&samples_16k);
                    buf_clone.lock().unwrap().extend(samples_16k);
                }
            };

            let err_fn = |err| {
                eprintln!("cpal input stream error: {err}");
            };

            let stream = match sample_format {
                cpal::SampleFormat::F32 => {
                    let cb = push_f32.clone();
                    device.build_input_stream(&config, move |data: &[f32], _| cb(data), err_fn, None)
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
                _ => return,
            };

            let Ok(stream) = stream else {
                return;
            };
            if stream.play().is_err() {
                return;
            }

            while !stop_flag.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(20));
            }
            drop(stream);
        })
    }

    fn spawn_sck_system_reader(
        target_buf: Arc<Mutex<VecDeque<f32>>>,
        latest_level: Arc<Mutex<f32>>,
        stop_flag: Arc<AtomicBool>,
    ) -> JoinHandle<()> {
        std::thread::spawn(move || {
            let Some(helper) = resolve_sck_helper_binary() else {
                return;
            };
            let Ok(mut child) = Command::new(helper)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                return;
            };

            let Some(mut stdout) = child.stdout.take() else {
                let _ = child.kill();
                let _ = child.wait();
                return;
            };

            let stop_reader = stop_flag.clone();
            let buf_clone = target_buf.clone();
            let lvl_clone = latest_level.clone();

            let reader_thread = std::thread::spawn(move || {
                let mut raw = [0u8; 4096];
                let mut leftover = Vec::<u8>::with_capacity(4);
                while !stop_reader.load(Ordering::Relaxed) {
                    match stdout.read(&mut raw) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            leftover.extend_from_slice(&raw[..n]);
                            let aligned_len = (leftover.len() / 4) * 4;
                            if aligned_len > 0 {
                                let mut samples = Vec::with_capacity(aligned_len / 4);
                                for chunk in leftover[..aligned_len].chunks_exact(4) {
                                    samples.push(f32::from_le_bytes([
                                        chunk[0], chunk[1], chunk[2], chunk[3],
                                    ]));
                                }
                                *lvl_clone.lock().unwrap() = rms_level(&samples);
                                buf_clone.lock().unwrap().extend(samples);
                                leftover.drain(..aligned_len);
                            }
                        }
                    }
                }
            });

            while !stop_flag.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(30));
            }
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader_thread.join();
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

        let t_mic = spawn_cpal_input_reader(
            mic_device_id,
            mic_buf.clone(),
            mic_lvl.clone(),
            stop_flag.clone(),
        );

        let use_virtual_loopback =
            !loopback_device_id.trim().is_empty() && loopback_device_id != "sck-system-audio";
        let t_sys = if use_virtual_loopback {
            spawn_cpal_input_reader(
                loopback_device_id,
                sys_buf.clone(),
                sys_lvl.clone(),
                stop_flag.clone(),
            )
        } else {
            spawn_sck_system_reader(sys_buf.clone(), sys_lvl.clone(), stop_flag.clone())
        };

        let started_at = Instant::now();
        let t_mix = spawn_stereo_mixer(
            app,
            meeting_id.clone(),
            wav_path.clone(),
            mic_buf,
            sys_buf,
            mic_lvl,
            sys_lvl,
            stop_flag.clone(),
            started_at,
            vad_tx,
        );

        Ok(RecordingHandle {
            meeting_id,
            wav_path,
            stop_flag,
            started_at,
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
