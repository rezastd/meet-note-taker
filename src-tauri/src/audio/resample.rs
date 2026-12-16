/// Linear-interpolated resampler for mono f32 audio frames.
pub fn resample_mono_f32(input: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if input.is_empty() || from_rate == 0 || to_rate == 0 {
        return Vec::new();
    }
    if from_rate == to_rate {
        return input.to_vec();
    }
    let ratio = from_rate as f64 / to_rate as f64;
    let out_len = ((input.len() as f64) / ratio).round() as usize;
    let mut out = Vec::with_capacity(out_len);

    for i in 0..out_len {
        let src_pos = (i as f64) * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;
        let s0 = input[idx.min(input.len() - 1)];
        let s1 = input[(idx + 1).min(input.len() - 1)];
        out.push(s0 + (s1 - s0) * frac);
    }
    out
}

/// Downmix interleaved multi-channel f32 audio to mono f32.
pub fn downmix_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    let frames = interleaved.len() / channels;
    let mut mono = Vec::with_capacity(frames);
    let inv = 1.0 / channels as f32;
    for f in 0..frames {
        let base = f * channels;
        let mut sum = 0.0f32;
        for c in 0..channels {
            sum += interleaved[base + c];
        }
        mono.push(sum * inv);
    }
    mono
}

/// Compute normalized RMS level in [0.0, 1.0] for UI acoustic meters.
pub fn rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|s| s * s).sum();
    let rms = (sum_sq / samples.len() as f32).sqrt();
    // Apply gentle perceptual scaling so normal speech reads ~0.25-0.85
    (rms * 3.5).min(1.0)
}

pub fn f32_to_i16(sample: f32) -> i16 {
    let clamped = sample.clamp(-1.0, 1.0);
    (clamped * i16::MAX as f32).round() as i16
}

/// Energy-based Voice Activity Detection chunker for live streaming transcription.
/// Splits speech into utterances between 1.2s and 14s at 16 kHz.
pub struct VadChunker {
    sample_rate: u32,
    threshold_rms: f32,
    hangover_samples: usize,
    min_chunk_samples: usize,
    max_chunk_samples: usize,
    buffer: Vec<f32>,
    in_speech: bool,
    silence_counter: usize,
    speech_samples: usize,
    total_samples_seen: u64,
    chunk_start_sample: u64,
}

#[derive(Debug, Clone)]
pub struct VadChunk {
    pub channel: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub samples: Vec<f32>,
}

impl VadChunker {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            threshold_rms: 0.012,
            hangover_samples: (sample_rate as usize * 700) / 1000,
            min_chunk_samples: (sample_rate as usize * 1200) / 1000,
            max_chunk_samples: sample_rate as usize * 14,
            buffer: Vec::new(),
            in_speech: false,
            silence_counter: 0,
            speech_samples: 0,
            total_samples_seen: 0,
            chunk_start_sample: 0,
        }
    }

    pub fn push(&mut self, channel: &str, samples: &[f32]) -> Vec<VadChunk> {
        let mut emitted = Vec::new();
        // Process in 20ms frames
        let frame_size = (self.sample_rate as usize / 50).max(1);
        for frame in samples.chunks(frame_size) {
            let sum_sq: f32 = frame.iter().map(|s| s * s).sum();
            let rms = (sum_sq / frame.len() as f32).sqrt();
            let active = rms >= self.threshold_rms;

            if active {
                if !self.in_speech {
                    self.in_speech = true;
                    self.chunk_start_sample = self.total_samples_seen;
                    self.buffer.clear();
                    self.speech_samples = 0;
                }
                self.silence_counter = 0;
                self.speech_samples += frame.len();
                self.buffer.extend_from_slice(frame);
            } else if self.in_speech {
                self.silence_counter += frame.len();
                self.buffer.extend_from_slice(frame);
                if self.silence_counter >= self.hangover_samples {
                    if self.speech_samples >= self.min_chunk_samples / 3
                        && self.buffer.len() >= self.min_chunk_samples
                    {
                        emitted.push(self.take_chunk(channel));
                    } else {
                        self.buffer.clear();
                    }
                    self.in_speech = false;
                    self.silence_counter = 0;
                    self.speech_samples = 0;
                }
            }

            self.total_samples_seen += frame.len() as u64;

            if self.in_speech && self.buffer.len() >= self.max_chunk_samples {
                emitted.push(self.take_chunk(channel));
                self.chunk_start_sample = self.total_samples_seen;
                self.silence_counter = 0;
                self.speech_samples = 0;
            }
        }
        emitted
    }

    pub fn flush(&mut self, channel: &str) -> Option<VadChunk> {
        if self.in_speech && self.buffer.len() >= self.min_chunk_samples {
            let chunk = self.take_chunk(channel);
            self.in_speech = false;
            self.silence_counter = 0;
            self.speech_samples = 0;
            Some(chunk)
        } else {
            self.buffer.clear();
            self.in_speech = false;
            None
        }
    }

    fn take_chunk(&mut self, channel: &str) -> VadChunk {
        let samples = std::mem::take(&mut self.buffer);
        let start_ms = ((self.chunk_start_sample * 1000) / self.sample_rate as u64) as i64;
        let end_ms = start_ms + ((samples.len() as u64 * 1000) / self.sample_rate as u64) as i64;
        VadChunk {
            channel: channel.to_string(),
            start_ms,
            end_ms,
            samples,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_and_downmixes_accurately() {
        let stereo = vec![0.5, -0.5, 0.25, 0.75];
        let mono = downmix_to_mono(&stereo, 2);
        assert_eq!(mono.len(), 2);
        assert!((mono[0] - 0.0).abs() < 1e-6);
        assert!((mono[1] - 0.5).abs() < 1e-6);

        let input: Vec<f32> = (0..480).map(|i| (i as f32) / 480.0).collect();
        let out = resample_mono_f32(&input, 48000, 16000);
        assert_eq!(out.len(), 160);
    }

    #[test]
    fn vad_emits_speech_chunk_after_silence() {
        let mut vad = VadChunker::new(16000);
        // 2 seconds of tone
        let tone: Vec<f32> = (0..32000)
            .map(|i| 0.25 * (i as f32 * 0.05).sin())
            .collect();
        assert!(vad.push("mic", &tone).is_empty());

        // 1 second of silence triggers hangover
        let silence = vec![0.0f32; 16000];
        let chunks = vad.push("mic", &silence);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].channel, "mic");
        assert!(chunks[0].end_ms > chunks[0].start_ms);
    }
}
