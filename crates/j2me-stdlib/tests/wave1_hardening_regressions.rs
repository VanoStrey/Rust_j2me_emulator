//! Wave 1 Hardening Regression Suite.
//!
//! Verifies core correctness, security, and GC invariants introduced across Wave 1:
//! 1. `Thread.<init>(String)` + `start()` spawns the `Thread` subclass `run()` (never treats name `String` as `Runnable`).
//! 2. `Math.abs(i32::MIN)` and `Math.abs(i64::MIN)` wrap per CLDC/JLS without panicking.
//! 3. `StringBuffer` / `StringBuilder` immutability after slow-path `toString()`.
//! 4. `CustomItem.repaint()` (including subclasses) triggers `context.repaint_requested`.
//! 5. `Player.getControl("VideoControl") == null` and `Player.getMediaTime()` returns microseconds (µs).
//! 6. PNG / WAV / MIDI / J2SS / JAR OOM & zip-bomb payloads are rejected cleanly without panic or OOM.
//! 7. M3G `Node.setOrientation()` preserves prior `Node.setScale()` and `Node.setTranslation()`.
//! 8. GC collects `World` when holding only a single child `Node`, and collects objects overwritten via `PutStatic`.

use j2me_core::classfile::attributes::{AttributeInfo, CodeAttribute};
use j2me_core::classfile::class_file::{ClassFile, FieldInfo, MethodInfo, ACC_PUBLIC, ACC_STATIC};
use j2me_core::classfile::constant_pool::{ConstantPool, ConstantPoolEntry};
use j2me_core::heap::object::{ArrayData, Heap, ObjectData};
use j2me_core::heap::value::JavaValue;
use j2me_core::jar::jar_loader::{JarArchive, MAX_JAR_ENTRIES, MAX_JAR_ENTRY_BYTES};
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;
use j2me_core::vm::frame::Frame;
use j2me_core::vm::instruction::Instruction;
use j2me_core::vm::interpreter::Interpreter;
use j2me_stdlib::bridge::context::VmContext;
use j2me_stdlib::bridge::native_bridge::NativeBridge;
use j2me_stdlib::media::manager::{AudioRingBuffer, Player};
use j2me_stdlib::media::midi::MidiSequence;
use j2me_stdlib::media::wav::WavDecoder;
use j2me_stdlib::midp::lcdui::image::Image;
use j2me_stdlib::J2meEmulator;
use std::collections::HashMap;
use std::sync::Arc;

fn make_class_with_methods(
    name: &str,
    super_name: Option<&str>,
    fields: &[(&str, &str, u16)],
    methods: Vec<MethodInfo>,
) -> ClassFile {
    ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: ConstantPool {
            entries: vec![ConstantPoolEntry::Empty],
        },
        access_flags: ACC_PUBLIC,
        this_class: name.to_string(),
        super_class: super_name.map(|s| s.to_string()),
        interfaces: vec![],
        fields: fields
            .iter()
            .map(|(n, d, flags)| FieldInfo {
                access_flags: *flags,
                name: (*n).to_string(),
                descriptor: (*d).to_string(),
                attributes: vec![],
            })
            .collect(),
        methods,
        attributes: vec![],
    }
}

fn make_minimal_wav(sample_rate: u32, num_samples: usize) -> Vec<u8> {
    let data_bytes = (num_samples * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..num_samples {
        let s = (((i as f32) * 0.05).sin() * 16000.0) as i16;
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

fn make_raw_png(width: u32, height: u32, idat_payload: &[u8]) -> Vec<u8> {
    fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        out.extend_from_slice(&0u32.to_be_bytes()); // CRC (non-strict decoder skips CRC)
    }
    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", idat_payload);
    push_chunk(&mut png, b"IEND", &[]);
    png
}

fn build_single_entry_zip(name: &str, method: u16, comp_data: &[u8], uncomp_len: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let local_offset = out.len() as u32;
    let name_bytes = name.as_bytes();

    // Local file header
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes()); // version needed
    out.extend_from_slice(&0u16.to_le_bytes()); // flags
    out.extend_from_slice(&method.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0u16.to_le_bytes()); // mod date
    out.extend_from_slice(&0u32.to_le_bytes()); // crc32
    out.extend_from_slice(&(comp_data.len() as u32).to_le_bytes());
    out.extend_from_slice(&uncomp_len.to_le_bytes());
    out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(name_bytes);
    out.extend_from_slice(comp_data);

    let cd_offset = out.len() as u32;
    // Central directory entry
    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&method.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(comp_data.len() as u32).to_le_bytes());
    out.extend_from_slice(&uncomp_len.to_le_bytes());
    out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&local_offset.to_le_bytes());
    out.extend_from_slice(name_bytes);

    let cd_size = (out.len() as u32) - cd_offset;
    // End of central directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn test_w1_thread_init_string_and_start_runs_subclass() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Define a Thread subclass with a trivial `run()V` (`return` = 0xB1)
    let run_method = MethodInfo {
        access_flags: ACC_PUBLIC,
        name: "run".to_string(),
        descriptor: "()V".to_string(),
        attributes: vec![AttributeInfo::Code(CodeAttribute {
            max_stack: 1,
            max_locals: 1,
            code: vec![0xB1],
            exception_table: vec![],
            attributes: vec![],
        })],
    };
    cl.define_class(make_class_with_methods(
        "com/test/NamedWorker",
        Some("java/lang/Thread"),
        &[],
        vec![run_method],
    ));

    let worker_obj = heap.alloc_instance("com/test/NamedWorker");
    let name_str = heap.alloc_string("Worker-Alpha");

    let init_res = NativeBridge::dispatch(
        "java/lang/Thread",
        "<init>",
        "(Ljava/lang/String;)V",
        Some(worker_obj),
        &[JavaValue::Object(Some(name_str))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(init_res.is_ok(), "Thread.<init>(String) must succeed");

    // Name String must NOT be stored as the Runnable `target`
    let target_field = heap.get_field(worker_obj, "target");
    assert_ne!(
        target_field,
        JavaValue::Object(Some(name_str)),
        "Thread.<init>(String) must not bind the String name as Runnable target"
    );

    let before_threads = scheduler.threads.len();
    let start_res = NativeBridge::dispatch(
        "com/test/NamedWorker",
        "start",
        "()V",
        Some(worker_obj),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(start_res.is_ok(), "NamedWorker.start() must succeed");
    assert_eq!(
        scheduler.threads.len(),
        before_threads + 1,
        "start() must spawn a new green thread running NamedWorker.run()"
    );
    let spawned = scheduler.threads.last().expect("spawned thread");
    let top_frame = spawned.call_stack.first().expect("run frame");
    assert_eq!(top_frame.class_name, "com/test/NamedWorker");
    assert_eq!(top_frame.method_name, "run");
}

#[test]
fn test_w1_math_abs_min_value_no_panic() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let res_i = NativeBridge::dispatch(
        "java/lang/Math",
        "abs",
        "(I)I",
        None,
        &[JavaValue::Int(i32::MIN)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Math.abs(Integer.MIN_VALUE) must not panic or error");
    assert_eq!(res_i, Some(JavaValue::Int(i32::MIN)));

    let res_l = NativeBridge::dispatch(
        "java/lang/Math",
        "abs",
        "(J)J",
        None,
        &[JavaValue::Long(i64::MIN)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Math.abs(Long.MIN_VALUE) must not panic or error");
    assert_eq!(res_l, Some(JavaValue::Long(i64::MIN)));
}

#[test]
fn test_w1_string_buffer_immutability_after_slow_path_to_string() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    for cls in ["java/lang/StringBuilder", "java/lang/StringBuffer"] {
        let sb = heap.alloc_instance(cls);
        let init_str = heap.alloc_string("Hello");
        NativeBridge::dispatch(
            cls,
            "<init>",
            "(Ljava/lang/String;)V",
            Some(sb),
            &[JavaValue::Object(Some(init_str))],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .expect("init");

        let s1_id = NativeBridge::dispatch(
            cls,
            "toString",
            "()Ljava/lang/String;",
            Some(sb),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .expect("toString 1")
        .and_then(|v| v.as_object().ok().flatten())
        .expect("String ObjectId");
        assert_eq!(heap.get_string_utf8(s1_id).as_deref(), Some("Hello"));

        // Mutate the buffer after `toString()`
        let suffix = heap.alloc_string(" World");
        NativeBridge::dispatch(
            cls,
            "append",
            "(Ljava/lang/String;)Ljava/lang/StringBuffer;",
            Some(sb),
            &[JavaValue::Object(Some(suffix))],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .expect("append");

        // Previously returned String MUST remain completely immutable
        assert_eq!(
            heap.get_string_utf8(s1_id).as_deref(),
            Some("Hello"),
            "{cls}.toString() returned a String that was mutated by subsequent append()!"
        );

        let s2_id = NativeBridge::dispatch(
            cls,
            "toString",
            "()Ljava/lang/String;",
            Some(sb),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .expect("toString 2")
        .and_then(|v| v.as_object().ok().flatten())
        .expect("String ObjectId 2");
        assert_eq!(heap.get_string_utf8(s2_id).as_deref(), Some("Hello World"));
    }
}

#[test]
fn test_w1_custom_item_repaint_triggers_repaint_requested() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    cl.define_class(make_class_with_methods(
        "com/test/HudCustomItem",
        Some("javax/microedition/lcdui/CustomItem"),
        &[],
        vec![],
    ));

    // 1. Direct CustomItem.repaint()
    let ci = heap.alloc_instance("javax/microedition/lcdui/CustomItem");
    context.repaint_requested = false;
    NativeBridge::dispatch(
        "javax/microedition/lcdui/CustomItem",
        "repaint",
        "()V",
        Some(ci),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("CustomItem.repaint() must succeed");
    assert!(
        context.repaint_requested,
        "CustomItem.repaint() must set context.repaint_requested"
    );

    // 2. Subclass CustomItem.repaint(x, y, w, h)
    let sub = heap.alloc_instance("com/test/HudCustomItem");
    context.repaint_requested = false;
    NativeBridge::dispatch(
        "com/test/HudCustomItem",
        "repaint",
        "(IIII)V",
        Some(sub),
        &[
            JavaValue::Int(0),
            JavaValue::Int(0),
            JavaValue::Int(64),
            JavaValue::Int(24),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Subclass CustomItem.repaint(IIII)V must succeed");
    assert!(
        context.repaint_requested,
        "Subclass CustomItem.repaint(IIII)V must set context.repaint_requested"
    );
}

#[test]
fn test_w1_player_video_control_is_null_and_media_time_in_microseconds() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 200 ms of 44100 Hz PCM audio
    let wav_bytes = make_minimal_wav(44100, 8820);
    let p_id = heap.alloc_instance("javax/microedition/media/Player");
    let mut player = Player::new(1, "audio/x-wav", wav_bytes, 44100);
    let mut ring = AudioRingBuffer::new(44100);
    player.start(&mut ring);
    // Advance exactly 100 ms (4410 samples @ 44100 Hz)
    player.render_audio_into_buffer(4410, &mut ring);
    context.players.insert(p_id, player);

    // 1. Player.getControl("VideoControl") must return null on an audio player
    let video_str = heap.alloc_string("VideoControl");
    let vc_res = NativeBridge::dispatch(
        "javax/microedition/media/Player",
        "getControl",
        "(Ljava/lang/String;)Ljavax/microedition/media/Control;",
        Some(p_id),
        &[JavaValue::Object(Some(video_str))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("getControl(VideoControl) must succeed");
    assert_eq!(
        vc_res,
        Some(JavaValue::NULL),
        "Audio Player.getControl(\"VideoControl\") must return null (not VolumeControl)"
    );

    // 2. Player.getMediaTime() must return microseconds (~100_000 µs for 100 ms), per JSR-135
    let mt_res = NativeBridge::dispatch(
        "javax/microedition/media/Player",
        "getMediaTime",
        "()J",
        Some(p_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("getMediaTime() must succeed");
    let media_time_us = match mt_res {
        Some(JavaValue::Long(us)) => us,
        other => panic!("Expected Long media time in microseconds, got {other:?}"),
    };
    assert!(
        (95_000..=105_000).contains(&media_time_us),
        "Player.getMediaTime() must be in microseconds (~100_000 µs for 100 ms), got {media_time_us}"
    );
}

#[test]
fn test_w1_adversarial_oom_and_zip_bombs_rejected_cleanly() {
    // 1. PNG oversized dimensions (5000x5000) & IDAT zip bomb (> 64 MiB)
    let huge_png = make_raw_png(5000, 5000, &[]);
    assert!(
        Image::from_bytes(&huge_png).is_err(),
        "Oversized 5000x5000 PNG must be rejected cleanly"
    );

    let mut bomb_png_raw = vec![0u8; 65 * 1024 * 1024];
    bomb_png_raw[0] = 0; // filter byte
    let bomb_idat = miniz_oxide::deflate::compress_to_vec_zlib(&bomb_png_raw, 1);
    drop(bomb_png_raw);
    let bomb_png = make_raw_png(1, 1, &bomb_idat);
    assert!(
        Image::from_bytes(&bomb_png).is_err(),
        "PNG IDAT zip-bomb (>64 MiB) must be rejected cleanly"
    );

    // 2. WAV adversarial chunk_size = u32::MAX / tiny sample_rate OOM attempt
    let mut bad_wav = Vec::new();
    bad_wav.extend_from_slice(b"RIFF");
    bad_wav.extend_from_slice(&u32::MAX.to_le_bytes());
    bad_wav.extend_from_slice(b"WAVE");
    bad_wav.extend_from_slice(b"fmt ");
    bad_wav.extend_from_slice(&16u32.to_le_bytes());
    bad_wav.extend_from_slice(&1u16.to_le_bytes());
    bad_wav.extend_from_slice(&1u16.to_le_bytes());
    bad_wav.extend_from_slice(&1u32.to_le_bytes()); // adversarial 1 Hz sample rate
    bad_wav.extend_from_slice(&2u32.to_le_bytes());
    bad_wav.extend_from_slice(&2u16.to_le_bytes());
    bad_wav.extend_from_slice(&16u16.to_le_bytes());
    bad_wav.extend_from_slice(b"data");
    bad_wav.extend_from_slice(&u32::MAX.to_le_bytes()); // adversarial 4 GiB claim
    bad_wav.extend_from_slice(&[0u8; 32]);
    match WavDecoder::parse(&bad_wav, 44100) {
        Err(_) => {} // rejected cleanly
        Ok(decoded) => assert!(
            decoded.samples.len() <= 44_100 * 60,
            "WAV decoder must cap decoded samples (got {})",
            decoded.samples.len()
        ),
    }

    let mut nodata_wav = b"RIFF\x20\x00\x00\x00WAVEfmt \xFF\xFF\xFF\xFF".to_vec();
    nodata_wav.extend_from_slice(&[0u8; 20]);
    assert!(
        WavDecoder::parse(&nodata_wav, 44100).is_err(),
        "WAV with overflowing fmt chunk and no data chunk must fail cleanly"
    );

    // 3. MIDI adversarial huge header_len / track_len / num_tracks = u16::MAX
    let mut bad_midi = Vec::new();
    bad_midi.extend_from_slice(b"MThd");
    bad_midi.extend_from_slice(&6u32.to_be_bytes());
    bad_midi.extend_from_slice(&1u16.to_be_bytes());
    bad_midi.extend_from_slice(&u16::MAX.to_be_bytes()); // 65535 tracks claimed
    bad_midi.extend_from_slice(&96u16.to_be_bytes());
    bad_midi.extend_from_slice(b"MTrk");
    bad_midi.extend_from_slice(&u32::MAX.to_be_bytes()); // 4 GiB track claimed
    bad_midi.extend_from_slice(&[0x00, 0xFF, 0x01, 0xFF, 0xFF, 0xFF, 0x7F]); // huge VLQ meta
    match MidiSequence::parse(&bad_midi) {
        Err(_) => {}
        Ok(seq) => assert!(seq.events.len() < 1024, "Adversarial MIDI must remain bounded"),
    }
    assert!(
        MidiSequence::parse(b"NOT_A_MIDI_FILE_HEADER").is_err(),
        "Invalid MIDI magic must return Err"
    );

    // 4. J2SS SaveState oversized uncompressed header (512 MiB > 128 MiB limit)
    let mut emu = J2meEmulator::new(240, 320, 44100);
    let mut huge_j2ss = Vec::new();
    huge_j2ss.extend_from_slice(b"J2SS");
    huge_j2ss.extend_from_slice(&(512u32 * 1024 * 1024).to_le_bytes());
    huge_j2ss.extend_from_slice(&[0u8; 16]);
    assert!(
        emu.import_savestate(&huge_j2ss).is_err(),
        "J2SS claiming >128 MiB uncompressed payload must be rejected cleanly"
    );

    // 5. JAR deflate zip-bomb (> MAX_JAR_ENTRY_BYTES) and > MAX_JAR_ENTRIES EOCD
    let raw_bomb = vec![0u8; MAX_JAR_ENTRY_BYTES + 4096];
    let comp_bomb = miniz_oxide::deflate::compress_to_vec(&raw_bomb, 1);
    drop(raw_bomb);
    let bomb_jar = build_single_entry_zip("bomb.bin", 8, &comp_bomb, (MAX_JAR_ENTRY_BYTES + 4096) as u32);
    assert!(
        JarArchive::parse(&bomb_jar).is_err(),
        "JAR deflate zip-bomb exceeding MAX_JAR_ENTRY_BYTES must be rejected cleanly"
    );

    let mut huge_eocd = Vec::new();
    huge_eocd.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    huge_eocd.extend_from_slice(&0u16.to_le_bytes());
    huge_eocd.extend_from_slice(&0u16.to_le_bytes());
    huge_eocd.extend_from_slice(&((MAX_JAR_ENTRIES + 1) as u16).to_le_bytes());
    huge_eocd.extend_from_slice(&((MAX_JAR_ENTRIES + 1) as u16).to_le_bytes());
    huge_eocd.extend_from_slice(&0u32.to_le_bytes());
    huge_eocd.extend_from_slice(&0u32.to_le_bytes());
    huge_eocd.extend_from_slice(&0u16.to_le_bytes());
    assert!(
        JarArchive::parse(&huge_eocd).is_err(),
        "JAR claiming > MAX_JAR_ENTRIES must be rejected cleanly"
    );
}

#[test]
fn test_w1_m3g_set_orientation_preserves_set_scale() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let node = heap.alloc_instance("javax/microedition/m3g/Group");

    // Set translation, scale, then orientation (per JSR-184, these are independent TRS components!)
    NativeBridge::dispatch(
        "javax/microedition/m3g/Node",
        "setTranslation",
        "(FFF)V",
        Some(node),
        &[
            JavaValue::Float(10.0),
            JavaValue::Float(20.0),
            JavaValue::Float(30.0),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("setTranslation");

    NativeBridge::dispatch(
        "javax/microedition/m3g/Node",
        "setScale",
        "(FFF)V",
        Some(node),
        &[
            JavaValue::Float(2.0),
            JavaValue::Float(3.0),
            JavaValue::Float(4.0),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("setScale");

    NativeBridge::dispatch(
        "javax/microedition/m3g/Node",
        "setOrientation",
        "(FFFF)V",
        Some(node),
        &[
            JavaValue::Float(90.0),
            JavaValue::Float(0.0),
            JavaValue::Float(1.0),
            JavaValue::Float(0.0),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("setOrientation");

    let scale_arr = heap.alloc_array(ArrayData::Float(vec![0.0; 3]));
    NativeBridge::dispatch(
        "javax/microedition/m3g/Node",
        "getScale",
        "([F)V",
        Some(node),
        &[JavaValue::Object(Some(scale_arr))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("getScale");

    let trans_arr = heap.alloc_array(ArrayData::Float(vec![0.0; 3]));
    NativeBridge::dispatch(
        "javax/microedition/m3g/Node",
        "getTranslation",
        "([F)V",
        Some(node),
        &[JavaValue::Object(Some(trans_arr))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("getTranslation");

    if let Some(ObjectData::Array(ArrayData::Float(ref s))) = heap.get(scale_arr) {
        assert!(
            (s[0] - 2.0).abs() < 1e-3 && (s[1] - 3.0).abs() < 1e-3 && (s[2] - 4.0).abs() < 1e-3,
            "setOrientation() must NOT erase setScale(2,3,4), got {:?}",
            s
        );
    } else {
        panic!("scale_arr missing");
    }

    if let Some(ObjectData::Array(ArrayData::Float(ref t))) = heap.get(trans_arr) {
        assert!(
            (t[0] - 10.0).abs() < 1e-3 && (t[1] - 20.0).abs() < 1e-3 && (t[2] - 30.0).abs() < 1e-3,
            "setOrientation() must preserve setTranslation(10,20,30), got {:?}",
            t
        );
    } else {
        panic!("trans_arr missing");
    }
}

#[test]
fn test_w1_gc_frees_world_when_holding_single_node_and_overwritten_putstatic() {
    // Part A: Holding a single child Node must NOT keep an unreachable parent M3G World alive
    let mut emu = J2meEmulator::new(240, 320, 44100);
    let world = emu.heap.alloc_instance("javax/microedition/m3g/World");
    let kept_node = emu.heap.alloc_instance("javax/microedition/m3g/Group");
    let sibling_node = emu.heap.alloc_instance("javax/microedition/m3g/Group");

    NativeBridge::dispatch(
        "javax/microedition/m3g/Group",
        "addChild",
        "(Ljavax/microedition/m3g/Node;)V",
        Some(world),
        &[JavaValue::Object(Some(kept_node))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("addChild kept_node");

    NativeBridge::dispatch(
        "javax/microedition/m3g/Group",
        "addChild",
        "(Ljavax/microedition/m3g/Node;)V",
        Some(world),
        &[JavaValue::Object(Some(sibling_node))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("addChild sibling_node");

    // Root ONLY `kept_node`; `world` and `sibling_node` are unreachable
    emu.midlet_obj = Some(kept_node);
    emu.force_gc();

    assert!(
        emu.heap.get(kept_node).is_some(),
        "Rooted child Node must survive GC"
    );
    assert!(
        emu.heap.get(world).is_none(),
        "Unreachable M3G World must be freed by GC even when a single child Node is still rooted"
    );
    assert!(
        emu.heap.get(sibling_node).is_none(),
        "Unreachable sibling Node inside unreachable World must also be freed by GC"
    );

    // Part B: Overwriting a static reference via `PutStatic` allows GC to reclaim the old object
    emu.class_loader.define_class(make_class_with_methods(
        "com/test/StaticHolder",
        Some("java/lang/Object"),
        &[("refObj", "Ljava/lang/Object;", ACC_PUBLIC | ACC_STATIC)],
        vec![],
    ));
    emu.class_loader
        .initialized_classes
        .insert("com/test/StaticHolder".to_string());

    let obj1 = emu.heap.alloc_instance("java/lang/Object");
    let obj2 = emu.heap.alloc_instance("java/lang/Object");

    // PutStatic(obj1)
    let code1 = Arc::new(vec![
        Instruction::ALoad(0),
        Instruction::PutStatic {
            class_name: "com/test/StaticHolder".to_string(),
            field_name: "refObj".to_string(),
            descriptor: "Ljava/lang/Object;".to_string(),
        },
        Instruction::Return,
    ]);
    let mut frame1 = Frame::new(
        "Main".to_string(),
        "store1".to_string(),
        "()V".to_string(),
        code1,
        1,
        2,
        vec![],
        Arc::new(HashMap::new()),
    );
    frame1.set_local(0, JavaValue::Object(Some(obj1)));
    emu.scheduler.spawn("putstatic-1", frame1, None);
    let _ = Interpreter::step_slice(
        &mut emu.scheduler.threads[0],
        &mut emu.class_loader,
        &mut emu.heap,
        10,
    );
    emu.scheduler.threads.clear();

    // Also root obj2 temporarily via midlet_obj so obj2 survives GC #1 while checking obj1
    emu.midlet_obj = Some(obj2);
    emu.force_gc();
    assert!(
        emu.heap.get(obj1).is_some(),
        "obj1 referenced by StaticHolder.refObj must stay alive"
    );

    // Overwrite static field via PutStatic(obj2)
    let code2 = Arc::new(vec![
        Instruction::ALoad(0),
        Instruction::PutStatic {
            class_name: "com/test/StaticHolder".to_string(),
            field_name: "refObj".to_string(),
            descriptor: "Ljava/lang/Object;".to_string(),
        },
        Instruction::Return,
    ]);
    let mut frame2 = Frame::new(
        "Main".to_string(),
        "store2".to_string(),
        "()V".to_string(),
        code2,
        1,
        2,
        vec![],
        Arc::new(HashMap::new()),
    );
    frame2.set_local(0, JavaValue::Object(Some(obj2)));
    emu.scheduler.spawn("putstatic-2", frame2, None);
    let _ = Interpreter::step_slice(
        &mut emu.scheduler.threads[0],
        &mut emu.class_loader,
        &mut emu.heap,
        10,
    );
    emu.scheduler.threads.clear();
    emu.midlet_obj = None;

    emu.force_gc();
    assert!(
        emu.heap.get(obj1).is_none(),
        "obj1 overwritten via PutStatic must be collected by GC"
    );
    assert!(
        emu.heap.get(obj2).is_some(),
        "obj2 newly stored via PutStatic must stay alive across GC"
    );
}
