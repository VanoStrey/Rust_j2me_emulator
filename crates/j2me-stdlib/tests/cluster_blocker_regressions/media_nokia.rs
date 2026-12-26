#[allow(unused_imports)]
use j2me_core::heap::object::{ArrayData, Heap, ObjectData};
#[allow(unused_imports)]
use j2me_core::heap::value::JavaValue;
#[allow(unused_imports)]
use j2me_core::threads::green_thread::{GreenThread, ThreadId};
#[allow(unused_imports)]
use j2me_core::threads::scheduler::Scheduler;
#[allow(unused_imports)]
use j2me_core::vm::class_loader::ClassLoader;
#[allow(unused_imports)]
use j2me_core::vm::frame::Frame;
#[allow(unused_imports)]
use j2me_stdlib::bridge::context::{GraphicsTarget, VmContext};
#[allow(unused_imports)]
use j2me_stdlib::bridge::native_bridge::NativeBridge;
#[allow(unused_imports)]
use j2me_stdlib::midp::lcdui::image::Image;
#[allow(unused_imports)]
use j2me_stdlib::nokia::DirectGraphics;
#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::sync::Arc;

#[test]
fn test_cyberpunk_audio_and_menu_trace() {
    let jar_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("web/cyberpunk.jar");

    if !jar_path.exists() {
        println!("cyberpunk.jar not found, skipping");
        return;
    }

    let jar_bytes = std::fs::read(&jar_path).expect("read jar");
    let mut emu = j2me_stdlib::emulator::J2meEmulator::new(176, 208, 44100);
    emu.load_jar(&jar_bytes).expect("load cyberpunk jar");

    let mut total_samples = 0usize;
    let mut audio_energy = 0.0f64;
    let mut audio_buf = vec![0.0f32; 1024];

    for frame in 0..2200 {
        // Press FIRE / KEY_NUM5 to dismiss title and enter menu
        if frame % 30 == 0 {
            emu.key_event(-5, true);
        }
        if frame % 30 == 5 {
            emu.key_event(-5, false);
        }

        emu.tick(16.6);
        let read = emu.read_audio_samples(&mut audio_buf);
        total_samples += read;
        for &s in &audio_buf[..read] {
            assert!(s.is_finite(), "Audio sample must be finite (no NaN/Inf)");
            audio_energy += (s as f64) * (s as f64);
        }
    }

    let total_instructions: u64 = emu
        .scheduler
        .threads
        .iter()
        .map(|t| t.instructions_executed)
        .sum();
    let non_black_pixels = emu
        .context
        .framebuffer
        .iter()
        .filter(|&&p| (p & 0x00FFFFFF) != 0)
        .count();

    println!(
        "Cyberpunk trace: players count = {}, active players = {}, total_samples = {}, audio_energy = {:.4}, non_black = {}, inst_count = {}, threads: {:?}",
        emu.context.players.len(),
        emu.context
            .players
            .values()
            .filter(|p| p.state == j2me_stdlib::media::manager::STATE_STARTED)
            .count(),
        total_samples,
        audio_energy,
        non_black_pixels,
        total_instructions,
        emu.scheduler
            .threads
            .iter()
            .map(|t| (&t.name, format!("{:?}", t.state)))
            .collect::<Vec<_>>()
    );

    assert!(
        total_instructions > 100_000,
        "Cyberpunk must execute substantial guest bytecode, got {total_instructions}"
    );
    assert!(
        emu.context.current_displayable.is_some(),
        "Cyberpunk must install an active Displayable"
    );
    assert!(
        emu.context.paint_calls_count > 0 && non_black_pixels > 500,
        "Cyberpunk must render visible graphics (paint_calls={}, non_black_pixels={})",
        emu.context.paint_calls_count,
        non_black_pixels
    );
    assert!(
        emu.context.framebuffer_changes_count >= 2,
        "Cyberpunk must advance frames/menus during trace (fb_changes={})",
        emu.context.framebuffer_changes_count
    );
    assert!(
        emu.scheduler.active_thread_count() > 0,
        "Cyberpunk main loop thread must remain alive without deadlocking"
    );
    assert!(
        emu.context.exception_telemetry.fatal_guest_exception.is_none(),
        "Cyberpunk trace must not hit a fatal uncaught guest exception: {:?}",
        emu.context.exception_telemetry.fatal_guest_exception
    );
}

#[test]
fn test_phase51_cyberpunk_datainputstream_midi_audio_playback() {
    let jar_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("web/cyberpunk.jar");

    if !jar_path.exists() {
        println!("cyberpunk.jar not found, skipping");
        return;
    }

    let jar_bytes = std::fs::read(&jar_path).expect("read jar");
    let jar = j2me_core::jar::JarArchive::parse(&jar_bytes).expect("parse jar");
    let midi_bytes = jar.get_entry("menu.mid").expect("menu.mid entry").to_vec();
    assert!(midi_bytes.starts_with(b"MThd"), "valid MIDI file header");

    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(5000);
    let mut context = VmContext::new(176, 208, 44100);

    // 1. Create ByteArrayInputStream
    let byte_arr = heap.alloc_array(ArrayData::Byte(
        midi_bytes.iter().map(|&b| b as i8).collect(),
    ));
    let bais = heap.alloc_instance("java/io/ByteArrayInputStream");
    heap.set_field(bais, "buf", JavaValue::Object(Some(byte_arr)));
    heap.set_field(bais, "count", JavaValue::Int(midi_bytes.len() as i32));
    heap.set_field(bais, "pos", JavaValue::Int(0));

    // 2. Wrap in DataInputStream (like CyberPunk h.a(String) does)
    let dis = heap.alloc_instance("java/io/DataInputStream");
    NativeBridge::dispatch(
        "java/io/DataInputStream",
        "<init>",
        "(Ljava/io/InputStream;)V",
        Some(dis),
        &[JavaValue::Object(Some(bais))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // 3. Call Manager.createPlayer(InputStream, "audio/midi")
    let mime_id = heap.alloc_string("audio/midi");
    let player_val = NativeBridge::dispatch(
        "javax/microedition/media/Manager",
        "createPlayer",
        "(Ljava/io/InputStream;Ljava/lang/String;)Ljavax/microedition/media/Player;",
        None,
        &[JavaValue::Object(Some(dis)), JavaValue::Object(Some(mime_id))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();

    let player_id = player_val.as_object().unwrap().unwrap();
    let player = context.players.get_mut(&player_id).expect("player registered");
    assert!(player.midi_synth.is_some(), "midi_synth must be successfully initialized from DataInputStream");

    // 4. Start Player
    NativeBridge::dispatch(
        "javax/microedition/media/Player",
        "start",
        "()V",
        Some(player_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // 5. Render audio samples into ring buffer
    let player = context.players.get_mut(&player_id).unwrap();
    player.render_audio_into_buffer(1024, &mut context.audio);

    let mut buf = vec![0.0f32; 1024];
    let count = context.audio.read_samples(&mut buf);
    assert!(count > 0, "audio samples must be generated from MIDI");
    let peak = buf[..count].iter().fold(0.0f32, |acc, &s| acc.max(s.abs()));
    assert!(peak > 0.0, "synthesizer must produce audible sound waves, peak = {peak}");
    println!("Phase 5.1 MIDI test passed: rendered {} samples with peak amplitude {:.4}", count, peak);
}

#[test]
fn test_phase51_nokia_direct_graphics_draw_pixels_byte_formats() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(16, 16, 44100);

    let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
    context.get_or_create_graphics(g_id, GraphicsTarget::Display);

    let dg_val = NativeBridge::dispatch(
        "com/nokia/mid/ui/DirectUtils",
        "getDirectGraphics",
        "(Ljavax/microedition/lcdui/Graphics;)Lcom/nokia/mid/ui/DirectGraphics;",
        None,
        &[JavaValue::Object(Some(g_id))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();
    let dg_id = dg_val.as_object().unwrap().unwrap();

    // 1. TYPE_BYTE_1_GRAY: 8x8 image = 8 bytes.
    // Row 0: 0b10101010 = 0xAA.
    let mut pixels_1gray = vec![0i8; 8];
    pixels_1gray[0] = 0xAA_u8 as i8; // 1, 0, 1, 0, 1, 0, 1, 0
    let pix_arr = heap.alloc_array(ArrayData::Byte(pixels_1gray.clone()));

    NativeBridge::dispatch(
        "com/nokia/mid/ui/DirectGraphics",
        "drawPixels",
        "([B[BIIIIIIII)V",
        Some(dg_id),
        &[
            JavaValue::Object(Some(pix_arr)),
            JavaValue::Object(None), // no mask
            JavaValue::Int(0),       // offset
            JavaValue::Int(8),       // scanlength (8 pixels)
            JavaValue::Int(0),       // x
            JavaValue::Int(0),       // y
            JavaValue::Int(8),       // width
            JavaValue::Int(8),       // height
            JavaValue::Int(0),       // manipulation
            JavaValue::Int(DirectGraphics::TYPE_BYTE_1_GRAY),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Pixel (0, 0) should be white (bit 7 = 1 -> 255), pixel (1, 0) should be black (bit 6 = 0 -> 0)
    assert_eq!(context.framebuffer[0], 0xFFFFFFFF);
    assert_eq!(context.framebuffer[1], 0xFF000000);

    // 2. Test transparency mask with 1_GRAY:
    // Mask with bit 7 = 0 (transparent) and bit 6 = 1 (opaque)
    let mut mask_bytes = vec![0i8; 8];
    mask_bytes[0] = 0x40_u8 as i8; // 0, 1, 0, 0, 0, 0, 0, 0
    let mask_arr = heap.alloc_array(ArrayData::Byte(mask_bytes));

    // Reset framebuffer to red
    context.framebuffer.fill(0xFFFF0000);

    NativeBridge::dispatch(
        "com/nokia/mid/ui/DirectGraphics",
        "drawPixels",
        "([B[BIIIIIIII)V",
        Some(dg_id),
        &[
            JavaValue::Object(Some(pix_arr)),
            JavaValue::Object(Some(mask_arr)), // with mask
            JavaValue::Int(0),
            JavaValue::Int(8),
            JavaValue::Int(0),
            JavaValue::Int(0),
            JavaValue::Int(8),
            JavaValue::Int(8),
            JavaValue::Int(0),
            JavaValue::Int(DirectGraphics::TYPE_BYTE_1_GRAY),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Pixel (0, 0): masked out -> remains red (0xFFFF0000)
    // Pixel (1, 0): mask bit is 1 -> drawn as black (0xFF000000)
    assert_eq!(context.framebuffer[0], 0xFFFF0000, "Pixel (0,0) must remain background because mask bit is 0");
    assert_eq!(context.framebuffer[1], 0xFF000000, "Pixel (1,0) must be black because mask bit is 1");
}

#[test]
fn test_player_get_controls_and_volume_control() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let player_id = heap.alloc_instance("javax/microedition/media/Player");
    let (_pid, player) = context.alloc_player("audio/midi", vec![1, 2, 3]);
    context.players.insert(player_id, player);

    // Call Player.getControls()
    let controls_arr_val = NativeBridge::dispatch(
        "javax/microedition/media/Player",
        "getControls",
        "()[Ljavax/microedition/media/Control;",
        Some(player_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();

    let arr_id = controls_arr_val.as_object().unwrap().unwrap();
    let arr_data = match heap.get(arr_id).unwrap() {
        ObjectData::Array(ArrayData::Reference(r)) => r.clone(),
        _ => panic!("Expected reference array"),
    };
    assert!(!arr_data.is_empty(), "Controls array must not be empty");
    let vc_id = arr_data[0].unwrap();

    // Call VolumeControl.setLevel(75)
    let lvl = NativeBridge::dispatch(
        "javax/microedition/media/control/VolumeControl",
        "setLevel",
        "(I)I",
        Some(vc_id),
        &[JavaValue::Int(75)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(lvl, 75);

    // Call VolumeControl.getLevel()
    let get_lvl = NativeBridge::dispatch(
        "javax/microedition/media/control/VolumeControl",
        "getLevel",
        "()I",
        Some(vc_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(get_lvl, 75);

    // Clamping setLevel(150) -> 100
    let clamped = NativeBridge::dispatch(
        "javax/microedition/media/control/VolumeControl",
        "setLevel",
        "(I)I",
        Some(vc_id),
        &[JavaValue::Int(150)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(clamped, 100);

    // setMute(true)
    NativeBridge::dispatch(
        "javax/microedition/media/control/VolumeControl",
        "setMute",
        "(Z)V",
        Some(vc_id),
        &[JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let is_muted = NativeBridge::dispatch(
        "javax/microedition/media/control/VolumeControl",
        "isMuted",
        "()Z",
        Some(vc_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(is_muted, 1);
}

#[test]
fn test_nokia_direct_graphics_native_pixel_format() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let dg_id = heap.alloc_instance("com/nokia/mid/ui/DirectGraphics");
    let format = NativeBridge::dispatch(
        "com/nokia/mid/ui/DirectGraphics",
        "getNativePixelFormat",
        "()I",
        Some(dg_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();

    assert_eq!(format, 4444);
}

#[test]
fn test_audio_no_clipping_and_pcm_resampling() {
    // 1. Build a 5-note polyphonic MIDI chord with maximum velocity 127
    let track = vec![
        0x00, 0x90, 0x3C, 0x7F, // Note On C4 (60) vel 127
        0x00, 0x90, 0x40, 0x7F, // Note On E4 (64) vel 127
        0x00, 0x90, 0x43, 0x7F, // Note On G4 (67) vel 127
        0x00, 0x90, 0x47, 0x7F, // Note On B4 (71) vel 127
        0x00, 0x90, 0x48, 0x7F, // Note On C5 (72) vel 127
        0x60, 0x80, 0x3C, 0x00, // Note Off C4
        0x00, 0x80, 0x40, 0x00, // Note Off E4
        0x00, 0x80, 0x43, 0x00, // Note Off G4
        0x00, 0x80, 0x47, 0x00, // Note Off B4
        0x00, 0x80, 0x48, 0x00, // Note Off C5
        0x00, 0xFF, 0x2F, 0x00, // End of track
    ];

    let mut smf = Vec::new();
    smf.extend_from_slice(b"MThd");
    smf.extend_from_slice(&6u32.to_be_bytes());
    smf.extend_from_slice(&0u16.to_be_bytes()); // format 0
    smf.extend_from_slice(&1u16.to_be_bytes()); // 1 track
    smf.extend_from_slice(&96u16.to_be_bytes()); // 96 division
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);

    let seq = j2me_stdlib::media::midi::MidiSequence::parse(&smf).expect("valid SMF");
    let mut synth = j2me_stdlib::media::midi::MidiSynthesizer::new(seq, 44100);
    synth.volume = 100;
    synth.start();

    let mut samples = Vec::new();
    synth.render_samples(44100, &mut samples);
    assert_eq!(samples.len(), 44100);

    // Verify no NaN/Inf, all strictly within [-1.0, 1.0], and 0% clipping (sample.abs() < 0.99)
    let mut clipped_count = 0;
    let mut peak = 0.0f32;
    for &s in &samples {
        assert!(!s.is_nan(), "Sample must not be NaN");
        assert!(!s.is_infinite(), "Sample must not be Infinite");
        assert!(s >= -1.0 && s <= 1.0, "Sample out of bounds: {}", s);
        let abs = s.abs();
        if abs > peak {
            peak = abs;
        }
        if abs >= 0.99 {
            clipped_count += 1;
        }
    }
    assert!(peak > 0.05, "Chord should produce audible sound, got peak {}", peak);
    assert_eq!(clipped_count, 0, "Clipped samples must be 0, got {}", clipped_count);

    // 2. Test 8-bit unsigned WAV decoding
    let mut wav_8bit_pcm = Vec::new();
    let num_8bit_frames = 400;
    for i in 0..num_8bit_frames {
        let val = 128.0 + 100.0 * (i as f32 * 0.1).sin();
        wav_8bit_pcm.push(val.round() as u8);
    }
    let mut wav_8bit = Vec::new();
    wav_8bit.extend_from_slice(b"RIFF");
    wav_8bit.extend_from_slice(&(36 + wav_8bit_pcm.len() as u32).to_le_bytes());
    wav_8bit.extend_from_slice(b"WAVE");
    wav_8bit.extend_from_slice(b"fmt ");
    wav_8bit.extend_from_slice(&16u32.to_le_bytes());
    wav_8bit.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav_8bit.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav_8bit.extend_from_slice(&22050u32.to_le_bytes()); // 22050 Hz
    wav_8bit.extend_from_slice(&22050u32.to_le_bytes()); // byte rate
    wav_8bit.extend_from_slice(&1u16.to_le_bytes()); // block align
    wav_8bit.extend_from_slice(&8u16.to_le_bytes()); // 8 bits
    wav_8bit.extend_from_slice(b"data");
    wav_8bit.extend_from_slice(&(wav_8bit_pcm.len() as u32).to_le_bytes());
    wav_8bit.extend_from_slice(&wav_8bit_pcm);

    let dec_8bit = j2me_stdlib::media::wav::WavDecoder::parse(&wav_8bit, 44100).expect("parse 8-bit WAV");
    assert!(!dec_8bit.samples.is_empty());
    for &s in &dec_8bit.samples {
        assert!(!s.is_nan() && !s.is_infinite());
        assert!(s >= -1.0 && s <= 1.0);
    }

    // 3. Test 16-bit signed WAV decoding
    let mut wav_16bit_pcm = Vec::new();
    let num_16bit_frames = 400;
    for i in 0..num_16bit_frames {
        let val = (25000.0 * (i as f32 * 0.1).sin()) as i16;
        wav_16bit_pcm.extend_from_slice(&val.to_le_bytes());
    }
    let mut wav_16bit = Vec::new();
    wav_16bit.extend_from_slice(b"RIFF");
    wav_16bit.extend_from_slice(&(36 + wav_16bit_pcm.len() as u32).to_le_bytes());
    wav_16bit.extend_from_slice(b"WAVE");
    wav_16bit.extend_from_slice(b"fmt ");
    wav_16bit.extend_from_slice(&16u32.to_le_bytes());
    wav_16bit.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav_16bit.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav_16bit.extend_from_slice(&44100u32.to_le_bytes()); // 44100 Hz
    wav_16bit.extend_from_slice(&88200u32.to_le_bytes()); // byte rate
    wav_16bit.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav_16bit.extend_from_slice(&16u16.to_le_bytes()); // 16 bits
    wav_16bit.extend_from_slice(b"data");
    wav_16bit.extend_from_slice(&(wav_16bit_pcm.len() as u32).to_le_bytes());
    wav_16bit.extend_from_slice(&wav_16bit_pcm);

    let dec_16bit = j2me_stdlib::media::wav::WavDecoder::parse(&wav_16bit, 44100).expect("parse 16-bit WAV");
    assert!(!dec_16bit.samples.is_empty());
    for &s in &dec_16bit.samples {
        assert!(!s.is_nan() && !s.is_infinite());
        assert!(s >= -1.0 && s <= 1.0);
    }
}

#[test]
fn test_cycle2_graphics_stroke_grayscale_and_nokia_triangle() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
    context.get_or_create_graphics(g_id, GraphicsTarget::Display);

    NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "setStrokeStyle",
        "(I)V",
        Some(g_id),
        &[JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let style = NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "getStrokeStyle",
        "()I",
        Some(g_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(style, 1);

    NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "setGrayScale",
        "(I)V",
        Some(g_id),
        &[JavaValue::Int(0x80)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let gray = NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "getGrayScale",
        "()I",
        Some(g_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(gray, 0x80);

    // DirectGraphics fillTriangle
    let img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
    context
        .images
        .insert(img_id, Image::new_mutable_with_color(32, 32, 0));
    let img_g = heap.alloc_instance("javax/microedition/lcdui/Graphics");
    context.get_or_create_graphics(img_g, GraphicsTarget::Image(img_id));
    let dg_id = NativeBridge::dispatch(
        "com/nokia/mid/ui/DirectUtils",
        "getDirectGraphics",
        "(Ljavax/microedition/lcdui/Graphics;)Lcom/nokia/mid/ui/DirectGraphics;",
        None,
        &[JavaValue::Object(Some(img_g))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();

    NativeBridge::dispatch(
        "com/nokia/mid/ui/DirectGraphics",
        "fillTriangle",
        "(IIIIIII)V",
        Some(dg_id),
        &[
            JavaValue::Int(2),
            JavaValue::Int(2),
            JavaValue::Int(28),
            JavaValue::Int(2),
            JavaValue::Int(15),
            JavaValue::Int(28),
            JavaValue::Int(0xFFFF0000u32 as i32),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let non_zero = context.images[&img_id]
        .pixels
        .iter()
        .filter(|&&p| p != 0)
        .count();
    assert!(non_zero > 50, "DirectGraphics.fillTriangle must rasterize pixels");
}

#[test]
fn test_cycle2_samsung_audioclip_and_nokia_sound_listener() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let clip = heap.alloc_instance("com/samsung/util/AudioClip");
    let midi_hdr = heap.alloc_array(ArrayData::Byte(vec![
        b'M' as i8, b'T' as i8, b'h' as i8, b'd' as i8, 0, 0, 0, 6, 0, 0, 0, 1, 0, 96,
    ]));
    NativeBridge::dispatch(
        "com/samsung/util/AudioClip",
        "<init>",
        "(I[BII)V",
        Some(clip),
        &[
            JavaValue::Int(3),
            JavaValue::Object(Some(midi_hdr)),
            JavaValue::Int(0),
            JavaValue::Int(14),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    NativeBridge::dispatch(
        "com/samsung/util/AudioClip",
        "play",
        "(II)V",
        Some(clip),
        &[JavaValue::Int(1), JavaValue::Int(5)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    assert!(context.audio_api_invoked);
    assert!(context.players.contains_key(&clip));

    let lcd = NativeBridge::dispatch(
        "com/samsung/util/LCDLight",
        "isSupported",
        "()Z",
        None,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(lcd, 1);

    let nokia_snd = heap.alloc_instance("com/nokia/mid/sound/Sound");
    NativeBridge::dispatch(
        "com/nokia/mid/sound/Sound",
        "setSoundListener",
        "(Lcom/nokia/mid/sound/SoundListener;)V",
        Some(nokia_snd),
        &[JavaValue::NULL],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    assert_eq!(context.unhandled_native_calls, 0);
}

#[test]
fn test_player_deallocate_transitions_prefetched_and_started_to_realized() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let (pid, player) = context.alloc_player("audio/midi", Vec::new());
    let player_obj = heap.alloc_instance("javax/microedition/media/Player");
    heap.set_field(player_obj, "playerId", JavaValue::Int(pid));
    context.players.insert(player_obj, player);

    let get_state = |heap: &mut Heap, cl: &mut ClassLoader, sched: &mut Scheduler, ctx: &mut VmContext| {
        NativeBridge::dispatch(
            "javax/microedition/media/Player",
            "getState",
            "()I",
            Some(player_obj),
            &[],
            heap,
            cl,
            sched,
            ctx,
            0,
        )
        .unwrap()
        .unwrap()
        .as_int()
        .unwrap()
    };

    assert_eq!(get_state(&mut heap, &mut cl, &mut scheduler, &mut context), 100);
    NativeBridge::dispatch("javax/microedition/media/Player", "prefetch", "()V", Some(player_obj), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    assert_eq!(get_state(&mut heap, &mut cl, &mut scheduler, &mut context), 300);

    // deallocate() from PREFETCHED (300) must transition to REALIZED (200)
    NativeBridge::dispatch("javax/microedition/media/Player", "deallocate", "()V", Some(player_obj), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    assert_eq!(get_state(&mut heap, &mut cl, &mut scheduler, &mut context), 200);

    // deallocate() from STARTED (400) must stop and transition to REALIZED (200)
    NativeBridge::dispatch("javax/microedition/media/Player", "start", "()V", Some(player_obj), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    assert_eq!(get_state(&mut heap, &mut cl, &mut scheduler, &mut context), 400);
    NativeBridge::dispatch("javax/microedition/media/Player", "deallocate", "()V", Some(player_obj), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    assert_eq!(get_state(&mut heap, &mut cl, &mut scheduler, &mut context), 200);

    // close() transitions to CLOSED (0)
    NativeBridge::dispatch("javax/microedition/media/Player", "close", "()V", Some(player_obj), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    assert_eq!(get_state(&mut heap, &mut cl, &mut scheduler, &mut context), 0);
}
