use super::midi::{MidiSequence, MidiSynthesizer};
use super::wav::WavDecoder;
use std::collections::VecDeque;
use std::sync::Arc;

pub const STATE_UNREALIZED: i32 = 100;
pub const STATE_REALIZED: i32 = 200;
pub const STATE_PREFETCHED: i32 = 300;
pub const STATE_STARTED: i32 = 400;
pub const STATE_CLOSED: i32 = 0;

#[derive(Debug, Clone, Copy)]
pub struct DcBlockingFilter {
    pub r: f32,
    pub prev_x: f32,
    pub prev_y: f32,
}

impl DcBlockingFilter {
    pub fn new(r: f32) -> Self {
        Self {
            r,
            prev_x: 0.0,
            prev_y: 0.0,
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        if !x.is_finite() {
            self.prev_x = 0.0;
            self.prev_y = 0.0;
            return 0.0;
        }
        let mut y = x - self.prev_x + self.r * self.prev_y;
        if !y.is_finite() || y.abs() < 1e-12 {
            y = 0.0;
        }
        self.prev_x = x;
        self.prev_y = y;
        y
    }

    pub fn reset(&mut self) {
        self.prev_x = 0.0;
        self.prev_y = 0.0;
    }
}

impl Default for DcBlockingFilter {
    fn default() -> Self {
        Self::new(0.995)
    }
}

#[derive(Debug, Clone)]
pub struct AudioRingBuffer {
    samples: VecDeque<f32>,
    pub sample_rate: u32,
    max_capacity: usize,
    pub generated_samples: u64,
    pub consumed_samples: u64,
    pub dropped_samples: u64,
    pub underrun_count: u64,
    pub overflow_count: u64,
    pub peak_level: f32,
    pub clipped_samples: u64,
    pub total_energy: f64,
    pub dc_blocker: DcBlockingFilter,
}

impl AudioRingBuffer {
    pub fn new(sample_rate: u32) -> Self {
        let sr = if sample_rate == 0 {
            44100
        } else {
            sample_rate.min(192000)
        };
        Self {
            samples: VecDeque::with_capacity((sr * 2) as usize),
            sample_rate: sr,
            max_capacity: (sr * 2) as usize,
            generated_samples: 0,
            consumed_samples: 0,
            dropped_samples: 0,
            underrun_count: 0,
            overflow_count: 0,
            peak_level: 0.0,
            clipped_samples: 0,
            total_energy: 0.0,
            dc_blocker: DcBlockingFilter::new(0.995),
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
        self.peak_level = 0.0;
        self.dc_blocker = DcBlockingFilter::new(0.995);
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sr = if sample_rate == 0 {
            44100
        } else {
            sample_rate.clamp(8000, 192000)
        };
        self.sample_rate = sr;
        self.max_capacity = (sr * 2) as usize;
        while self.samples.len() > self.max_capacity {
            self.samples.pop_front();
        }
    }

    pub fn write_sample(&mut self, raw_sample: f32) {
        self.generated_samples += 1;
        let sample = self.dc_blocker.process(raw_sample);
        self.total_energy += (sample * sample) as f64;
        let abs = sample.abs();
        if abs > self.peak_level {
            self.peak_level = abs;
        }
        if abs >= 0.99 {
            self.clipped_samples += 1;
        }
        if self.samples.len() >= self.max_capacity {
            self.samples.pop_front();
            self.dropped_samples += 1;
            self.overflow_count += 1;
        }
        self.samples.push_back(sample);
    }

    pub fn get_and_decay_peak(&mut self) -> f32 {
        let p = self.peak_level;
        self.peak_level *= 0.95;
        p
    }

    pub fn read_samples(&mut self, dest: &mut [f32]) -> usize {
        let count = dest.len().min(self.samples.len());
        if dest.len() > self.samples.len() {
            self.underrun_count += 1;
        }
        for item in dest.iter_mut().take(count) {
            *item = self.samples.pop_front().unwrap_or(0.0);
        }
        self.consumed_samples += count as u64;
        count
    }

    /// Computes (peak, RMS, DC offset) for an audio sample slice.
    pub fn compute_metrics(samples: &[f32]) -> (f32, f32, f32) {
        if samples.is_empty() {
            return (0.0, 0.0, 0.0);
        }
        let mut peak = 0.0f32;
        let mut sum_sq = 0.0f64;
        let mut sum = 0.0f64;
        for &s in samples {
            let abs = s.abs();
            if abs > peak {
                peak = abs;
            }
            sum += s as f64;
            sum_sq += (s as f64) * (s as f64);
        }
        let n = samples.len() as f64;
        let dc_offset = (sum / n) as f32;
        let rms = (sum_sq / n).sqrt() as f32;
        (peak, rms, dc_offset)
    }

    pub fn synthesize_tone(&mut self, note: i32, duration_ms: i32, volume: i32) {
        if duration_ms <= 0 || self.sample_rate == 0 {
            return;
        }
        let clamped_dur = duration_ms.min(2000);
        let freq = 440.0 * 2.0f32.powf((note as f32 - 69.0) / 12.0);
        let num_samples = ((self.sample_rate as f32 * (clamped_dur as f32 / 1000.0)) as usize)
            .min(self.max_capacity);
        let amp = (volume.clamp(0, 100) as f32 / 100.0) * 0.35;

        let attack_samples = (self.sample_rate as f32 * 0.010).min(num_samples as f32 / 4.0) as usize;
        let release_samples = (self.sample_rate as f32 * 0.015).min(num_samples as f32 / 4.0) as usize;
        let existing_len = self.samples.len();

        for i in 0..num_samples {
            let env = if attack_samples > 0 && i < attack_samples {
                i as f32 / attack_samples as f32
            } else if release_samples > 0 && i + release_samples >= num_samples {
                (num_samples - 1 - i) as f32 / release_samples as f32
            } else {
                1.0
            };
            let t = i as f32 / self.sample_rate as f32;
            let sample = (amp * env * (2.0 * std::f32::consts::PI * freq * t).sin()).tanh();
            if i < existing_len {
                if let Some(slot) = self.samples.get_mut(i) {
                    let mixed = (*slot + sample).clamp(-1.0, 1.0);
                    *slot = mixed;
                    let abs = mixed.abs();
                    if abs > self.peak_level {
                        self.peak_level = abs;
                    }
                }
            } else {
                self.write_sample(sample);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

/// Computes a deterministic 64-bit FNV-1a hash of raw media payload bytes.
pub fn compute_media_hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub struct Player {
    pub id: i32,
    pub state: i32,
    pub content_type: String,
    pub volume: i32,
    pub media_data: Arc<Vec<u8>>,
    pub media_source_jar_path: Option<String>,
    pub media_hash: u64,
    pub loop_count: i32,
    pub sample_rate: u32,
    pub wav_decoder: Option<WavDecoder>,
    pub wav_play_head: usize,
    pub midi_synth: Option<MidiSynthesizer>,
}

impl Player {
    /// Computes a deterministic 64-bit FNV-1a hash of raw media payload bytes.
    #[inline]
    pub fn compute_media_hash(bytes: &[u8]) -> u64 {
        compute_media_hash(bytes)
    }

    fn decode_media(
        content_type: &str,
        media_data: &[u8],
        sample_rate: u32,
    ) -> (Option<MidiSynthesizer>, Option<WavDecoder>) {
        let ct_lower = content_type.to_ascii_lowercase();
        let is_rmid = media_data.len() >= 12
            && &media_data[0..4] == b"RIFF"
            && &media_data[8..12] == b"RMID";
        let has_mthd = media_data
            .windows(4)
            .take(256)
            .any(|w| w == b"MThd");
        let is_smaf = ct_lower.contains("smaf")
            || ct_lower.contains("mmf")
            || (media_data.len() >= 4 && &media_data[0..4] == b"MMMD");
        let has_smaf_magic = media_data.len() >= 4 && &media_data[0..4] == b"MMMD";
        let is_midi = !has_smaf_magic && (is_rmid || ct_lower.contains("midi") || has_mthd);
        let is_tone_seq = ct_lower.contains("tone-seq") || ct_lower.contains("tone_seq");
        let is_nokia_ott = ct_lower.contains("nokia-ott")
            || ct_lower.contains("ringing-tone")
            || (media_data.len() >= 3
                && media_data[0] == 0x02
                && media_data[1] == 0x4A
                && media_data[2] == 0x3A);
        let is_au = ct_lower.contains("audio/basic")
            || ct_lower.contains("audio/au")
            || (media_data.len() >= 4 && &media_data[0..4] == b".snd");
        let is_wav = !is_rmid
            && (ct_lower.contains("wav")
                || (media_data.len() >= 4 && &media_data[0..4] == b"RIFF"));
        let is_amr = ct_lower.contains("amr")
            || (media_data.len() >= 6 && &media_data[0..6] == b"#!AMR\n");
        let is_mp3 = ct_lower.contains("mp3")
            || ct_lower.contains("mpeg")
            || (media_data.len() >= 3 && &media_data[0..3] == b"ID3")
            || (media_data.len() >= 2 && media_data[0] == 0xFF && (media_data[1] & 0xE0) == 0xE0);

        let midi_synth = if is_midi {
            match MidiSequence::parse(media_data) {
                Ok(seq) => Some(MidiSynthesizer::new(seq, sample_rate)),
                Err(_) => None,
            }
        } else {
            None
        };

        let wav_decoder = if midi_synth.is_some() {
            None
        } else if is_tone_seq {
            let signed: Vec<i8> = media_data.iter().map(|&b| b as i8).collect();
            WavDecoder::parse_tone_sequence(&signed, sample_rate).ok()
        } else if is_nokia_ott {
            WavDecoder::parse_nokia_ott(media_data, sample_rate).ok()
        } else if is_au {
            WavDecoder::parse_au(media_data, sample_rate).ok()
        } else if is_smaf {
            WavDecoder::parse_smaf(media_data, sample_rate).ok()
        } else if is_wav {
            WavDecoder::parse(media_data, sample_rate).ok()
        } else if is_amr {
            WavDecoder::parse_amr(media_data, sample_rate).ok()
        } else if is_mp3 {
            WavDecoder::parse_mp3(media_data, sample_rate).ok()
        } else if !media_data.is_empty() {
            // Best-effort probe for unlabeled audio streams
            WavDecoder::parse(media_data, sample_rate)
                .or_else(|_| WavDecoder::parse_au(media_data, sample_rate))
                .or_else(|_| WavDecoder::parse_amr(media_data, sample_rate))
                .or_else(|_| WavDecoder::parse_mp3(media_data, sample_rate))
                .or_else(|_| WavDecoder::parse_smaf(media_data, sample_rate))
                .or_else(|_| WavDecoder::parse_nokia_ott(media_data, sample_rate))
                .ok()
        } else {
            None
        };

        (midi_synth, wav_decoder)
    }

    pub fn new(
        id: i32,
        content_type: &str,
        media_data: impl Into<Arc<Vec<u8>>>,
        sample_rate: u32,
    ) -> Self {
        let media_data: Arc<Vec<u8>> = media_data.into();
        let media_hash = Self::compute_media_hash(&media_data);
        let (midi_synth, wav_decoder) = Self::decode_media(content_type, &media_data, sample_rate);

        Self {
            id,
            state: STATE_UNREALIZED,
            content_type: content_type.to_string(),
            volume: 100,
            media_data,
            media_source_jar_path: None,
            media_hash,
            loop_count: 1,
            sample_rate,
            wav_decoder,
            wav_play_head: 0,
            midi_synth,
        }
    }

    /// Updates the player's output sample rate, performing a one-shot PCM re-decode or
    /// resample when the rate changes and rescaling `wav_play_head` proportionally.
    pub fn set_sample_rate(&mut self, sr: u32) {
        let target_sr = if sr == 0 {
            44_100
        } else {
            sr.clamp(8_000, 192_000)
        };
        if target_sr == self.sample_rate {
            if let Some(ref mut synth) = self.midi_synth {
                synth.sample_rate = target_sr;
            }
            return;
        }
        let old_sr = self.sample_rate.max(1);
        self.sample_rate = target_sr;
        if let Some(ref mut synth) = self.midi_synth {
            synth.sample_rate = target_sr;
        }
        if let Some(ref mut wav) = self.wav_decoder {
            let old_head = self.wav_play_head;
            let old_len = wav.samples.len();
            let redecoded = if !self.media_data.is_empty() {
                Self::decode_media(&self.content_type, &self.media_data, target_sr).1
            } else {
                None
            };
            if let Some(dec) = redecoded {
                *wav = dec;
            } else if !wav.samples.is_empty() {
                let src_sr = if wav.sample_rate > 0 {
                    wav.sample_rate
                } else {
                    old_sr
                };
                wav.samples = WavDecoder::resample(&wav.samples, src_sr, target_sr);
                wav.sample_rate = target_sr;
            } else {
                wav.sample_rate = target_sr;
            }
            let new_len = wav.samples.len();
            if old_len > 0 && old_head >= old_len {
                self.wav_play_head = new_len;
            } else {
                let scaled = ((old_head as f64) * (target_sr as f64) / (old_sr as f64)).round();
                let scaled_idx = if scaled.is_finite() && scaled > 0.0 {
                    scaled as usize
                } else {
                    0
                };
                self.wav_play_head = scaled_idx.min(new_len);
            }
        }
    }

    /// Restores saved playback state, volume, loop count, and playhead position
    /// (e.g., on `J2SS` save-state import) without rewinding `wav_play_head` to 0.
    pub fn restore_playback(
        &mut self,
        state: i32,
        volume: i32,
        loop_count: i32,
        media_time_ms: i64,
    ) {
        self.set_volume(volume);
        self.set_loop_count(loop_count);
        self.state = match state {
            STATE_CLOSED | STATE_UNREALIZED | STATE_REALIZED | STATE_PREFETCHED | STATE_STARTED => {
                state
            }
            _ => STATE_UNREALIZED,
        };

        if self.state == STATE_CLOSED {
            if let Some(ref mut synth) = self.midi_synth {
                synth.stop();
            }
            return;
        }

        let _ = self.set_media_time(media_time_ms.max(0));

        if let Some(ref mut synth) = self.midi_synth {
            synth.loop_count = self.loop_count;
            synth.volume = self.volume;
            if self.state == STATE_STARTED {
                synth.start();
            } else {
                synth.stop();
            }
        }
    }

    pub fn realize(&mut self) {
        if self.state == STATE_UNREALIZED {
            self.state = STATE_REALIZED;
        }
    }

    pub fn prefetch(&mut self) {
        self.realize();
        if self.state == STATE_REALIZED {
            self.state = STATE_PREFETCHED;
        }
    }

    pub fn start(&mut self, _audio: &mut AudioRingBuffer) {
        if self.state == STATE_CLOSED {
            return;
        }
        self.prefetch();
        self.state = STATE_STARTED;

        if let Some(ref mut synth) = self.midi_synth {
            synth.loop_count = self.loop_count;
            synth.volume = self.volume;
            synth.reset();
            synth.start();
        }

        // WAV is rendered by `render_audio_into_buffer`; starting must only
        // rewind the play head. Writing samples here as well would emit the
        // clip twice and leave the head advanced on the next start.
        if self.wav_decoder.is_some() {
            self.wav_play_head = 0;
        }
    }

    pub fn stop(&mut self) {
        if self.state == STATE_STARTED {
            self.state = STATE_PREFETCHED;
            if let Some(ref mut synth) = self.midi_synth {
                synth.stop();
            }
        }
    }

    /// Transitions `STARTED` or `PREFETCHED` back to `REALIZED` per JSR-135 `Player.deallocate()`.
    pub fn deallocate(&mut self) {
        if self.state == STATE_STARTED {
            self.stop();
        }
        if self.state == STATE_PREFETCHED {
            self.state = STATE_REALIZED;
        }
    }

    pub fn close(&mut self) {
        self.stop();
        self.state = STATE_CLOSED;
    }

    pub fn set_loop_count(&mut self, count: i32) {
        self.loop_count = count;
        if let Some(ref mut synth) = self.midi_synth {
            synth.loop_count = count;
        }
    }

    pub fn set_volume(&mut self, level: i32) {
        self.volume = level.clamp(0, 100);
        if let Some(ref mut synth) = self.midi_synth {
            synth.volume = self.volume;
        }
    }

    /// Current playback position in microseconds (JSR-135 MMAPI time unit).
    pub fn media_time_us(&self) -> i64 {
        if let Some(ref synth) = self.midi_synth {
            return synth.media_time_us();
        }
        if let Some(ref wav) = self.wav_decoder {
            if wav.samples.is_empty() || self.sample_rate == 0 {
                return 0;
            }
            return ((self.wav_play_head as f64 / self.sample_rate as f64) * 1_000_000.0) as i64;
        }
        0
    }

    /// Seeks to `us` microseconds, clamped to the clip length, and returns the
    /// position the player actually landed on in microseconds (JSR-135 `setMediaTime`).
    pub fn set_media_time_us(&mut self, us: i64) -> i64 {
        let us = us.max(0);

        if let Some(ref mut synth) = self.midi_synth {
            return synth.seek_us(us);
        }

        if let Some(ref wav) = self.wav_decoder {
            if self.sample_rate == 0 {
                return 0;
            }
            let index = ((us as f64 / 1_000_000.0) * self.sample_rate as f64) as usize;
            self.wav_play_head = index.min(wav.samples.len());
            return self.media_time_us();
        }

        0
    }

    /// Current playback position in milliseconds.
    pub fn media_time(&self) -> i64 {
        if let Some(ref synth) = self.midi_synth {
            return synth.media_time_ms();
        }
        if let Some(ref wav) = self.wav_decoder {
            if wav.samples.is_empty() || self.sample_rate == 0 {
                return 0;
            }
            return (self.wav_play_head as f64 / self.sample_rate as f64 * 1000.0) as i64;
        }
        0
    }

    /// Seeks to `ms`, clamped to the clip length, and returns the position the
    /// player actually landed on (as `setMediaTime` is required to do).
    pub fn set_media_time(&mut self, ms: i64) -> i64 {
        let ms = ms.max(0);

        if let Some(ref mut synth) = self.midi_synth {
            synth.seek_ms(ms);
            return synth.media_time_ms();
        }

        if let Some(ref wav) = self.wav_decoder {
            if self.sample_rate == 0 {
                return 0;
            }
            let index = ((ms as f64 / 1000.0) * self.sample_rate as f64) as usize;
            self.wav_play_head = index.min(wav.samples.len());
            return self.media_time();
        }

        0
    }

    /// Advances playback timeline and loop/end-of-media state by `count` samples without
    /// synthesizing PCM samples (used when host audio output is muted).
    pub fn advance_silent(&mut self, count: usize) {
        if self.state != STATE_STARTED || count == 0 {
            return;
        }
        if let Some(ref mut synth) = self.midi_synth {
            synth.advance_silent(count);
            if !synth.is_playing {
                self.state = STATE_PREFETCHED;
            }
        } else if let Some(ref wav) = self.wav_decoder {
            let total_len = wav.samples.len();
            if total_len == 0 {
                self.state = STATE_PREFETCHED;
                return;
            }
            let mut remaining = count;
            while remaining > 0 {
                let available = total_len.saturating_sub(self.wav_play_head);
                if remaining < available {
                    self.wav_play_head += remaining;
                    break;
                }
                remaining -= available;
                if self.loop_count < 0 || self.loop_count > 1 {
                    if self.loop_count > 1 {
                        self.loop_count -= 1;
                    }
                    self.wav_play_head = 0;
                } else {
                    self.wav_play_head = total_len;
                    self.state = STATE_PREFETCHED;
                    break;
                }
            }
        }
    }

    pub fn render_audio_samples(&mut self, count: usize, dest: &mut Vec<f32>) {
        if self.state != STATE_STARTED {
            return;
        }

        if let Some(ref mut synth) = self.midi_synth {
            synth.render_samples(count, dest);
            if !synth.is_playing {
                self.state = STATE_PREFETCHED;
            }
        } else if let Some(ref wav) = self.wav_decoder {
            let total_len = wav.samples.len();
            if total_len == 0 {
                self.state = STATE_PREFETCHED;
                return;
            }
            let vol = self.volume.clamp(0, 100) as f32 / 100.0;
            let fade_len = ((self.sample_rate as f32 * 0.0025).round() as usize)
                .clamp(8, (total_len / 4).max(8));

            dest.reserve(count);
            let mut remaining = count;
            while remaining > 0 {
                let available = total_len.saturating_sub(self.wav_play_head);
                let chunk_size = remaining.min(available);

                for i in 0..chunk_size {
                    let current_idx = self.wav_play_head + i;
                    let mut s = wav.samples[current_idx];

                    // Smooth loop boundary crossfade and end-of-clip fade-out to prevent pops
                    if total_len > fade_len * 2 && current_idx + fade_len >= total_len {
                        let rem_tail = total_len - 1 - current_idx;
                        let fade = rem_tail as f32 / fade_len as f32;
                        if self.loop_count < 0 || self.loop_count > 1 {
                            let start_idx = fade_len.saturating_sub(rem_tail);
                            let start_s = wav.samples.get(start_idx).copied().unwrap_or(0.0);
                            s = s * fade + start_s * (1.0 - fade);
                        } else {
                            s *= fade;
                        }
                    }

                    dest.push(s * vol);
                }
                self.wav_play_head += chunk_size;
                remaining -= chunk_size;

                if self.wav_play_head >= total_len {
                    if self.loop_count < 0 || self.loop_count > 1 {
                        if self.loop_count > 1 {
                            self.loop_count -= 1;
                        }
                        self.wav_play_head = 0;
                    } else {
                        self.state = STATE_PREFETCHED;
                        break;
                    }
                }
            }
        }
    }

    pub fn render_audio_into_buffer(&mut self, count: usize, audio: &mut AudioRingBuffer) {
        let mut samples = Vec::with_capacity(count);
        self.render_audio_samples(count, &mut samples);
        for s in samples {
            audio.write_sample(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_bytes(rate: u32, frames: usize, amplitude: f32) -> Vec<u8> {
        let mut pcm = Vec::new();
        for i in 0..frames {
            let v = ((i as f32 * 0.05).sin() * amplitude * 32767.0) as i16;
            pcm.extend_from_slice(&v.to_le_bytes());
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(&pcm);
        out
    }

    fn midi_bytes() -> Vec<u8> {
        let track = vec![
            0x00, 0x90, 0x3C, 0x64, 0x60, 0x80, 0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
        ];
        let mut out = Vec::new();
        out.extend_from_slice(b"MThd");
        out.extend_from_slice(&6u32.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&96u16.to_be_bytes());
        out.extend_from_slice(b"MTrk");
        out.extend_from_slice(&(track.len() as u32).to_be_bytes());
        out.extend_from_slice(&track);
        out
    }

    fn wav_player() -> Player {
        Player::new(1, "audio/x-wav", wav_bytes(8000, 800, 0.5), 8000)
    }

    #[test]
    fn follows_the_documented_state_machine() {
        let mut player = wav_player();
        assert_eq!(player.state, STATE_UNREALIZED);

        player.realize();
        assert_eq!(player.state, STATE_REALIZED);

        player.prefetch();
        assert_eq!(player.state, STATE_PREFETCHED);

        let mut audio = AudioRingBuffer::new(8000);
        player.start(&mut audio);
        assert_eq!(player.state, STATE_STARTED);

        player.stop();
        assert_eq!(player.state, STATE_PREFETCHED);

        player.close();
        assert_eq!(player.state, STATE_CLOSED);
    }

    #[test]
    fn start_does_not_emit_samples_twice() {
        let mut player = wav_player();
        let mut audio = AudioRingBuffer::new(8000);

        player.start(&mut audio);
        assert_eq!(
            audio.len(),
            0,
            "start must only arm playback; rendering writes samples"
        );

        player.render_audio_into_buffer(100, &mut audio);
        assert_eq!(audio.len(), 100);
    }

    #[test]
    fn stopped_player_renders_nothing() {
        let mut player = wav_player();
        let mut audio = AudioRingBuffer::new(8000);
        player.start(&mut audio);
        player.stop();

        player.render_audio_into_buffer(50, &mut audio);
        assert_eq!(audio.len(), 0);
    }

    #[test]
    fn restarting_rewinds_the_wav_play_head() {
        let mut player = wav_player();
        let mut audio = AudioRingBuffer::new(8000);

        player.start(&mut audio);
        player.render_audio_into_buffer(100, &mut audio);
        assert_eq!(player.wav_play_head, 100);

        player.stop();
        player.start(&mut audio);
        assert_eq!(player.wav_play_head, 0, "restart must rewind to the start");
    }

    #[test]
    fn volume_scales_rendered_wav() {
        let peak_with = |volume: i32| {
            let mut player = wav_player();
            player.set_volume(volume);
            let mut audio = AudioRingBuffer::new(8000);
            player.start(&mut audio);
            player.render_audio_into_buffer(400, &mut audio);
            let mut out = vec![0.0f32; 400];
            let n = audio.read_samples(&mut out);
            out[..n].iter().fold(0.0f32, |acc, s| acc.max(s.abs()))
        };

        let full = peak_with(100);
        let half = peak_with(50);
        let muted = peak_with(0);

        assert!(full > 0.1, "expected audible output, peak {full}");
        assert!(half < full, "50% must be quieter than 100%");
        assert_eq!(muted, 0.0, "0% must be silent");
    }

    #[test]
    fn loop_count_two_restarts_the_wav_once() {
        let mut player = Player::new(1, "audio/x-wav", wav_bytes(8000, 100, 0.5), 8000);
        player.set_loop_count(2);
        let mut audio = AudioRingBuffer::new(8000);
        player.start(&mut audio);

        // Render past the end of the clip.
        player.render_audio_into_buffer(150, &mut audio);
        assert_eq!(player.loop_count, 1, "one repetition must be consumed");
        assert!(player.wav_play_head < 100, "play head must restart");
        assert_eq!(player.state, STATE_STARTED);
    }

    #[test]
    fn non_looping_wav_returns_to_prefetched_at_the_end() {
        let mut player = Player::new(1, "audio/x-wav", wav_bytes(8000, 100, 0.5), 8000);
        player.set_loop_count(1);
        let mut audio = AudioRingBuffer::new(8000);
        player.start(&mut audio);
        player.render_audio_into_buffer(150, &mut audio);

        assert_eq!(player.state, STATE_PREFETCHED);
    }

    #[test]
    fn media_time_tracks_position_and_seeks_are_clamped() {
        let mut player = wav_player();
        let mut audio = AudioRingBuffer::new(8000);
        player.start(&mut audio);

        assert_eq!(player.media_time(), 0);
        player.render_audio_into_buffer(400, &mut audio); // 400 samples @ 8000 Hz = 50 ms
        assert!((player.media_time() - 50).abs() <= 1);

        // Seek forward within the clip.
        let landed = player.set_media_time(50);
        assert!((landed - 50).abs() <= 1, "landed at {landed}");
        assert_eq!(player.wav_play_head, 400);

        // Seek past the end clamps to the clip length.
        let landed = player.set_media_time(10_000);
        assert_eq!(landed, 100, "100 ms is the clip length at 800 samples");
        assert_eq!(player.wav_play_head, 800);
    }

    #[test]
    fn midi_player_renders_and_seeks() {
        let mut player = Player::new(2, "audio/midi", midi_bytes(), 44100);
        let mut audio = AudioRingBuffer::new(44100);
        player.start(&mut audio);
        player.render_audio_into_buffer(4410, &mut audio);

        let mut out = vec![0.0f32; 4410];
        let n = audio.read_samples(&mut out);
        assert_eq!(n, 4410);
        let audible = out.iter().filter(|s| s.abs() > 0.001).count();
        assert!(audible > 0, "MIDI player must produce audible samples");

        let landed = player.set_media_time(100);
        assert!(landed > 0, "MIDI seek must advance the position");
        assert_eq!(player.media_time(), landed);
    }

    #[test]
    fn ring_buffer_drops_oldest_samples_when_full() {
        let mut audio = AudioRingBuffer::new(100);
        for i in 0..300 {
            audio.write_sample(i as f32);
        }
        assert_eq!(audio.len(), 200, "capacity is two seconds of audio");
    }

    #[test]
    fn volume_control_clamp_and_mute() {
        let mut player = wav_player();
        player.set_volume(-50); // Underflow clamp
        assert_eq!(player.volume, 0);

        player.set_volume(150); // Overflow clamp
        assert_eq!(player.volume, 100);

        player.set_volume(0); // Mute
        assert_eq!(player.volume, 0);
    }

    #[test]
    fn sample_balance_and_underrun_overflow_metrics() {
        let mut audio = AudioRingBuffer::new(100); // max_capacity = 200
        for i in 0..250 {
            audio.write_sample((i as f32) * 0.01);
        }
        assert_eq!(audio.generated_samples, 250);
        assert_eq!(audio.overflow_count, 50);
        assert_eq!(audio.dropped_samples, 50);
        assert_eq!(audio.len(), 200);

        let mut out = vec![0.0f32; 250];
        let read = audio.read_samples(&mut out);
        assert_eq!(read, 200);
        assert_eq!(audio.consumed_samples, 200);
        assert_eq!(audio.underrun_count, 1);
        assert_eq!(audio.len(), 0);

        // Verification of sample balance: generated = consumed + dropped + remaining
        assert_eq!(
            audio.generated_samples,
            audio.consumed_samples + audio.dropped_samples + audio.len() as u64
        );

        let (peak, rms, dc_offset) = AudioRingBuffer::compute_metrics(&out[..read]);
        assert!(peak > 0.0);
        assert!(rms > 0.0);
        assert!(dc_offset > 0.0);
    }

    #[test]
    fn wav_unsupported_32_bit_rejected() {
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&52u32.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // 1 channel
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&32000u32.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(&64u16.to_le_bytes()); // 64 bits per sample (unsupported)
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&[0u8; 16]);

        let err = WavDecoder::parse(&wav, 8000).expect_err("64-bit PCM must be rejected");
        assert!(err.contains("unsupported PCM bit depth"));
    }

    #[test]
    fn test_dc_blocking_filter_eliminates_dc_bias_under_10k_samples() {
        let mut audio = AudioRingBuffer::new(44100);
        // Simulate continuous playback with severe DC offset bias (+0.35 offset + audio wave)
        // 441 Hz at 44100 Hz has an integer period of 100 samples.
        for i in 0..10_000 {
            let t = i as f32 / 44100.0;
            let raw = 0.35 + 0.40 * (2.0 * std::f32::consts::PI * 441.0 * t).sin();
            audio.write_sample(raw);
        }

        // Read out the first 4,000 samples to pass through the initial transient
        let mut transient = vec![0.0f32; 4000];
        let _ = audio.read_samples(&mut transient);

        // Read remaining steady-state samples generated during the 10,000-sample playback window
        let mut steady_state = vec![0.0f32; 5000];
        let n = audio.read_samples(&mut steady_state);
        assert!(n >= 5000, "Expected at least 5000 steady-state samples");

        // Verify arithmetic mean of steady-state audio strictly tends to 0.0 (<= 0.0001)
        let (_, _, dc_bias) = AudioRingBuffer::compute_metrics(&steady_state[..n]);
        assert!(
            dc_bias.abs() <= 0.0001,
            "DC bias after continuous playback must be <= 0.0001, got: {}",
            dc_bias
        );

        // Also test constant DC bias step response after 10,000 continuous samples
        let mut audio2 = AudioRingBuffer::new(44100);
        for _ in 0..10_000 {
            audio2.write_sample(0.5);
        }
        // Drain initial buffer
        let mut drain = vec![0.0f32; 10_000];
        let _ = audio2.read_samples(&mut drain);

        // After 10,000 samples, write 2,000 additional samples with the same 0.5 DC bias
        for _ in 0..2_000 {
            audio2.write_sample(0.5);
        }
        let mut test_buf = vec![0.0f32; 2_000];
        let count = audio2.read_samples(&mut test_buf);
        let (_, _, dc_bias2) = AudioRingBuffer::compute_metrics(&test_buf[..count]);
        assert!(
            dc_bias2.abs() <= 0.0001,
            "Steady-state DC bias after 10k samples must be <= 0.0001, got: {}",
            dc_bias2
        );
    }

    #[test]
    fn midi_player_transitions_to_prefetched_when_finished() {
        let mut player = Player::new(1, "audio/midi", midi_bytes(), 8000);
        let mut audio = AudioRingBuffer::new(8000);
        player.set_loop_count(1);
        player.start(&mut audio);
        assert_eq!(player.state, STATE_STARTED);

        let mut out = Vec::new();
        player.render_audio_samples(16_000, &mut out);
        assert_eq!(
            player.state, STATE_PREFETCHED,
            "Player must transition back to STATE_PREFETCHED when MIDI finishes"
        );
    }

    #[test]
    fn smaf_mmmd_magic_overrides_mislabeled_midi_content_type() {
        // Minimal valid SMAF (MMMD) header so Player routes to parse_smaf, not MidiSequence::parse
        let smaf = b"MMMD\x00\x00\x00\x08CNTI\x00\x00\x00\x00".to_vec();
        let player = Player::new(2, "audio/midi", smaf, 8000);
        assert!(
            player.midi_synth.is_none(),
            "MMMD SMAF stream must not be misrouted to MIDI synth"
        );
    }

    #[test]
    fn advance_silent_advances_midi_and_wav_to_prefetched_without_pcm() {
        let mut audio = AudioRingBuffer::new(8000);
        let mut midi = Player::new(3, "audio/midi", midi_bytes(), 8000);
        midi.set_loop_count(1);
        midi.start(&mut audio);
        assert_eq!(midi.state, STATE_STARTED);
        midi.advance_silent(16_000);
        assert_eq!(midi.state, STATE_PREFETCHED);
        assert_eq!(audio.len(), 0);

        let mut wav = wav_player();
        wav.set_loop_count(1);
        wav.start(&mut audio);
        assert_eq!(wav.state, STATE_STARTED);
        wav.advance_silent(400);
        assert_eq!(wav.state, STATE_STARTED);
        assert_eq!(wav.wav_play_head, 400);
        wav.advance_silent(500);
        assert_eq!(wav.state, STATE_PREFETCHED);
        assert_eq!(audio.len(), 0);
    }

    #[test]
    fn closed_player_cannot_be_restarted() {
        let mut player = wav_player();
        let mut audio = AudioRingBuffer::new(8000);
        player.close();
        assert_eq!(player.state, STATE_CLOSED);
        player.start(&mut audio);
        assert_eq!(player.state, STATE_CLOSED, "start() on STATE_CLOSED must be a no-op");
    }

    #[test]
    fn short_looping_wav_fills_full_chunk_without_gap() {
        let mut player = Player::new(1, "audio/x-wav", wav_bytes(8000, 16, 0.5), 8000);
        player.set_loop_count(-1);
        let mut audio = AudioRingBuffer::new(8000);
        player.start(&mut audio);

        let mut out = Vec::new();
        player.render_audio_samples(100, &mut out);
        assert_eq!(out.len(), 100, "looping short WAV must fill full requested sample count");
        assert_eq!(player.wav_play_head, 100 % 16);
        assert_eq!(player.state, STATE_STARTED);
    }

    #[test]
    fn media_time_us_set_sample_rate_and_restore_playback() {
        let mut player = wav_player(); // 800 samples @ 8000 Hz = 100 ms = 100_000 us
        let mut audio = AudioRingBuffer::new(8000);
        assert_ne!(player.media_hash, 0);
        assert_eq!(player.media_hash, Player::compute_media_hash(&player.media_data));

        player.start(&mut audio);
        let landed_us = player.set_media_time_us(50_000);
        assert_eq!(landed_us, 50_000);
        assert_eq!(player.wav_play_head, 400);
        assert_eq!(player.media_time_us(), 50_000);

        // Resample to 16000 Hz: playhead should scale from 400 -> 800 (still 50_000 us)
        player.set_sample_rate(16_000);
        assert_eq!(player.sample_rate, 16_000);
        assert_eq!(player.wav_play_head, 800);
        assert!((player.media_time_us() - 50_000).abs() <= 100);

        // Restore playback without rewinding to 0
        let mut restored = wav_player();
        restored.restore_playback(STATE_STARTED, 60, -1, 50);
        assert_eq!(restored.state, STATE_STARTED);
        assert_eq!(restored.volume, 60);
        assert_eq!(restored.loop_count, -1);
        assert_eq!(restored.wav_play_head, 400, "restore_playback must preserve seek position");

        // Reusing an existing player during rewind to 0 ms must seek back to 0
        restored.restore_playback(STATE_STARTED, 60, -1, 0);
        assert_eq!(restored.wav_play_head, 0);
    }
}
