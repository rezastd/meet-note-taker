use std::collections::VecDeque;
use std::f64::consts::PI;

/// First-order IIR high-pass filter to remove DC offset and low-frequency rumble on mic input.
pub struct HighPassFilter {
    alpha: f32,
    prev_in: f32,
    prev_out: f32,
}

impl HighPassFilter {
    pub fn new(cutoff_hz: f32, sample_rate: u32) -> Self {
        let sr = sample_rate.max(1) as f32;
        let dt = 1.0 / sr;
        let rc = 1.0 / (2.0 * std::f32::consts::PI * cutoff_hz.max(1.0));
        let alpha = rc / (rc + dt);
        Self {
            alpha,
            prev_in: 0.0,
            prev_out: 0.0,
        }
    }

    pub fn process_in_place(&mut self, samples: &mut [f32]) {
        for s in samples.iter_mut() {
            let x = *s;
            let y = self.alpha * (self.prev_out + x - self.prev_in);
            self.prev_in = x;
            self.prev_out = y;
            *s = y;
        }
    }
}

/// Stateful Blackman-windowed sinc FIR resampler for mono f32 audio.
/// Prevents high-frequency aliasing and packet-boundary clicks across streaming chunks.
pub struct AudioResampler {
    from_rate: u32,
    to_rate: u32,
    ratio: f64,
    fc: f64,
    half_width: usize,
    buffer: Vec<f32>,
    next_pos: f64,
    initialized: bool,
    total_in: usize,
    total_out: usize,
}

impl AudioResampler {
    pub fn new(from_rate: u32, to_rate: u32) -> Self {
        let ratio = if to_rate == 0 {
            1.0
        } else {
            from_rate as f64 / to_rate as f64
        };
        let (fc, half_width) = if from_rate > to_rate && to_rate > 0 {
            let fc = 0.45 / ratio;
            let hw = ((8.0 * ratio).ceil() as usize).clamp(8, 32);
            (fc, hw)
        } else {
            (0.45, 8)
        };
        Self {
            from_rate,
            to_rate,
            ratio,
            fc,
            half_width,
            buffer: Vec::new(),
            next_pos: 0.0,
            initialized: false,
            total_in: 0,
            total_out: 0,
        }
    }

    fn interpolate_at(&self, pos: f64) -> f32 {
        let center = pos.round() as isize;
        let hw = self.half_width as isize;
        let mut acc = 0.0f64;
        let mut w_sum = 0.0f64;
        let len = self.buffer.len() as isize;
        let hw_f = self.half_width as f64;

        for k in -hw..=hw {
            let idx = center + k;
            if idx < 0 || idx >= len {
                continue;
            }
            let x = pos - idx as f64;
            if x.abs() > hw_f {
                continue;
            }
            let a = 2.0 * self.fc * x;
            let sinc = if a.abs() < 1e-9 {
                1.0
            } else {
                (PI * a).sin() / (PI * a)
            };
            let u = x / hw_f;
            let w = 0.42 + 0.5 * (PI * u).cos() + 0.08 * (2.0 * PI * u).cos();
            let coeff = sinc * w;
            acc += self.buffer[idx as usize] as f64 * coeff;
            w_sum += coeff;
        }

        if w_sum.abs() > 1e-9 {
            (acc / w_sum) as f32
        } else {
            0.0
        }
    }

    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if input.is_empty() || self.from_rate == 0 || self.to_rate == 0 {
            return Vec::new();
        }
        if self.from_rate == self.to_rate {
            return input.to_vec();
        }

        if !self.initialized {
            let first = input[0];
            self.buffer.resize(self.half_width, first);
            self.next_pos = self.half_width as f64;
            self.initialized = true;
        }

        self.buffer.extend_from_slice(input);
        self.total_in += input.len();

        let est_out = ((input.len() as f64) / self.ratio).ceil() as usize + 2;
        let mut out = Vec::with_capacity(est_out);

        while (self.next_pos + self.half_width as f64) < self.buffer.len() as f64 {
            out.push(self.interpolate_at(self.next_pos));
            self.total_out += 1;
            self.next_pos += self.ratio;
        }

        let keep_from = (self.next_pos.floor() as usize).saturating_sub(self.half_width);
        if keep_from > 0 && keep_from <= self.buffer.len() {
            self.buffer.drain(..keep_from);
            self.next_pos -= keep_from as f64;
        }

        out
    }

    pub fn flush(&mut self) -> Vec<f32> {
        if self.from_rate == self.to_rate || !self.initialized || self.total_in == 0 {
            return Vec::new();
        }
        let expected_total = ((self.total_in as f64) / self.ratio).round() as usize;
        let last = self.buffer.last().copied().unwrap_or(0.0);
        let pad = self.half_width + 2;
        self.buffer.extend(std::iter::repeat_n(last, pad));

        let mut out = Vec::new();
        while self.total_out < expected_total
            && (self.next_pos + self.half_width as f64) < self.buffer.len() as f64
        {
            out.push(self.interpolate_at(self.next_pos));
            self.total_out += 1;
            self.next_pos += self.ratio;
        }

        self.buffer.clear();
        self.next_pos = 0.0;
        self.initialized = false;
        self.total_in = 0;
        self.total_out = 0;
        out
    }
}

/// Anti-aliased Blackman-windowed sinc resampler for a standalone mono f32 buffer.
pub fn resample_mono_f32(input: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if input.is_empty() || from_rate == 0 || to_rate == 0 {
        return Vec::new();
    }
    if from_rate == to_rate {
        return input.to_vec();
    }
    let mut resampler = AudioResampler::new(from_rate, to_rate);
    let mut out = resampler.process(input);
    out.extend(resampler.flush());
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

/// Adaptive energy-based Voice Activity Detection chunker for live streaming transcription.
/// Includes a 300 ms pre-roll ring buffer, adaptive noise floor with hysteresis,
/// soft pause-seeking cuts after 8 s, and lowest-energy overlap splits at 12 s.
pub struct VadChunker {
    sample_rate: u32,
    noise_floor_rms: f32,
    pre_roll_samples: usize,
    pre_roll: VecDeque<f32>,
    hangover_samples: usize,
    min_chunk_samples: usize,
    soft_max_samples: usize,
    soft_pause_samples: usize,
    hard_max_samples: usize,
    overlap_samples: usize,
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
        Self::with_initial_samples(sample_rate, 0)
    }

    pub fn with_initial_samples(sample_rate: u32, initial_samples: u64) -> Self {
        let sr = sample_rate as usize;
        let pre_roll_samples = (sr * 300) / 1000;
        Self {
            sample_rate,
            noise_floor_rms: 0.005,
            pre_roll_samples,
            pre_roll: VecDeque::with_capacity(pre_roll_samples + 320),
            hangover_samples: (sr * 650) / 1000,
            min_chunk_samples: (sr * 900) / 1000,
            soft_max_samples: sr * 8,
            soft_pause_samples: (sr * 180) / 1000,
            hard_max_samples: sr * 12,
            overlap_samples: (sr * 200) / 1000,
            buffer: Vec::new(),
            in_speech: false,
            silence_counter: 0,
            speech_samples: 0,
            total_samples_seen: initial_samples,
            chunk_start_sample: initial_samples,
        }
    }

    pub fn push(&mut self, channel: &str, samples: &[f32]) -> Vec<VadChunk> {
        let mut emitted = Vec::new();
        // Process in 20ms frames
        let frame_size = (self.sample_rate as usize / 50).max(1);
        for frame in samples.chunks(frame_size) {
            let sum_sq: f32 = frame.iter().map(|s| s * s).sum();
            let rms = (sum_sq / frame.len() as f32).sqrt();
            let enter_thresh = (self.noise_floor_rms * 2.6).max(0.009);
            let stay_thresh = (self.noise_floor_rms * 1.8).max(0.006);

            if !self.in_speech {
                if rms >= enter_thresh {
                    self.in_speech = true;
                    self.chunk_start_sample = self
                        .total_samples_seen
                        .saturating_sub(self.pre_roll.len() as u64);
                    self.buffer.clear();
                    self.buffer.extend(self.pre_roll.iter().copied());
                    self.pre_roll.clear();
                    self.silence_counter = 0;
                    self.speech_samples = frame.len();
                    self.buffer.extend_from_slice(frame);
                } else {
                    self.noise_floor_rms =
                        (self.noise_floor_rms * 0.97 + rms * 0.03).clamp(0.002, 0.025);
                    if self.pre_roll_samples > 0 {
                        for &s in frame {
                            if self.pre_roll.len() >= self.pre_roll_samples {
                                self.pre_roll.pop_front();
                            }
                            self.pre_roll.push_back(s);
                        }
                    }
                }
            } else if rms >= stay_thresh {
                self.silence_counter = 0;
                self.speech_samples += frame.len();
                self.buffer.extend_from_slice(frame);
            } else {
                self.silence_counter += frame.len();
                self.buffer.extend_from_slice(frame);

                let soft_cut = self.buffer.len() >= self.soft_max_samples
                    && self.silence_counter >= self.soft_pause_samples;
                if soft_cut || self.silence_counter >= self.hangover_samples {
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

            if self.in_speech && self.buffer.len() >= self.hard_max_samples {
                let search_back =
                    ((self.sample_rate as usize * 1500) / 1000).min(self.buffer.len());
                let search_start = self.buffer.len().saturating_sub(search_back);
                let mut best_split = self.buffer.len();
                let mut best_rms = f32::INFINITY;
                let mut pos = search_start;
                while pos + frame_size <= self.buffer.len() {
                    let slice = &self.buffer[pos..pos + frame_size];
                    let sum_sq: f32 = slice.iter().map(|s| s * s).sum();
                    let frame_rms = (sum_sq / slice.len() as f32).sqrt();
                    if frame_rms < best_rms {
                        best_rms = frame_rms;
                        best_split = pos + frame_size / 2;
                    }
                    pos += frame_size;
                }
                if best_split < self.min_chunk_samples {
                    best_split = self.buffer.len();
                }

                let chunk_samples = self.buffer[..best_split].to_vec();
                let start_ms = ((self.chunk_start_sample * 1000) / self.sample_rate as u64) as i64;
                let end_ms = start_ms
                    + ((chunk_samples.len() as u64 * 1000) / self.sample_rate as u64) as i64;
                emitted.push(VadChunk {
                    channel: channel.to_string(),
                    start_ms,
                    end_ms,
                    samples: chunk_samples,
                });

                let retain_from = best_split.saturating_sub(self.overlap_samples);
                let remainder = self.buffer[retain_from..].to_vec();
                self.buffer = remainder;
                self.chunk_start_sample = self
                    .total_samples_seen
                    .saturating_sub(self.buffer.len() as u64);
                self.silence_counter = 0;
                self.speech_samples = self.buffer.len();
            }
        }
        emitted
    }

    pub fn flush(&mut self, channel: &str) -> Option<VadChunk> {
        self.pre_roll.clear();
        if self.in_speech && self.buffer.len() >= self.min_chunk_samples {
            let chunk = self.take_chunk(channel);
            self.in_speech = false;
            self.silence_counter = 0;
            self.speech_samples = 0;
            Some(chunk)
        } else {
            self.buffer.clear();
            self.in_speech = false;
            self.silence_counter = 0;
            self.speech_samples = 0;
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

/// Extracts non-silent speech spans `<= 28 s` from a mono 16-bit PCM track for post-meeting
/// local Whisper transcription so long silent sections don't trigger Whisper hallucinations.
/// Returns `(offset_ms, samples)`.
pub fn extract_speech_spans(samples: &[i16], sample_rate: u32) -> Vec<(i64, Vec<i16>)> {
    if samples.is_empty() || sample_rate == 0 {
        return Vec::new();
    }

    let sr = sample_rate as usize;
    let frame_size = (sr / 50).max(1); // 20 ms
    let mut frame_rms = Vec::with_capacity(samples.len().div_ceil(frame_size));
    for chunk in samples.chunks(frame_size) {
        let sum_sq: f64 = chunk
            .iter()
            .map(|&s| {
                let v = s as f64 / i16::MAX as f64;
                v * v
            })
            .sum();
        frame_rms.push(((sum_sq / chunk.len() as f64).sqrt()) as f32);
    }
    if frame_rms.is_empty() {
        return Vec::new();
    }

    let mut sorted = frame_rms.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p20 = sorted[(sorted.len() / 5).min(sorted.len() - 1)];
    let noise_floor = p20.clamp(0.002, 0.025);
    let thresh = (noise_floor * 2.5).max(0.008);

    // Build active sample spans, dropping tiny < 300ms bursts
    let min_active_frames = 15usize; // 300 ms
    let pad_samples = (sr * 300) / 1000;
    let merge_gap_samples = (sr * 1200) / 1000;
    let max_span_samples = sr * 28;
    let split_search_samples = sr * 3;

    let mut raw_spans: Vec<(usize, usize)> = Vec::new();
    let mut idx = 0usize;
    while idx < frame_rms.len() {
        if frame_rms[idx] >= thresh {
            let start_f = idx;
            while idx < frame_rms.len() && frame_rms[idx] >= thresh {
                idx += 1;
            }
            if idx - start_f >= min_active_frames {
                let s = (start_f * frame_size).saturating_sub(pad_samples);
                let e = ((idx * frame_size) + pad_samples).min(samples.len());
                raw_spans.push((s, e));
            }
        } else {
            idx += 1;
        }
    }

    if raw_spans.is_empty() {
        return Vec::new();
    }

    // Merge close spans if combined length <= 28 s
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (s, e) in raw_spans {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 + merge_gap_samples && (e - last.0) <= max_span_samples {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }

    // Ensure no merged span exceeds 28 s; split at lowest-RMS frame in the last 3 s of window
    let mut final_spans: Vec<(usize, usize)> = Vec::new();
    for (mut s, e) in merged {
        while e - s > max_span_samples {
            let window_end = s + max_span_samples;
            let search_lo = window_end
                .saturating_sub(split_search_samples)
                .max(s + frame_size);
            let mut best_cut = window_end;
            let mut best_rms = f64::INFINITY;
            let mut pos = search_lo;
            while pos + frame_size <= window_end {
                let slice = &samples[pos..pos + frame_size];
                let sum_sq: f64 = slice.iter().map(|&v| (v as f64) * (v as f64)).sum();
                let rms = (sum_sq / slice.len() as f64).sqrt();
                if rms < best_rms {
                    best_rms = rms;
                    best_cut = pos + frame_size / 2;
                }
                pos += frame_size;
            }
            final_spans.push((s, best_cut));
            s = best_cut;
        }
        if e > s {
            final_spans.push((s, e));
        }
    }

    final_spans
        .into_iter()
        .map(|(s, e)| {
            let offset_ms = ((s as u64 * 1000) / sample_rate as u64) as i64;
            (offset_ms, samples[s..e].to_vec())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI as F32_PI;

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
    fn sinc_resampler_attenuates_aliasing_and_is_stateful() {
        let n = 48_000;
        let low_tone: Vec<f32> = (0..n)
            .map(|i| (2.0 * F32_PI * 1000.0 * (i as f32) / 48_000.0).sin() * 0.5)
            .collect();
        let high_alias_tone: Vec<f32> = (0..n)
            .map(|i| (2.0 * F32_PI * 12_000.0 * (i as f32) / 48_000.0).sin() * 0.5)
            .collect();

        let low_out = resample_mono_f32(&low_tone, 48_000, 16_000);
        let high_out = resample_mono_f32(&high_alias_tone, 48_000, 16_000);
        let low_rms = rms_level(&low_out);
        let high_rms = rms_level(&high_out);
        assert!(
            low_rms > high_rms * 10.0,
            "expected >20dB aliasing attenuation: low_rms={low_rms}, high_rms={high_rms}"
        );

        let mut streaming = AudioResampler::new(48_000, 16_000);
        let mut streamed = Vec::new();
        for chunk in low_tone.chunks(960) {
            streamed.extend(streaming.process(chunk));
        }
        streamed.extend(streaming.flush());
        assert_eq!(streamed.len(), low_out.len());
        let max_diff = streamed
            .iter()
            .zip(low_out.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_diff < 1e-5, "chunked resampling diverged: {max_diff}");
    }

    #[test]
    fn vad_emits_speech_chunk_after_silence() {
        let mut vad = VadChunker::new(16000);
        // 2 seconds of tone
        let tone: Vec<f32> = (0..32000).map(|i| 0.25 * (i as f32 * 0.05).sin()).collect();
        assert!(vad.push("mic", &tone).is_empty());

        // 1 second of silence triggers hangover
        let silence = vec![0.0f32; 16000];
        let chunks = vad.push("mic", &silence);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].channel, "mic");
        assert!(chunks[0].end_ms > chunks[0].start_ms);
    }

    #[test]
    fn vad_preserves_preroll_and_splits_continuous_speech_cleanly() {
        let mut vad = VadChunker::new(16_000);
        let lead_silence = vec![0.0f32; 16_000];
        assert!(vad.push("mic", &lead_silence).is_empty());

        // 14 seconds of continuous speech should split at <= 12s
        let speech: Vec<f32> = (0..16_000 * 14)
            .map(|i| 0.2 * (2.0 * F32_PI * 300.0 * (i as f32) / 16_000.0).sin())
            .collect();
        let mut chunks = vad.push("mic", &speech);
        if let Some(tail) = vad.flush("mic") {
            chunks.push(tail);
        }
        assert!(chunks.len() >= 2);
        // First chunk should include pre-roll (~300ms before speech onset at 1000ms)
        assert!(
            chunks[0].start_ms <= 750,
            "expected pre-roll before 1000ms onset, got {}ms",
            chunks[0].start_ms
        );
        assert!(chunks[0].end_ms - chunks[0].start_ms <= 12_000);
    }

    #[test]
    fn extract_speech_spans_skips_long_silence_with_accurate_offsets() {
        let sr = 16_000u32;
        let mut samples = Vec::new();
        // 2s tone
        for i in 0..sr * 2 {
            samples.push(((2.0 * F32_PI * 440.0 * (i as f32) / sr as f32).sin() * 6000.0) as i16);
        }
        // 5s silence
        samples.extend(std::iter::repeat_n(0i16, (sr * 5) as usize));
        // 2s tone
        for i in 0..sr * 2 {
            samples.push(((2.0 * F32_PI * 440.0 * (i as f32) / sr as f32).sin() * 6000.0) as i16);
        }

        let spans = extract_speech_spans(&samples, sr);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].0, 0);
        assert!(
            spans[1].0 >= 6600 && spans[1].0 <= 7100,
            "unexpected second span offset: {}ms",
            spans[1].0
        );
    }

    #[test]
    fn vad_with_initial_samples_offsets_chunk_timestamps() {
        let mut vad = VadChunker::with_initial_samples(16_000, 16_000 * 60);
        let tone: Vec<f32> = (0..32_000)
            .map(|i| 0.25 * (i as f32 * 0.05).sin())
            .collect();
        assert!(vad.push("mic", &tone).is_empty());

        let silence = vec![0.0f32; 16_000];
        let chunks = vad.push("mic", &silence);
        assert_eq!(chunks.len(), 1);
        assert!(
            chunks[0].start_ms >= 60_000,
            "expected chunk start >= 60000ms, got {}ms",
            chunks[0].start_ms
        );
        assert!(chunks[0].end_ms > chunks[0].start_ms);
    }
}
