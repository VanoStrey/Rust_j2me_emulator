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
const WAVE_FORMAT_ALAW: u16 = 6;
const WAVE_FORMAT_MULAW: u16 = 7;
const WAVE_FORMAT_IMA_ADPCM: u16 = 0x0011;

/// Standard G.711 µ-law (8-bit) to linear normalized f32 sample.
#[inline]
fn decode_mulaw_byte(u_val: u8) -> f32 {
    let u = !u_val;
    let sign = (u & 0x80) != 0;
    let exponent = ((u >> 4) & 0x07) as i32;
    let mantissa = (u & 0x0F) as i32;
    let mut t = ((mantissa << 3) + 0x84) << exponent;
    t -= 0x84;
    let s = if sign { -t } else { t };
    (s as f32 / 32768.0).clamp(-1.0, 1.0)
}

/// Standard G.711 A-law (8-bit) to linear normalized f32 sample.
#[inline]
fn decode_alaw_byte(a_val: u8) -> f32 {
    let a = a_val ^ 0x55;
    let sign = (a & 0x80) != 0;
    let exponent = ((a >> 4) & 0x07) as i32;
    let mantissa = (a & 0x0F) as i32;
    let t = if exponent == 0 {
        (mantissa << 4) + 8
    } else {
        ((mantissa << 4) + 0x108) << (exponent - 1)
    };
    let s = if sign { t } else { -t };
    (s as f32 / 32768.0).clamp(-1.0, 1.0)
}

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
        let sample_rate = sample_rate.clamp(4_000, 192_000);
        let target_rate = if target_sample_rate == 0 {
            44_100
        } else {
            target_sample_rate.clamp(4_000, 192_000)
        };

        // Decode raw bytes into source mono f32 samples
        let src_samples = Self::decode_pcm(
            pcm_bytes,
            audio_format,
            channels,
            bits_per_sample,
            block_align,
        )?;

        // Resample to target sample rate if needed
        let resampled = if sample_rate != target_rate && !src_samples.is_empty() {
            Self::resample(&src_samples, sample_rate, target_rate)
        } else {
            let max_samples = (target_rate as usize).saturating_mul(60);
            if src_samples.len() > max_samples {
                src_samples[..max_samples].to_vec()
            } else {
                src_samples
            }
        };

        Ok(Self {
            sample_rate: target_rate,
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
        while pos.checked_add(ch * 4).is_some_and(|hdr_end| hdr_end <= data.len()) {
            let end = pos.saturating_add(blk).min(data.len());
            let block = &data[pos..end];
            pos = pos.saturating_add(blk);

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
        if format == WAVE_FORMAT_MULAW || format == WAVE_FORMAT_ALAW {
            let num_frames = data.len() / ch;
            let mut mono_samples = Vec::with_capacity(num_frames);
            for frame in 0..num_frames {
                let mut sum = 0.0f32;
                for c in 0..ch {
                    let b = data[frame * ch + c];
                    sum += if format == WAVE_FORMAT_MULAW {
                        decode_mulaw_byte(b)
                    } else {
                        decode_alaw_byte(b)
                    };
                }
                mono_samples.push((sum / ch as f32).clamp(-1.0, 1.0));
            }
            return Ok(mono_samples);
        }
        if format != WAVE_FORMAT_PCM {
            return Err(format!(
                "unsupported WAV encoding (format tag {}), only PCM, IEEE Float, IMA-ADPCM, A-law, and u-law are decoded",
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
            24 => {
                let frame_size = ch * 3;
                let num_frames = data.len() / frame_size;
                mono_samples.reserve(num_frames);
                for frame in 0..num_frames {
                    let mut sum = 0.0f32;
                    for c in 0..ch {
                        let base = frame * frame_size + c * 3;
                        let raw = ((data[base] as i32) << 8)
                            | ((data[base + 1] as i32) << 16)
                            | ((data[base + 2] as i32) << 24);
                        sum += ((raw >> 8) as f32 / 8_388_608.0).clamp(-1.0, 1.0);
                    }
                    mono_samples.push((sum / ch as f32).clamp(-1.0, 1.0));
                }
            }
            32 => {
                let frame_size = ch * 4;
                let num_frames = data.len() / frame_size;
                mono_samples.reserve(num_frames);
                for frame in 0..num_frames {
                    let mut sum = 0.0f32;
                    for c in 0..ch {
                        let base = frame * frame_size + c * 4;
                        let s = i32::from_le_bytes([
                            data[base],
                            data[base + 1],
                            data[base + 2],
                            data[base + 3],
                        ]);
                        sum += (s as f32 / 2_147_483_648.0).clamp(-1.0, 1.0);
                    }
                    mono_samples.push((sum / ch as f32).clamp(-1.0, 1.0));
                }
            }
            other => {
                return Err(format!(
                    "unsupported PCM bit depth {}: only 8, 16, 24, and 32 bit are decoded",
                    other
                ));
            }
        }

        Ok(mono_samples)
    }

    /// Decodes Sun/NeXT AU (`audio/basic`, magic `.snd`) files: µ-law (1), 8-bit linear (2),
    /// 16-bit big-endian linear (3), 32-bit IEEE float (6), and A-law (27).
    pub fn parse_au(data: &[u8], target_sample_rate: u32) -> Result<Self, String> {
        if data.len() < 24 || &data[0..4] != b".snd" {
            return Err("Invalid Sun AU (.snd) header".to_string());
        }
        let data_offset = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
        let data_size = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
        let encoding = u32::from_be_bytes([data[12], data[13], data[14], data[15]]);
        let sample_rate = u32::from_be_bytes([data[16], data[17], data[18], data[19]]).clamp(4_000, 192_000);
        let channels = u32::from_be_bytes([data[20], data[21], data[22], data[23]]).clamp(1, 2) as usize;

        if data_offset >= data.len() {
            return Err("Sun AU data offset out of range".to_string());
        }
        let end = if data_size == 0xFFFF_FFFF || data_size == 0 {
            data.len()
        } else {
            data_offset.saturating_add(data_size).min(data.len())
        };
        let payload = &data[data_offset..end];

        let mut src = Vec::new();
        match encoding {
            1 => {
                // 8-bit G.711 µ-law
                let frames = payload.len() / channels;
                src.reserve(frames);
                for f in 0..frames {
                    let mut s = 0.0f32;
                    for c in 0..channels {
                        s += decode_mulaw_byte(payload[f * channels + c]);
                    }
                    src.push((s / channels as f32).clamp(-1.0, 1.0));
                }
            }
            2 => {
                // 8-bit signed linear PCM
                let frames = payload.len() / channels;
                src.reserve(frames);
                for f in 0..frames {
                    let mut s = 0.0f32;
                    for c in 0..channels {
                        s += (payload[f * channels + c] as i8) as f32 / 128.0;
                    }
                    src.push((s / channels as f32).clamp(-1.0, 1.0));
                }
            }
            3 => {
                // 16-bit big-endian signed linear PCM
                let fsz = channels * 2;
                let frames = payload.len() / fsz;
                src.reserve(frames);
                for f in 0..frames {
                    let mut s = 0.0f32;
                    for c in 0..channels {
                        let base = f * fsz + c * 2;
                        let v = i16::from_be_bytes([payload[base], payload[base + 1]]);
                        s += v as f32 / 32768.0;
                    }
                    src.push((s / channels as f32).clamp(-1.0, 1.0));
                }
            }
            6 => {
                // 32-bit big-endian IEEE float
                let fsz = channels * 4;
                let frames = payload.len() / fsz;
                src.reserve(frames);
                for f in 0..frames {
                    let mut s = 0.0f32;
                    for c in 0..channels {
                        let base = f * fsz + c * 4;
                        let v = f32::from_be_bytes([
                            payload[base],
                            payload[base + 1],
                            payload[base + 2],
                            payload[base + 3],
                        ]);
                        s += if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
                    }
                    src.push((s / channels as f32).clamp(-1.0, 1.0));
                }
            }
            27 => {
                // 8-bit G.711 A-law
                let frames = payload.len() / channels;
                src.reserve(frames);
                for f in 0..frames {
                    let mut s = 0.0f32;
                    for c in 0..channels {
                        s += decode_alaw_byte(payload[f * channels + c]);
                    }
                    src.push((s / channels as f32).clamp(-1.0, 1.0));
                }
            }
            other => return Err(format!("Unsupported Sun AU encoding {other}")),
        }

        let resampled = if sample_rate != target_sample_rate && !src.is_empty() {
            Self::resample(&src, sample_rate, target_sample_rate)
        } else {
            src
        };

        Ok(Self {
            sample_rate: target_sample_rate,
            channels: 1,
            bits_per_sample: 16,
            samples: resampled,
        })
    }

    /// Decodes Nokia Smart Messaging OTT binary ringtones (`Sound.FORMAT_TONE`, magic `0x02 0x4A 0x3A`).
    pub fn parse_nokia_ott(data: &[u8], target_sample_rate: u32) -> Result<Self, String> {
        if data.len() < 8 {
            return Err("Nokia OTT ringtone too short".to_string());
        }
        struct BitReader<'a> {
            buf: &'a [u8],
            bit_pos: usize,
        }
        impl<'a> BitReader<'a> {
            fn read_bits(&mut self, n: usize) -> Option<u32> {
                if n == 0 || n > 32 || self.bit_pos + n > self.buf.len() * 8 {
                    return None;
                }
                let mut val = 0u32;
                for _ in 0..n {
                    let byte = self.buf[self.bit_pos >> 3];
                    let shift = 7 - (self.bit_pos & 7);
                    val = (val << 1) | (((byte >> shift) & 1) as u32);
                    self.bit_pos += 1;
                }
                Some(val)
            }
        }

        const BPM_TABLE: [f32; 32] = [
            25.0, 28.0, 31.0, 35.0, 40.0, 45.0, 50.0, 56.0, 63.0, 70.0, 80.0, 90.0, 100.0, 112.0,
            125.0, 140.0, 160.0, 180.0, 200.0, 225.0, 250.0, 285.0, 320.0, 355.0, 400.0, 450.0,
            500.0, 565.0, 635.0, 715.0, 800.0, 900.0,
        ];

        let mut br = BitReader {
            buf: data,
            bit_pos: 0,
        };
        let cmd_len = br.read_bits(8).ok_or_else(|| "OTT EOF".to_string())?;
        if cmd_len == 0 || cmd_len > 8 {
            return Err("Invalid OTT command length".to_string());
        }
        // Skip command header bytes (e.g., 0x4A 0x3A)
        for _ in 0..cmd_len {
            let _ = br.read_bits(8);
        }
        // Song type (3 bits) + title length (4 bits) + title ASCII bytes
        let _song_type = br.read_bits(3).unwrap_or(1);
        let title_len = br.read_bits(4).unwrap_or(0) as usize;
        for _ in 0..title_len.min(32) {
            let _ = br.read_bits(8);
        }
        let num_patterns = br.read_bits(8).unwrap_or(1).clamp(1, 32);

        let sr = target_sample_rate.max(8000);
        let mut samples = Vec::new();
        let mut bpm = 125.0f32;
        let mut scale = 2i32; // Default octave (scale 2 = C5..B5)
        let mut volume = 0.45f32;

        for _ in 0..num_patterns {
            let Some(header_id) = br.read_bits(3) else {
                break;
            };
            if header_id != 0 {
                // Pattern header id is 0b000; if misaligned, bail gracefully
                break;
            }
            let _pat_id = br.read_bits(2).unwrap_or(0);
            let loop_val = br.read_bits(4).unwrap_or(0);
            let repeats = if loop_val == 0x0F { 1 } else { (loop_val + 1).min(4) };
            let instr_count = br.read_bits(8).unwrap_or(0).min(255);

            let mut pat_notes: Vec<(Option<i32>, f32, f32)> = Vec::new();
            for _ in 0..instr_count {
                let Some(inst_id) = br.read_bits(3) else {
                    break;
                };
                match inst_id {
                    0b001 => {
                        // Note instruction: 4-bit value (0=pause, 1..12=C..B), 3-bit duration, 2-bit specifier
                        let Some(note_val) = br.read_bits(4) else { break };
                        let Some(dur_code) = br.read_bits(3) else { break };
                        let Some(spec) = br.read_bits(2) else { break };
                        let whole_sec = 240.0 / bpm;
                        let mut dur_sec = whole_sec / (1u32 << dur_code.min(5)) as f32;
                        if spec == 1 {
                            dur_sec *= 1.5;
                        } else if spec == 2 {
                            dur_sec *= 1.75;
                        } else if spec == 3 {
                            dur_sec *= 2.0 / 3.0;
                        }
                        let midi_note = if note_val == 0 || note_val > 12 {
                            None
                        } else {
                            Some(((scale + 3) * 12 + (note_val as i32 - 1)).clamp(24, 108))
                        };
                        pat_notes.push((midi_note, dur_sec.clamp(0.02, 2.5), volume));
                    }
                    0b010 => {
                        // Scale instruction (2 bits)
                        if let Some(s) = br.read_bits(2) {
                            scale = s as i32;
                        }
                    }
                    0b011 => {
                        // Style instruction (2 bits)
                        let _ = br.read_bits(2);
                    }
                    0b100 => {
                        // Tempo instruction (5 bits)
                        if let Some(t) = br.read_bits(5) {
                            bpm = BPM_TABLE[(t as usize).min(31)];
                        }
                    }
                    0b101 => {
                        // Volume instruction (4 bits)
                        if let Some(v) = br.read_bits(4) {
                            volume = ((v as f32) / 15.0) * 0.55;
                        }
                    }
                    _ => break,
                }
            }

            for _ in 0..repeats {
                for &(midi_note, dur_sec, amp) in &pat_notes {
                    let n_samples = ((sr as f32 * dur_sec) as usize).min(sr as usize * 3);
                    let freq = midi_note
                        .map(|n| 440.0 * 2.0f32.powf((n as f32 - 69.0) / 12.0))
                        .unwrap_or(0.0);
                    let fade = (sr as usize / 100).min(n_samples / 4).max(1);
                    for i in 0..n_samples {
                        if freq <= 0.0 {
                            samples.push(0.0);
                        } else {
                            let env = if i < fade {
                                i as f32 / fade as f32
                            } else if i + fade >= n_samples {
                                (n_samples - 1 - i) as f32 / fade as f32
                            } else {
                                1.0
                            };
                            let phase = (i as f32 * freq / sr as f32).fract();
                            // Authentic Nokia piezo square-sine blend
                            let sq = if phase < 0.5 { 0.6 } else { -0.6 };
                            let sine = (std::f32::consts::TAU * phase).sin() * 0.4;
                            samples.push(((sq + sine) * amp * env).clamp(-1.0, 1.0));
                        }
                    }
                    if samples.len() >= (sr as usize) * 30 {
                        break;
                    }
                }
            }
        }

        if samples.is_empty() {
            // Fallback: synthesize short clean notification chirp for non-standard OTT payloads
            let n = (sr as usize / 5).max(512);
            for i in 0..n {
                let t = i as f32 / sr as f32;
                let env = 1.0 - (i as f32 / n as f32);
                samples.push((std::f32::consts::TAU * 880.0 * t).sin() * 0.3 * env);
            }
        }

        Ok(Self {
            sample_rate: sr,
            channels: 1,
            bits_per_sample: 16,
            samples,
        })
    }

    /// Decodes Yamaha SMAF / MMF (`MMMD`, `audio/x-smaf`) containers:
    /// 1. Extracts embedded `Mwa`/`Awa` PCM/ADPCM wave chunks when present.
    /// 2. Falls back to parsing and synthesizing Yamaha `MTR` + `Mtsq` note sequences
    ///    (MA-2/MA-3/MA-5 Mobile Standard used by virtually all Samsung J2ME games).
    pub fn parse_smaf(data: &[u8], target_sample_rate: u32) -> Result<Self, String> {
        if data.len() < 16 || &data[0..4] != b"MMMD" {
            return Err("Invalid SMAF/MMF (MMMD) header".to_string());
        }
        let sr = target_sample_rate.max(8000);
        // 1. Scan for embedded wave chunk (`Mwa\x00`..`Mwa\x0f` or `Awa\x00`) inside MMMD
        let mut pos = 8usize;
        while pos + 8 <= data.len() {
            if &data[pos..pos + 3] == b"Mwa" || &data[pos..pos + 3] == b"Awa" {
                let sz = u32::from_be_bytes([
                    data[pos + 4],
                    data[pos + 5],
                    data[pos + 6],
                    data[pos + 7],
                ]) as usize;
                let start = pos + 8;
                let end = start.saturating_add(sz).min(data.len());
                if end > start {
                    let raw = &data[start..end];
                    let mut src = Vec::with_capacity(raw.len());
                    for &b in raw {
                        src.push(((b as i8) as f32 / 128.0).clamp(-1.0, 1.0));
                    }
                    let resampled = Self::resample(&src, 8000, sr);
                    if !resampled.is_empty() {
                        return Ok(Self {
                            sample_rate: sr,
                            channels: 1,
                            bits_per_sample: 16,
                            samples: resampled,
                        });
                    }
                }
            }
            pos += 1;
        }

        // 2. Parse Yamaha SMAF `MTR` + `Mtsq` note sequence tracks
        let read_vlq = |buf: &[u8], p: &mut usize| -> u64 {
            let mut val = 0u64;
            for _ in 0..4 {
                if *p >= buf.len() {
                    break;
                }
                let b = buf[*p];
                *p += 1;
                val = (val << 7) | (b & 0x7F) as u64;
                if (b & 0x80) == 0 {
                    break;
                }
            }
            val
        };
        let timebase_ms = |code: u8| -> f64 {
            match code {
                0x00 => 1.0,
                0x01 => 2.0,
                0x02 => 4.0,
                0x03 => 5.0,
                0x10 => 10.0,
                0x11 => 20.0,
                0x12 => 40.0,
                0x13 => 50.0,
                _ => 4.0,
            }
        };

        let mut notes: Vec<(f64, u8, f64, u8)> = Vec::new(); // (start_ms, midi_note, gate_ms, velocity)
        let mut cur_tb_d = 4.0f64;
        let mut cur_tb_g = 4.0f64;
        let mut max_end_ms = 0.0f64;
        let mut scan = 8usize;

        while scan + 8 <= data.len() {
            if &data[scan..scan + 3] == b"MTR" {
                let sz = u32::from_be_bytes([
                    data[scan + 4],
                    data[scan + 5],
                    data[scan + 6],
                    data[scan + 7],
                ]) as usize;
                let hdr_start = scan + 8;
                if hdr_start + 4 <= data.len() {
                    cur_tb_d = timebase_ms(data[hdr_start + 2]);
                    cur_tb_g = timebase_ms(data[hdr_start + 3]);
                }
                let mtr_end = hdr_start.saturating_add(sz).min(data.len());
                // Find Mtsq sub-chunk inside this MTR block
                let mut inner = hdr_start;
                while inner + 8 <= mtr_end {
                    if &data[inner..inner + 4] == b"Mtsq" {
                        let msz = u32::from_be_bytes([
                            data[inner + 4],
                            data[inner + 5],
                            data[inner + 6],
                            data[inner + 7],
                        ]) as usize;
                        let s_start = inner + 8;
                        let s_end = s_start.saturating_add(msz).min(data.len());
                        let seq = &data[s_start..s_end];
                        let mut p = 0usize;
                        let mut t_ms = 0.0f64;
                        let mut running_status: u8 = 0;

                        while p < seq.len() && notes.len() < 4096 {
                            let delta = read_vlq(seq, &mut p);
                            t_ms += delta as f64 * cur_tb_d;
                            if p >= seq.len() {
                                break;
                            }
                            let b = seq[p];
                            let status = if b >= 0x80 {
                                p += 1;
                                if b < 0xF0 {
                                    running_status = b;
                                }
                                b
                            } else if running_status >= 0x80 {
                                running_status
                            } else {
                                p += 1;
                                continue;
                            };

                            match status {
                                0xF0 => {
                                    let syx_len = read_vlq(seq, &mut p) as usize;
                                    p = p.saturating_add(syx_len).min(seq.len());
                                }
                                0xFF => {
                                    if p >= seq.len() {
                                        break;
                                    }
                                    let meta_type = seq[p];
                                    p += 1;
                                    if meta_type == 0x2F {
                                        break;
                                    }
                                    let mlen = read_vlq(seq, &mut p) as usize;
                                    p = p.saturating_add(mlen).min(seq.len());
                                }
                                0x80..=0x8F => {
                                    // MA-3/MA-5 short Note (note, gate_time)
                                    if p >= seq.len() {
                                        break;
                                    }
                                    let note = seq[p];
                                    p += 1;
                                    let gate_ticks = read_vlq(seq, &mut p);
                                    let gate_ms = (gate_ticks as f64 * cur_tb_g).clamp(15.0, 2000.0);
                                    if note > 0 && note < 128 {
                                        notes.push((t_ms, note, gate_ms, 96));
                                        max_end_ms = max_end_ms.max(t_ms + gate_ms);
                                    }
                                }
                                0x90..=0x9F => {
                                    // Full Note (note, velocity, gate_time)
                                    if p + 1 >= seq.len() {
                                        break;
                                    }
                                    let note = seq[p];
                                    let vel = seq[p + 1];
                                    p += 2;
                                    let gate_ticks = read_vlq(seq, &mut p);
                                    let gate_ms = (gate_ticks as f64 * cur_tb_g).clamp(15.0, 2000.0);
                                    if vel > 0 && note < 128 {
                                        notes.push((t_ms, note, gate_ms, vel));
                                        max_end_ms = max_end_ms.max(t_ms + gate_ms);
                                    }
                                }
                                0xA0..=0xBF | 0xE0..=0xEF => {
                                    p = p.saturating_add(2).min(seq.len());
                                }
                                0xC0..=0xDF => {
                                    p = p.saturating_add(1).min(seq.len());
                                }
                                _ => {}
                            }
                        }
                        break;
                    }
                    inner += 1;
                }
                scan = mtr_end.max(scan + 8);
            } else {
                scan += 1;
            }
        }

        if notes.is_empty() {
            return Err("SMAF/MMF container has no decodable wave or MTR/Mtsq chunks".to_string());
        }

        // Clamp rendered duration to 30s to keep memory bounded in WASM
        let total_ms = max_end_ms.min(30_000.0);
        let total_samples = ((total_ms / 1000.0) * sr as f64).ceil() as usize;
        if total_samples == 0 {
            return Err("SMAF/MMF sequence produced zero samples".to_string());
        }
        let mut samples = vec![0.0f32; total_samples];
        let sr_f = sr as f32;

        for (start_ms, midi_note, gate_ms, vel) in notes {
            if start_ms >= total_ms {
                continue;
            }
            let start_idx = ((start_ms / 1000.0) * sr as f64) as usize;
            let len = (((gate_ms / 1000.0) * sr as f64).round() as usize)
                .min(total_samples.saturating_sub(start_idx));
            if len == 0 {
                continue;
            }
            let freq = 440.0f32 * 2.0f32.powf((midi_note as f32 - 69.0) / 12.0);
            let amp = (vel as f32 / 127.0) * 0.25;
            let attack = (sr_f * 0.005).min(len as f32 * 0.25) as usize;
            let release = (sr_f * 0.025).min(len as f32 * 0.4) as usize;

            for i in 0..len {
                let env = if attack > 0 && i < attack {
                    i as f32 / attack as f32
                } else if release > 0 && i + release >= len {
                    (len - 1 - i) as f32 / release as f32
                } else {
                    1.0
                };
                let t = i as f32 / sr_f;
                let phase = (freq * t).fract();
                // Warm blend of fundamental sine + subtle triangle harmonic (retro FM feel)
                let tri = 4.0 * (phase - 0.5).abs() - 1.0;
                let sine = (std::f32::consts::TAU * phase).sin();
                samples[start_idx + i] += (sine * 0.65 + tri * 0.35) * amp * env;
            }
        }

        // Normalize softly to prevent clipping
        let peak = samples.iter().fold(0.0f32, |acc, s| acc.max(s.abs()));
        if peak > 0.9 {
            let norm = 0.85 / peak;
            for s in &mut samples {
                *s *= norm;
            }
        }

        Ok(Self {
            sample_rate: sr,
            channels: 1,
            bits_per_sample: 16,
            samples,
        })
    }

    pub fn resample(src: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
        if src.is_empty() || src_rate == 0 || dst_rate == 0 {
            return Vec::new();
        }

        let clamped_src_rate = src_rate.clamp(4_000, 192_000);
        let clamped_dst_rate = dst_rate.clamp(4_000, 192_000);
        let ratio = clamped_src_rate as f64 / clamped_dst_rate as f64;
        let max_dst_len = (clamped_dst_rate as usize).saturating_mul(60);
        let raw_dst_len = ((src.len() as f64) / ratio).ceil();
        let dst_len = if !raw_dst_len.is_finite() || raw_dst_len <= 0.0 {
            0
        } else {
            (raw_dst_len.min(max_dst_len as f64)) as usize
        };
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
    /// Supports VERSION (-2), TEMPO (-3), RESOLUTION (-4), BLOCK_START (-5), BLOCK_END (-6),
    /// PLAY_BLOCK (-7), SET_VOLUME (-8), REPEAT (-9), SILENCE (-1), and note events (0..=127).
    pub fn parse_tone_sequence(seq: &[i8], target_sample_rate: u32) -> Result<Self, String> {
        let sr = target_sample_rate.max(8000) as f32;
        let max_samples = (sr as usize).saturating_mul(60); // 60s safety cap
        let mut tempo: f32 = 30.0; // default 30 -> 120 BPM
        let mut resolution: f32 = 64.0;
        let mut volume: f32 = 100.0;
        let mut samples = Vec::new();
        let mut blocks: std::collections::HashMap<i8, (usize, usize)> =
            std::collections::HashMap::new();

        // Pass 1: index all BLOCK_START (-5) .. BLOCK_END (-6) ranges
        let mut i = 0;
        let mut open_block: Option<(i8, usize)> = None;
        while i + 1 < seq.len() {
            let cmd = seq[i];
            let arg = seq[i + 1];
            i += 2;
            match cmd {
                -5 => {
                    // BLOCK_START: start recording body right after this pair
                    open_block = Some((arg, i));
                }
                -6 => {
                    // BLOCK_END: finalize matching block body
                    if let Some((block_num, body_start)) = open_block.take() {
                        if block_num == arg || block_num >= 0 {
                            blocks.insert(block_num, (body_start, i - 2));
                        }
                    }
                }
                -9 if i + 1 < seq.len() => {
                    // Skip REPEAT's (note, dur) operand pair
                    i += 2;
                }
                _ => {}
            }
        }

        // Pass 2: render top-level sequence (skipping block definitions, expanding PLAY_BLOCK)
        Self::render_tone_range(
            seq,
            0,
            seq.len(),
            &blocks,
            &mut tempo,
            &mut resolution,
            &mut volume,
            &mut samples,
            sr,
            max_samples,
            0,
        );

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

    #[allow(clippy::too_many_arguments)]
    fn render_tone_range(
        seq: &[i8],
        start: usize,
        end: usize,
        blocks: &std::collections::HashMap<i8, (usize, usize)>,
        tempo: &mut f32,
        resolution: &mut f32,
        volume: &mut f32,
        samples: &mut Vec<f32>,
        sr: f32,
        max_samples: usize,
        depth: usize,
    ) {
        if depth > 8 || start >= end {
            return;
        }
        let mut i = start;
        let mut in_block_def = false;
        while i + 1 < end && samples.len() < max_samples {
            let cmd = seq[i];
            let arg = seq[i + 1];
            i += 2;

            if in_block_def {
                if cmd == -6 {
                    in_block_def = false;
                } else if cmd == -9 && i + 1 < end {
                    i += 2;
                }
                continue;
            }

            match cmd {
                -2 => {} // VERSION
                -3 if arg > 0 => {
                    *tempo = arg as f32;
                }
                -4 if arg > 0 => {
                    *resolution = arg as f32;
                }
                -5 => {
                    // Skip block definition body during top-level playback
                    if depth == 0 {
                        in_block_def = true;
                    }
                }
                -6 => {} // BLOCK_END
                -7 => {
                    // PLAY_BLOCK
                    if let Some(&(b_start, b_end)) = blocks.get(&arg) {
                        Self::render_tone_range(
                            seq,
                            b_start,
                            b_end,
                            blocks,
                            tempo,
                            resolution,
                            volume,
                            samples,
                            sr,
                            max_samples,
                            depth + 1,
                        );
                    }
                }
                -8 => {
                    *volume = (arg as i32).clamp(0, 100) as f32;
                }
                -9 if i + 1 < end => {
                    // REPEAT: arg = count, followed by note, duration
                    let count = (arg as i32).clamp(1, 32);
                    let note = seq[i];
                    let dur = seq[i + 1];
                    i += 2;
                    let dur_sec =
                        (dur.max(1) as f32 * 240.0) / (*resolution * tempo.max(1.0) * 4.0);
                    let n_samp = ((sr * dur_sec) as usize)
                        .min(sr as usize * 4)
                        .min(max_samples.saturating_sub(samples.len()));
                    for _ in 0..count {
                        if samples.len() >= max_samples {
                            break;
                        }
                        let take = n_samp.min(max_samples.saturating_sub(samples.len()));
                        Self::append_tone_note(samples, note, take, *volume, sr);
                    }
                }
                -1 => {
                    // SILENCE
                    let dur_sec =
                        (arg.max(1) as f32 * 240.0) / (*resolution * tempo.max(1.0) * 4.0);
                    let n_samp = ((sr * dur_sec) as usize)
                        .min(sr as usize * 4)
                        .min(max_samples.saturating_sub(samples.len()));
                    samples.resize(samples.len() + n_samp, 0.0);
                }
                note if note >= 0 => {
                    let dur_sec =
                        (arg.max(1) as f32 * 240.0) / (*resolution * tempo.max(1.0) * 4.0);
                    let n_samp = ((sr * dur_sec) as usize)
                        .min(sr as usize * 4)
                        .min(max_samples.saturating_sub(samples.len()));
                    Self::append_tone_note(samples, note, n_samp, *volume, sr);
                }
                _ => {}
            }
        }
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
        let wav = wav_file(1, 1, 8000, 12, &[0u8; 12]);
        let err = WavDecoder::parse(&wav, 8000).expect_err("12-bit must be rejected");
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

    #[test]
    fn parses_smaf_mtr_mtsq_note_sequence() {
        // Minimal MMMD -> MTR\x05 -> Mtsq with one 0x90 note and one 0x80 MA-3/MA-5 short note
        let mtsq: &[u8] = &[
            0x00, 0x90, 0x48, 0x60, 0x10, // delta=0, C5, vel=96, gate=16 (64ms)
            0x10, 0x80, 0x43, 0x10,       // delta=16 (64ms), G4, gate=16 (64ms)
            0x08, 0xFF, 0x2F, 0x00,       // EOT
        ];
        let mut mtr = Vec::new();
        mtr.extend_from_slice(&[0x02, 0x00, 0x02, 0x02]); // Mobile Standard, 4ms/tick
        mtr.extend_from_slice(b"Mtsq");
        mtr.extend_from_slice(&(mtsq.len() as u32).to_be_bytes());
        mtr.extend_from_slice(mtsq);

        let mut mmmd = Vec::new();
        mmmd.extend_from_slice(b"MMMD");
        let total_sz = (8 + mtr.len()) as u32;
        mmmd.extend_from_slice(&total_sz.to_be_bytes());
        mmmd.extend_from_slice(b"MTR\x05");
        mmmd.extend_from_slice(&(mtr.len() as u32).to_be_bytes());
        mmmd.extend_from_slice(&mtr);

        let wav = WavDecoder::parse_smaf(&mmmd, 8000).expect("must decode MTR/Mtsq SMAF");
        assert!(wav.samples.len() > 800, "expected audible PCM length, got {}", wav.samples.len());
        let peak = wav.samples.iter().fold(0.0f32, |acc, s| acc.max(s.abs()));
        assert!(peak > 0.05, "expected audible peak, got {peak}");
    }

    #[test]
    fn parses_tone_control_blocks_and_play_block() {
        // Define block 0 (C4, E4) and play it twice via PLAY_BLOCK (-7, 0)
        let seq_single: &[i8] = &[-2, 1, -3, 30, -4, 64, 60, 8, 64, 8];
        let seq_blocks: &[i8] = &[
            -2, 1, -3, 30, -4, 64,
            -5, 0, 60, 8, 64, 8, -6, 0, // block 0
            -7, 0,                      // play block 0
            -7, 0,                      // play block 0 again
        ];
        let one = WavDecoder::parse_tone_sequence(seq_single, 8000).expect("single seq");
        let two = WavDecoder::parse_tone_sequence(seq_blocks, 8000).expect("block seq");
        assert_eq!(two.samples.len(), one.samples.len() * 2);

        // Self-referential block must terminate cleanly under recursion depth guard
        let seq_rec: &[i8] = &[-2, 1, -5, 0, 60, 8, -7, 0, -6, 0, -7, 0];
        let rec = WavDecoder::parse_tone_sequence(seq_rec, 8000).expect("recursive block guard");
        assert!(!rec.samples.is_empty());
    }

    #[test]
    fn clamps_malformed_sample_rate_and_caps_resample_length_to_60s() {
        // Malformed WAV claiming sample_rate = 1 Hz must be clamped to 4000 Hz, not OOM.
        let pcm = vec![0u8; 2 * 400]; // 400 frames
        let wav = wav_file(1, 1, 1, 16, &pcm);
        let dec = WavDecoder::parse(&wav, 44_100).expect("clamped wav");
        // 400 frames @ 4000 Hz -> ~4410 frames @ 44100 Hz (not 17.6M frames!)
        assert!(dec.samples.len() <= 5_000, "unexpected len {}", dec.samples.len());

        // Direct resample cap: 120 seconds of 4000 Hz PCM upsampled to 8000 Hz must cap at 60s (480_000 samples).
        let long_src = vec![0.25f32; 4_000 * 120];
        let capped = WavDecoder::resample(&long_src, 4_000, 8_000);
        assert_eq!(capped.len(), 8_000 * 60);
    }
}
