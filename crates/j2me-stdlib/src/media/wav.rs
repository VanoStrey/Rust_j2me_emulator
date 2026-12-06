/// RIFF / WAVE PCM Audio Decoder and Resampler
///
/// Supports 8-bit unsigned PCM and 16-bit signed PCM (mono and stereo),
/// with linear interpolation resampling to any target sample rate.

#[derive(Debug, Clone)]
pub struct WavDecoder {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub samples: Vec<f32>, // Normalized mono samples (-1.0 .. 1.0)
}

/// RIFF `fmt ` format tags supported by the pure-Rust WAV decoder.
const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_IMA_ADPCM: u16 = 0x0011;

const IMA_INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408,
    449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066,
    2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630,
    9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];

impl WavDecoder {
    pub fn parse(data: &[u8], target_sample_rate: u32) -> Result<Self, String> {
        if data.len() < 12 {
            return Err("WAV data too short for RIFF header".to_string());
        }

        if &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
            return Err("Invalid RIFF/WAVE magic bytes".to_string());
        }

        let mut offset: usize = 12;
        let mut audio_format: u16 = 1;
        let mut channels: u16 = 1;
        let mut sample_rate: u32 = 44100;
        let mut block_align: u16 = 0;
        let mut bits_per_sample: u16 = 16;
        let mut raw_data: Option<&[u8]> = None;

        while offset.checked_add(8).is_some_and(|end| end <= data.len()) {
            let chunk_id = &data[offset..offset + 4];
            let chunk_size = u32::from_le_bytes([
                data[offset + 4],
                data[offset + 5],
                data[offset + 6],
                data[offset + 7],
            ]) as usize;
            offset += 8;

            let chunk_end = match offset.checked_add(chunk_size) {
                Some(end) if end <= data.len() => end,
                _ => {
                    // If chunk size extends beyond buffer, truncate to available bytes
                    if chunk_id == b"data" {
                        raw_data = Some(&data[offset..]);
                    }
                    break;
                }
            };

            if chunk_id == b"fmt " && chunk_size >= 16 {
                audio_format = u16::from_le_bytes([data[offset], data[offset + 1]]);
                channels = u16::from_le_bytes([data[offset + 2], data[offset + 3]]);
                sample_rate = u32::from_le_bytes([
                    data[offset + 4],
                    data[offset + 5],
                    data[offset + 6],
                    data[offset + 7],
                ]);
                block_align = u16::from_le_bytes([data[offset + 12], data[offset + 13]]);
                bits_per_sample = u16::from_le_bytes([data[offset + 14], data[offset + 15]]);
            } else if chunk_id == b"data" {
                raw_data = Some(&data[offset..chunk_end]);
            }

            // Subchunks are word-aligned
            let padded_size = chunk_size.saturating_add(1) & !1;
            match offset.checked_add(padded_size) {
                Some(next) => offset = next,
                None => break,
            }
        }

        let pcm_bytes = raw_data.ok_or_else(|| "WAV missing 'data' chunk".to_string())?;

        // Decode raw bytes into source mono f32 samples
        let src_samples = Self::decode_pcm(
            pcm_bytes,
            audio_format,
            channels,
            bits_per_sample,
            block_align,
        )?;

        // Resample to target sample rate if needed
        let resampled = if sample_rate != target_sample_rate && !src_samples.is_empty() {
            Self::resample(&src_samples, sample_rate, target_sample_rate)
        } else {
            src_samples
        };

        Ok(Self {
            sample_rate: target_sample_rate,
            channels: 1,
            bits_per_sample: 16,
            samples: resampled,
        })
    }

    #[inline]
    fn ima_decode_nibble(nibble: u8, predictor: &mut i32, step_index: &mut i32) -> f32 {
        let step = IMA_STEP_TABLE[(*step_index).clamp(0, 88) as usize];
        let mut diff = step >> 3;
        if (nibble & 1) != 0 {
            diff += step >> 2;
        }
        if (nibble & 2) != 0 {
            diff += step >> 1;
        }
        if (nibble & 4) != 0 {
            diff += step;
        }
        if (nibble & 8) != 0 {
            *predictor = (*predictor - diff).clamp(-32768, 32767);
        } else {
            *predictor = (*predictor + diff).clamp(-32768, 32767);
        }
        *step_index = (*step_index + IMA_INDEX_TABLE[(nibble & 0x0F) as usize]).clamp(0, 88);
        (*predictor as f32 / 32768.0).clamp(-1.0, 1.0)
    }

    fn decode_ima_adpcm(data: &[u8], channels: usize, block_align: u16) -> Result<Vec<f32>, String> {
        let ch = channels.clamp(1, 2);
        let blk = if block_align as usize >= ch * 4 {
            block_align as usize
        } else {
            data.len()
        };
        if blk < ch * 4 || data.len() < ch * 4 {
            return Err("IMA-ADPCM block too short for predictor header".to_string());
        }

        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos + ch * 4 <= data.len() {
            let end = (pos + blk).min(data.len());
            let block = &data[pos..end];
            pos += blk;

            if ch == 1 {
                let mut predictor = i16::from_le_bytes([block[0], block[1]]) as i32;
                let mut step_index = (block[2] as i32).clamp(0, 88);
                out.push((predictor as f32 / 32768.0).clamp(-1.0, 1.0));
                for &byte in &block[4..] {
                    let lo = byte & 0x0F;
                    let hi = (byte >> 4) & 0x0F;
                    out.push(Self::ima_decode_nibble(lo, &mut predictor, &mut step_index));
                    out.push(Self::ima_decode_nibble(hi, &mut predictor, &mut step_index));
                }
            } else {
                // Stereo IMA-ADPCM: 4-byte header L, 4-byte header R, then 4 bytes L (8 nibbles) + 4 bytes R (8 nibbles)
                let mut pred_l = i16::from_le_bytes([block[0], block[1]]) as i32;
                let mut idx_l = (block[2] as i32).clamp(0, 88);
                let mut pred_r = i16::from_le_bytes([block[4], block[5]]) as i32;
                let mut idx_r = (block[6] as i32).clamp(0, 88);
                out.push((((pred_l + pred_r) as f32) / 65536.0).clamp(-1.0, 1.0));

                let mut off = 8usize;
                while off + 8 <= block.len() {
                    let mut l_s = [0.0f32; 8];
                    let mut r_s = [0.0f32; 8];
                    for i in 0..4 {
                        let bl = block[off + i];
                        l_s[i * 2] = Self::ima_decode_nibble(bl & 0x0F, &mut pred_l, &mut idx_l);
                        l_s[i * 2 + 1] =
                            Self::ima_decode_nibble((bl >> 4) & 0x0F, &mut pred_l, &mut idx_l);
                    }
                    for i in 0..4 {
                        let br = block[off + 4 + i];
                        r_s[i * 2] = Self::ima_decode_nibble(br & 0x0F, &mut pred_r, &mut idx_r);
                        r_s[i * 2 + 1] =
                            Self::ima_decode_nibble((br >> 4) & 0x0F, &mut pred_r, &mut idx_r);
                    }
                    for i in 0..8 {
                        out.push(((l_s[i] + r_s[i]) * 0.5).clamp(-1.0, 1.0));
                    }
                    off += 8;
                }
            }
        }
        Ok(out)
    }

    fn decode_pcm(
        data: &[u8],
        format: u16,
        channels: u16,
        bits: u16,
        block_align: u16,
    ) -> Result<Vec<f32>, String> {
        let ch = channels.max(1) as usize;
        if format == WAVE_FORMAT_IMA_ADPCM {
            return Self::decode_ima_adpcm(data, ch, block_align);
        }
        if format == WAVE_FORMAT_IEEE_FLOAT {
            if bits != 32 {
                return Err(format!(
                    "unsupported IEEE float bit depth {}: only 32-bit float is decoded",
                    bits
                ));
            }
            let frame_size = ch * 4;
            let num_frames = data.len() / frame_size;
            let mut mono_samples = Vec::with_capacity(num_frames);
            for frame in 0..num_frames {
                let mut sum = 0.0f32;
                for c in 0..ch {
                    let base = frame * frame_size + c * 4;
                    let s = f32::from_le_bytes([
                        data[base],
                        data[base + 1],
                        data[base + 2],
                        data[base + 3],
                    ]);
                    let clean = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
                    sum += clean;
                }
                mono_samples.push((sum / ch as f32).clamp(-1.0, 1.0));
            }
            return Ok(mono_samples);
        }
        if format != WAVE_FORMAT_PCM {
            return Err(format!(
                "unsupported WAV encoding (format tag {}), only PCM, IEEE Float, and IMA-ADPCM are decoded",
                format
            ));
        }
        let mut mono_samples = Vec::new();

        match bits {
            8 => {
                let num_frames = data.len() / ch;
                mono_samples.reserve(num_frames);
                for frame in 0..num_frames {
                    let mut sum = 0.0f32;
                    for c in 0..ch {
                        let b = data[frame * ch + c];
                        // 8-bit unsigned: 128 is 0.0
                        let s = (b as f32 - 128.0) / 128.0;
                        sum += s;
                    }
                    mono_samples.push(sum / ch as f32);
                }
            }
            16 => {
                let frame_size = ch * 2;
                let num_frames = data.len() / frame_size;
                mono_samples.reserve(num_frames);
                for frame in 0..num_frames {
                    let mut sum = 0.0f32;
                    for c in 0..ch {
                        let base = frame * frame_size + c * 2;
                        let s = i16::from_le_bytes([data[base], data[base + 1]]);
                        sum += s as f32 / 32768.0;
                    }
                    mono_samples.push(sum / ch as f32);
                }
            }
            other => {
                return Err(format!(
                    "unsupported PCM bit depth {}: only 8 and 16 bit are decoded",
                    other
                ));
            }
        }

        Ok(mono_samples)
    }

    fn resample(src: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
        if src.is_empty() || src_rate == 0 || dst_rate == 0 {
            return Vec::new();
        }

        let ratio = src_rate as f64 / dst_rate as f64;
        let dst_len = ((src.len() as f64) / ratio).ceil() as usize;
        let mut out = Vec::with_capacity(dst_len);

        for i in 0..dst_len {
            let src_idx_f = i as f64 * ratio;
            let idx0 = src_idx_f.floor() as usize;
            let frac = (src_idx_f - idx0 as f64) as f32;

            if idx0 >= src.len() {
                break;
            }

            let s0 = src[idx0];
            let s1 = if idx0 + 1 < src.len() {
                src[idx0 + 1]
            } else {
                s0
            };
            out.push(s0 * (1.0 - frac) + s1 * frac);
        }

        out
    }

    /// Decode an MP3 stream (MPEG-1/2/2.5 Layer 1/2/3) into mono `f32` PCM resampled to `target_sample_rate`.
    pub fn parse_mp3(data: &[u8], target_sample_rate: u32) -> Result<Self, String> {
        let decoded = nanomp3::decode_all::<f32>(data);
        if decoded.samples.is_empty() || decoded.sample_rate == 0 {
            return Err("Invalid or empty MP3 stream".to_string());
        }
        let mono = match decoded.channels {
            Some(nanomp3::Channels::Stereo) => decoded
                .samples
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| (c[0] + c[1]) * 0.5)
                .collect::<Vec<f32>>(),
            _ => decoded.samples,
        };
        let resampled = if decoded.sample_rate != target_sample_rate && !mono.is_empty() {
            Self::resample(&mono, decoded.sample_rate, target_sample_rate)
        } else {
            mono
        };
        Ok(Self {
            sample_rate: target_sample_rate,
            channels: 1,
            bits_per_sample: 16,
            samples: resampled,
        })
    }

    /// Decode a 3GPP AMR-NB (`.amr`, `#!AMR\n`) file into mono `f32` PCM resampled to `target_sample_rate`.
    pub fn parse_amr(data: &[u8], target_sample_rate: u32) -> Result<Self, String> {
        let frames = amr_nb::rfc4867::read_storage(data).map_err(|e| e.to_string())?;
        let mut dec = amr_nb::Decoder::new();
        let mut pcm = [0i16; 160];
        let mut mono = Vec::new();
        for frame in frames {
            match frame {
                Ok(f) => {
                    dec.decode(f.frame_type, f.mode, &f.bits, &mut pcm);
                    mono.extend(pcm.iter().map(|&s| (s as f32) / 32768.0));
                }
                Err(amr_nb::rfc4867::Error::UnsupportedFrameType(_)) => {
                    dec.decode(
                        amr_nb::RxFrameType::NoData,
                        amr_nb::Mode::MR475,
                        &[0; amr_nb::MAX_SERIAL_SIZE],
                        &mut pcm,
                    );
                    mono.extend(pcm.iter().map(|&s| (s as f32) / 32768.0));
                }
                Err(_) => break,
            }
        }
        if mono.is_empty() {
            return Err("AMR stream contained no decodable frames".to_string());
        }
        let resampled = if target_sample_rate != 8000 {
            Self::resample(&mono, 8000, target_sample_rate)
        } else {
            mono
        };
        Ok(Self {
            sample_rate: target_sample_rate,
            channels: 1,
            bits_per_sample: 16,
            samples: resampled,
        })
    }

    /// Synthesize a JSR-135 `ToneControl` sequence (`audio/x-tone-seq`) into mono `f32` PCM.
    pub fn parse_tone_sequence(seq: &[i8], target_sample_rate: u32) -> Result<Self, String> {
        let sr = target_sample_rate.max(8000) as f32;
        let mut tempo: f32 = 30.0; // default 30 -> 120 BPM
        let mut resolution: f32 = 64.0;
        let mut volume: f32 = 100.0;
        let mut samples = Vec::new();
        let mut i = 0;

        while i + 1 < seq.len() {
            let cmd = seq[i];
            let arg = seq[i + 1];
            i += 2;
            match cmd {
                -2 => {} // VERSION
                -3 if arg > 0 => {
                    tempo = arg as f32;
                }
                -4 if arg > 0 => {
                    resolution = arg as f32;
                }
                -7..=-5 => {} // BLOCK_START / BLOCK_END / PLAY_BLOCK
                -8 => {
                    volume = (arg as i32).clamp(0, 100) as f32;
                }
                -9 if i + 1 < seq.len() => {
                    // REPEAT: arg = count, followed by note, duration
                    let count = (arg as i32).clamp(1, 32);
                    let note = seq[i];
                    let dur = seq[i + 1];
                    i += 2;
                    let dur_sec =
                        (dur.max(1) as f32 * 240.0) / (resolution * tempo.max(1.0) * 4.0);
                    let n_samp = ((sr * dur_sec) as usize).min(sr as usize * 4);
                    for _ in 0..count {
                        Self::append_tone_note(&mut samples, note, n_samp, volume, sr);
                    }
                }
                -1 => {
                    // SILENCE
                    let dur_sec = (arg.max(1) as f32 * 240.0) / (resolution * tempo.max(1.0) * 4.0);
                    let n_samp = ((sr * dur_sec) as usize).min(sr as usize * 4);
                    samples.resize(samples.len() + n_samp, 0.0);
                }
                note if note >= 0 => {
                    let dur_sec = (arg.max(1) as f32 * 240.0) / (resolution * tempo.max(1.0) * 4.0);
                    let n_samp = ((sr * dur_sec) as usize).min(sr as usize * 4);
                    Self::append_tone_note(&mut samples, note, n_samp, volume, sr);
                }
                _ => {}
            }
        }
        if samples.is_empty() {
            return Err("Empty tone sequence".to_string());
        }
        Ok(Self {
            sample_rate: target_sample_rate,
            channels: 1,
            bits_per_sample: 16,
            samples,
        })
    }

    fn append_tone_note(samples: &mut Vec<f32>, note: i8, n_samp: usize, volume: f32, sr: f32) {
        if note < 0 || n_samp == 0 {
            samples.resize(samples.len() + n_samp, 0.0);
            return;
        }
        let freq = 440.0 * 2.0f32.powf((note as f32 - 69.0) / 12.0);
        let amp = (volume / 100.0) * 0.30;
        let attack = (sr * 0.005).min(n_samp as f32 * 0.25) as usize;
        let release = (sr * 0.010).min(n_samp as f32 * 0.25) as usize;
        for s in 0..n_samp {
            let env = if attack > 0 && s < attack {
                s as f32 / attack as f32
            } else if release > 0 && s + release >= n_samp {
                (n_samp - 1 - s) as f32 / release as f32
            } else {
                1.0
            };
            let t = s as f32 / sr;
            samples.push((amp * env * (2.0 * std::f32::consts::PI * freq * t).sin()).tanh());
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a minimal RIFF/WAVE file around the given PCM payload.
    fn wav_file(
        format_tag: u16,
        channels: u16,
        sample_rate: u32,
        bits: u16,
        pcm: &[u8],
    ) -> Vec<u8> {
        let block_align = channels * (bits / 8);
        let byte_rate = sample_rate * block_align as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        let riff_size = 36 + pcm.len() as u32;
        out.extend_from_slice(&riff_size.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&format_tag.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(pcm);
        out
    }

    #[test]
    fn decodes_mono_16_bit_pcm() {
        let pcm = [0i16, i16::MAX, i16::MIN, 16384]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect::<Vec<u8>>();
        let wav = wav_file(1, 1, 22050, 16, &pcm);
        let decoder = WavDecoder::parse(&wav, 22050).expect("valid 16-bit mono wav");

        assert_eq!(decoder.samples.len(), 4);
        assert_eq!(decoder.samples[0], 0.0);
        assert!((decoder.samples[1] - 1.0).abs() < 0.001);
        assert!((decoder.samples[2] + 1.0).abs() < 0.001);
        assert!((decoder.samples[3] - 0.5).abs() < 0.001);
    }

    #[test]
    fn stereo_is_downmixed_to_mono_average() {
        // Frame 1: L = +1.0, R = -1.0 -> 0.0
        // Frame 2: L = 0.5, R = 0.5  -> 0.5
        let pcm = [i16::MAX, i16::MIN, 16384, 16384]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect::<Vec<u8>>();
        let wav = wav_file(1, 2, 44100, 16, &pcm);
        let decoder = WavDecoder::parse(&wav, 44100).expect("valid stereo wav");

        assert_eq!(decoder.samples.len(), 2);
        assert!(decoder.samples[0].abs() < 0.001);
        assert!((decoder.samples[1] - 0.5).abs() < 0.001);
    }

    #[test]
    fn decodes_8_bit_unsigned_pcm() {
        // 128 is silence, 255 is near +1.0, 0 is -1.0
        let pcm = [128u8, 255, 0];
        let wav = wav_file(1, 1, 8000, 8, &pcm);
        let decoder = WavDecoder::parse(&wav, 8000).expect("valid 8-bit wav");

        assert_eq!(decoder.samples.len(), 3);
        assert!(decoder.samples[0].abs() < 0.001);
        assert!((decoder.samples[1] - 0.9921875).abs() < 0.001);
        assert!((decoder.samples[2] + 1.0).abs() < 0.001);
    }

    #[test]
    fn rejects_non_pcm_encoding_instead_of_emitting_noise() {
        // ADPCM (format tag 2) must fail loudly, not decode as 8-bit garbage.
        let wav = wav_file(2, 1, 8000, 4, &[0u8; 16]);
        let err = WavDecoder::parse(&wav, 8000).expect_err("ADPCM must be rejected");
        assert!(
            err.contains("unsupported WAV encoding"),
            "unexpected: {err}"
        );
    }

    #[test]
    fn rejects_unsupported_bit_depth() {
        let wav = wav_file(1, 1, 8000, 24, &[0u8; 12]);
        let err = WavDecoder::parse(&wav, 8000).expect_err("24-bit must be rejected");
        assert!(
            err.contains("unsupported PCM bit depth"),
            "unexpected: {err}"
        );
    }

    #[test]
    fn rejects_bad_magic_and_missing_data_chunk() {
        assert!(WavDecoder::parse(b"NOTRIFF....WAVE", 8000).is_err());

        let mut wav = wav_file(1, 1, 8000, 16, &[0u8; 4]);
        // Rename the data chunk so no payload can be found.
        let pos = wav.windows(4).position(|w| w == b"data").unwrap();
        wav[pos..pos + 4].copy_from_slice(b"junk");
        assert!(WavDecoder::parse(&wav, 8000).is_err());
    }

    #[test]
    fn resamples_when_target_rate_differs() {
        let pcm = vec![0u8; 2 * 100]; // 100 silent 16-bit frames at 8000 Hz
        let wav = wav_file(1, 1, 8000, 16, &pcm);

        let same = WavDecoder::parse(&wav, 8000).unwrap();
        assert_eq!(same.samples.len(), 100);

        // Doubling the rate must roughly double the sample count, and the
        // decoder reports the requested rate, not the file's.
        let upsampled = WavDecoder::parse(&wav, 16000).unwrap();
        assert_eq!(upsampled.sample_rate, 16000);
        assert!(
            (upsampled.samples.len() as i64 - 200).abs() <= 2,
            "expected ~200 samples, got {}",
            upsampled.samples.len()
        );
        assert!(upsampled.samples.iter().all(|s| s.abs() < 0.001));
    }
}
