use j2me_stdlib::m3d::{Mat4, SoftwareRenderer3D, Vertex3D};
use j2me_stdlib::media::midi::{MidiSequence, MidiSynthesizer};
use j2me_stdlib::media::wav::WavDecoder;
use j2me_stdlib::midp::lcdui::font::{
    FontSpec, FACE_MONOSPACE, FACE_PROPORTIONAL, FACE_SYSTEM, SIZE_MEDIUM, STYLE_BOLD, STYLE_PLAIN,
};
use j2me_stdlib::midp::lcdui::image::Image;

#[test]
fn test_m3d_near_plane_clipping_renders_front_part() {
    let mut renderer = SoftwareRenderer3D::new(64, 64);
    let mut fb = vec![0u32; 64 * 64];

    // Perspective projection looking down -Z with near = 1.0, far = 100.0
    let mvp = Mat4::perspective(60.0, 1.0, 1.0, 100.0);

    // Vertex v0 is BEHIND the camera / near plane (z = +2.0 -> clip w = -2.0 <= 0.001)
    // Vertices v1 and v2 are IN FRONT of the camera (z = -3.0 -> clip w = +3.0)
    let v0 = Vertex3D {
        pos: [0.0, 1.5, 2.0],
        uv: [0.5, 0.0],
        color: 0xFFFF_0000,
    };
    let v1 = Vertex3D {
        pos: [-1.5, -1.0, -3.0],
        uv: [0.0, 1.0],
        color: 0xFFFF_0000,
    };
    let v2 = Vertex3D {
        pos: [1.5, -1.0, -3.0],
        uv: [1.0, 1.0],
        color: 0xFFFF_0000,
    };

    renderer.draw_triangle(&mut fb, &v0, &v1, &v2, &mvp, None, true, true, 162, false);

    let drawn_pixels = fb.iter().filter(|&&px| px != 0).count();
    assert!(
        drawn_pixels > 50,
        "Near-plane clipped triangle must still render its visible front portion, got {drawn_pixels} pixels"
    );
}

#[test]
fn test_m3d_bilinear_texture_filtering_interpolates_texels() {
    let mut renderer = SoftwareRenderer3D::new(32, 32);
    let mut fb = vec![0u32; 32 * 32];

    // 2x2 checkerboard texture: black (0,0), white (1,0), white (0,1), black (1,1)
    let mut tex = Image::new_mutable(2, 2);
    let pixels = &mut *tex.pixels;
    pixels[0] = 0xFF00_0000; // (0,0) black
    pixels[1] = 0xFFFF_FFFF; // (1,0) white
    pixels[2] = 0xFFFF_FFFF; // (0,1) white
    pixels[3] = 0xFF00_0000; // (1,1) black

    let mvp = Mat4::identity();
    let v0 = Vertex3D {
        pos: [-1.0, 1.0, 0.0],
        uv: [0.0, 0.0],
        color: 0xFFFF_FFFF,
    };
    let v1 = Vertex3D {
        pos: [-1.0, -1.0, 0.0],
        uv: [0.0, 1.0],
        color: 0xFFFF_FFFF,
    };
    let v2 = Vertex3D {
        pos: [1.0, -1.0, 0.0],
        uv: [1.0, 1.0],
        color: 0xFFFF_FFFF,
    };
    let v3 = Vertex3D {
        pos: [1.0, 1.0, 0.0],
        uv: [1.0, 0.0],
        color: 0xFFFF_FFFF,
    };

    renderer.draw_triangle(&mut fb, &v0, &v1, &v2, &mvp, Some(&tex), false, false, 162, false);
    renderer.draw_triangle(&mut fb, &v0, &v2, &v3, &mvp, Some(&tex), false, false, 162, false);

    // With bilinear filtering, intermediate gray pixels (neither 0 nor 255 in R channel) MUST exist
    let intermediate_gray_pixels = fb
        .iter()
        .filter(|&&px| {
            let r = px & 0xFF;
            r > 16 && r < 239
        })
        .count();
    assert!(
        intermediate_gray_pixels > 20,
        "Bilinear texture filtering must produce smooth intermediate gray pixels, got {intermediate_gray_pixels}"
    );
}

fn build_wav(
    format_tag: u16,
    channels: u16,
    sample_rate: u32,
    block_align: u16,
    bits_per_sample: u16,
    data: &[u8],
) -> Vec<u8> {
    let byte_rate = sample_rate * (block_align as u32);
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    let riff_size = (4 + 24 + 8 + data.len()) as u32;
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");

    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&format_tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());

    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

#[test]
fn test_wav_decoder_ima_adpcm_and_ieee_float() {
    // 1. IEEE Float (format tag 3, 32-bit mono)
    let mut float_bytes = Vec::new();
    for i in 0..64 {
        let s = ((i as f32) * 0.25).sin() * 0.8;
        float_bytes.extend_from_slice(&s.to_le_bytes());
    }
    let float_wav = build_wav(3, 1, 22050, 4, 32, &float_bytes);
    let decoded_float = WavDecoder::parse(&float_wav, 22050).expect("IEEE Float WAV must decode");
    assert_eq!(decoded_float.samples.len(), 64);
    assert!(decoded_float.samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    assert!(decoded_float.samples.iter().any(|s| s.abs() > 0.5));

    // 2. IMA-ADPCM (format tag 0x0011 = 17, 4-bit mono, 1 block of 16 bytes)
    // Header (4 bytes): predictor = 1000 (i16 LE), step_index = 20 (u8), reserved = 0 (u8)
    // Followed by 12 bytes = 24 nibbles of encoded deltas
    let mut adpcm_block = Vec::new();
    adpcm_block.extend_from_slice(&1000i16.to_le_bytes());
    adpcm_block.push(20u8);
    adpcm_block.push(0u8);
    adpcm_block.extend_from_slice(&[0x31, 0xA2, 0x45, 0x9B, 0x12, 0x8F, 0x33, 0xC4, 0x21, 0x99, 0x44, 0xA5]);
    let adpcm_wav = build_wav(0x0011, 1, 22050, 16, 4, &adpcm_block);
    let decoded_adpcm = WavDecoder::parse(&adpcm_wav, 22050).expect("IMA-ADPCM WAV must decode");
    assert_eq!(
        decoded_adpcm.samples.len(),
        1 + 24,
        "Mono IMA-ADPCM 16-byte block must yield 1 predictor + 24 nibble samples"
    );
    assert!(decoded_adpcm.samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    assert!(decoded_adpcm.samples.iter().any(|s| s.abs() > 0.01));

    // 3. Unknown format tag must still be rejected
    let bad_wav = build_wav(0x9999, 1, 22050, 2, 16, &[0u8; 16]);
    assert!(WavDecoder::parse(&bad_wav, 22050).is_err());
}

fn build_single_note_smf(program: u8, note: u8) -> Vec<u8> {
    let track = vec![
        // Delta 0: Program Change ch0
        0x00, 0xC0, program,
        // Delta 0: Note On ch0
        0x00, 0x90, note, 100,
        // Delta 96: Note Off ch0
        96, 0x80, note, 0,
        // End of track
        0x00, 0xFF, 0x2F, 0x00,
    ];

    let mut smf = Vec::new();
    smf.extend_from_slice(b"MThd");
    smf.extend_from_slice(&6u32.to_be_bytes());
    smf.extend_from_slice(&0u16.to_be_bytes()); // format 0
    smf.extend_from_slice(&1u16.to_be_bytes()); // 1 track
    smf.extend_from_slice(&96u16.to_be_bytes()); // 96 ticks/quarter
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);
    smf
}

#[test]
fn test_midi_gm_wavetable_bank_renders_distinct_instruments() {
    let programs = [0u8, 16, 32, 40, 56, 80];
    let mut outputs: Vec<Vec<f32>> = Vec::new();

    for &prog in &programs {
        let smf = build_single_note_smf(prog, 60);
        let seq = MidiSequence::parse(&smf).expect("SMF must parse");
        let mut synth = MidiSynthesizer::new(seq, 22050);
        synth.start();
        let mut buf = Vec::with_capacity(2048);
        synth.render_samples(2048, &mut buf);

        assert!(buf.iter().all(|s| s.is_finite()));
        let peak = buf.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(peak > 0.01, "GM program {prog} produced silent PCM (peak={peak})");
        outputs.push(buf);
    }

    // Piano (0) vs Brass (56) must have distinct waveforms
    let diff: f32 = outputs[0]
        .iter()
        .zip(outputs[4].iter())
        .map(|(a, b)| (a - b).abs())
        .sum();
    assert!(
        diff > 1.0,
        "GM Wavetable Piano and Brass must produce distinct waveforms, L1 diff={diff}"
    );
}

#[test]
fn test_font_proportional_metrics_latin_and_cyrillic() {
    let prop = FontSpec::new(FACE_PROPORTIONAL, STYLE_PLAIN, SIZE_MEDIUM);
    let sys = FontSpec::new(FACE_SYSTEM, STYLE_PLAIN, SIZE_MEDIUM);
    let mono = FontSpec::new(FACE_MONOSPACE, STYLE_PLAIN, SIZE_MEDIUM);
    let bold = FontSpec::new(FACE_PROPORTIONAL, STYLE_BOLD, SIZE_MEDIUM);

    assert!(
        prop.char_width('i') < prop.char_width('W'),
        "Proportional 'i' ({}) must be narrower than 'W' ({})",
        prop.char_width('i'),
        prop.char_width('W')
    );
    assert!(
        sys.char_width('.') < sys.char_width('Ж'),
        "System '.' ({}) must be narrower than Cyrillic 'Ж' ({})",
        sys.char_width('.'),
        sys.char_width('Ж')
    );
    assert_eq!(mono.char_width('i'), mono.char_width('W'));
    assert!(bold.char_width('A') > prop.char_width('A'));

    let text = "Hi! Привет, World.";
    let expected_sum: i32 = text.chars().map(|c| prop.char_width(c)).sum();
    assert_eq!(prop.string_width(text), expected_sum);
    assert_eq!(
        prop.substring_width(text, 4, 6),
        prop.string_width("Привет")
    );
}
