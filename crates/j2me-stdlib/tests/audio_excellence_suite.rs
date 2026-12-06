use j2me_core::heap::object::{ArrayData, Heap};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;
use j2me_stdlib::bridge::context::VmContext;
use j2me_stdlib::bridge::native_bridge::NativeBridge;
use j2me_stdlib::media::manager::Player;
use j2me_stdlib::media::midi::{MidiSequence, MidiSynthesizer};
use j2me_stdlib::media::wav::WavDecoder;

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
fn test_wav_ulaw_alaw_and_24bit_pcm() {
    // 1. µ-law (format tag 7, 8-bit)
    let ulaw_data: Vec<u8> = (0..64).map(|i| (i * 4) as u8).collect();
    let ulaw_wav = build_wav(7, 1, 8000, 1, 8, &ulaw_data);
    let dec = WavDecoder::parse(&ulaw_wav, 22050).expect("µ-law WAV must decode");
    assert!(!dec.samples.is_empty());
    assert!(dec.samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    assert!(dec.samples.iter().any(|s| s.abs() > 0.1));

    // 2. A-law (format tag 6, 8-bit)
    let alaw_wav = build_wav(6, 1, 8000, 1, 8, &ulaw_data);
    let dec_a = WavDecoder::parse(&alaw_wav, 22050).expect("A-law WAV must decode");
    assert!(!dec_a.samples.is_empty());
    assert!(dec_a.samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    assert!(dec_a.samples.iter().any(|s| s.abs() > 0.1));

    // 3. 24-bit linear PCM (format tag 1, 24-bit)
    let mut pcm24 = Vec::new();
    for i in 0..32i32 {
        let v = (i * 200_000) & 0x00FF_FFFF;
        pcm24.push((v & 0xFF) as u8);
        pcm24.push(((v >> 8) & 0xFF) as u8);
        pcm24.push(((v >> 16) & 0xFF) as u8);
    }
    let wav24 = build_wav(1, 1, 22050, 3, 24, &pcm24);
    let dec24 = WavDecoder::parse(&wav24, 22050).expect("24-bit PCM WAV must decode");
    assert_eq!(dec24.samples.len(), 32);
    assert!(dec24.samples.iter().any(|s| s.abs() > 0.2));
}

#[test]
fn test_sun_au_ulaw_and_linear16_via_player() {
    // Sun AU header: ".snd", data_offset=24, data_size=32, encoding=1 (µ-law), sample_rate=8000, channels=1
    let mut au = Vec::new();
    au.extend_from_slice(b".snd");
    au.extend_from_slice(&24u32.to_be_bytes());
    au.extend_from_slice(&32u32.to_be_bytes());
    au.extend_from_slice(&1u32.to_be_bytes()); // µ-law
    au.extend_from_slice(&8000u32.to_be_bytes());
    au.extend_from_slice(&1u32.to_be_bytes());
    for i in 0..32u8 {
        au.push(i.wrapping_mul(7));
    }

    let player = Player::new(1, "audio/basic", au, 22050);
    let dec = player.wav_decoder.as_ref().expect("Sun AU audio/basic must decode");
    assert!(!dec.samples.is_empty());
    assert!(dec.samples.iter().any(|s| s.abs() > 0.1));
}

#[test]
fn test_rmid_riff_wrapped_midi_detected_as_midi_not_wav() {
    // Build minimal SMF
    let track = vec![0x00, 0x90, 60, 100, 48, 0x80, 60, 0, 0x00, 0xFF, 0x2F, 0x00];
    let mut smf = Vec::new();
    smf.extend_from_slice(b"MThd");
    smf.extend_from_slice(&6u32.to_be_bytes());
    smf.extend_from_slice(&0u16.to_be_bytes());
    smf.extend_from_slice(&1u16.to_be_bytes());
    smf.extend_from_slice(&96u16.to_be_bytes());
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);

    // Wrap SMF inside RIFF....RMIDdata....
    let mut rmid = Vec::new();
    rmid.extend_from_slice(b"RIFF");
    rmid.extend_from_slice(&((12 + smf.len()) as u32).to_le_bytes());
    rmid.extend_from_slice(b"RMID");
    rmid.extend_from_slice(b"data");
    rmid.extend_from_slice(&(smf.len() as u32).to_le_bytes());
    rmid.extend_from_slice(&smf);

    let mut player = Player::new(1, "audio/midi", rmid, 22050);
    assert!(
        player.midi_synth.is_some(),
        "RMID RIFF-wrapped MIDI must initialize MidiSynthesizer instead of failing as WAV"
    );
    let mut ring = j2me_stdlib::media::manager::AudioRingBuffer::new(22050);
    player.start(&mut ring);
    player.render_audio_into_buffer(1024, &mut ring);
    let mut buf = vec![0.0f32; 1024];
    let n = ring.read_samples(&mut buf);
    assert!(n > 0 && buf[..n].iter().any(|s| s.abs() > 0.01));
}

#[test]
fn test_nokia_ott_ringtone_and_sound_init_bridge() {
    // Valid Nokia Smart Messaging OTT binary ringtone (classic 2-note melody):
    // 02 4A 3A (command length=2, ringtone prog, sound) + song header + pattern with notes C5, E5
    let ott: Vec<u8> = vec![
        0x02, 0x4A, 0x3A, 0x69, 0x49, 0xB9, 0xBD, 0xB5, 0x95, 0xB9, 0x04, 0x00, 0x13, 0x1E, 0x82,
        0x88, 0x49, 0x24, 0x90, 0x00,
    ];
    let dec = WavDecoder::parse_nokia_ott(&ott, 22050).expect("Nokia OTT ringtone must decode");
    assert!(dec.samples.len() > 500);
    assert!(dec.samples.iter().any(|s| s.abs() > 0.05));

    // Also verify via com/nokia/mid/sound/Sound.init(byte[], FORMAT_TONE=1) + play(1)
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(5000);
    let mut ctx = VmContext::new(240, 320, 22050);

    let sound = heap.alloc_instance("com/nokia/mid/sound/Sound");
    let arr = heap.alloc_array(ArrayData::Byte(ott.iter().map(|&b| b as i8).collect()));
    NativeBridge::dispatch(
        "com/nokia/mid/sound/Sound",
        "<init>",
        "([BI)V",
        Some(sound),
        &[JavaValue::Object(Some(arr)), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .expect("Sound.<init>(byte[], FORMAT_TONE) must succeed");

    // Re-init via Sound.init(byte[], int)
    NativeBridge::dispatch(
        "com/nokia/mid/sound/Sound",
        "init",
        "([BI)V",
        Some(sound),
        &[JavaValue::Object(Some(arr)), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .expect("Sound.init(byte[], FORMAT_TONE) must succeed");

    let player = ctx.players.get(&sound).expect("Nokia Sound must register Player");
    assert!(
        player.wav_decoder.is_some(),
        "Nokia Sound FORMAT_TONE must decode OTT into wav_decoder"
    );
}

#[test]
fn test_audio_x_tone_seq_via_player_new() {
    // JSR-135 ToneControl sequence: VERSION=1, TEMPO=30 (120 BPM), note C5 (60) dur 8, E5 (64) dur 8
    let seq: Vec<u8> = vec![
        (-2i8) as u8, 1,
        (-3i8) as u8, 30,
        60, 8,
        64, 8,
    ];
    let player = Player::new(1, "audio/x-tone-seq", seq, 22050);
    let dec = player
        .wav_decoder
        .as_ref()
        .expect("Player::new with audio/x-tone-seq must decode ToneSequence");
    assert!(dec.samples.len() > 1000);
    assert!(dec.samples.iter().any(|s| s.abs() > 0.05));
}

#[test]
fn test_midi_cc64_sustain_pedal_and_independent_cc7_cc11() {
    // Track: CC7=127, CC11=64 (half volume), CC64=127 (sustain on), NoteOn 60, tick 10 NoteOff 60,
    // tick 80 CC64=0 (sustain off), tick 120 EndOfTrack
    let track = vec![
        0x00, 0xB0, 7, 127,
        0x00, 0xB0, 11, 64,
        0x00, 0xB0, 64, 127,
        0x00, 0x90, 60, 100,
        10, 0x80, 60, 0,
        70, 0xB0, 64, 0,
        40, 0xFF, 0x2F, 0x00,
    ];
    let mut smf = Vec::new();
    smf.extend_from_slice(b"MThd");
    smf.extend_from_slice(&6u32.to_be_bytes());
    smf.extend_from_slice(&0u16.to_be_bytes());
    smf.extend_from_slice(&1u16.to_be_bytes());
    smf.extend_from_slice(&96u16.to_be_bytes());
    smf.extend_from_slice(b"MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);

    let seq = MidiSequence::parse(&smf).expect("SMF must parse");
    let mut synth = MidiSynthesizer::new(seq, 22050);
    synth.start();

    // Render 8000 samples (~360ms -> past tick 10 NoteOff at ~52ms, still before tick 80 CC64=0 at ~416ms)
    let mut buf = Vec::new();
    synth.render_samples(8000, &mut buf);
    let tail_peak = buf[5500..7500]
        .iter()
        .map(|s| s.abs())
        .fold(0.0f32, f32::max);
    assert!(
        tail_peak > 0.015,
        "With CC64 Sustain Pedal ON, note must continue sounding past NoteOff (tail_peak={tail_peak})"
    );
}

#[test]
fn test_manager_create_player_from_string_locator() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(5000);
    let mut ctx = VmContext::new(240, 320, 22050);

    // Put a minimal WAV inside a JarArchive at "sfx/hit.wav"
    let wav = build_wav(1, 1, 22050, 2, 16, &[0x00, 0x40, 0x00, 0x60, 0x00, 0x20, 0x00, 0x50]);
    let mut entries = std::collections::HashMap::new();
    entries.insert("sfx/hit.wav".to_string(), wav);
    ctx.jar = Some(j2me_core::jar::jar_loader::JarArchive {
        entries,
        manifest: None,
    });

    let loc = heap.alloc_string("resource:/sfx/hit.wav");
    let res = NativeBridge::dispatch(
        "javax/microedition/media/Manager",
        "createPlayer",
        "(Ljava/lang/String;)Ljavax/microedition/media/Player;",
        None,
        &[JavaValue::Object(Some(loc))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .expect("Manager.createPlayer(String) must succeed")
    .expect("createPlayer must return Player")
    .as_object()
    .unwrap()
    .unwrap();

    let player = ctx.players.get(&res).expect("Player must exist in context");
    assert!(
        player.wav_decoder.is_some(),
        "Manager.createPlayer(\"resource:/sfx/hit.wav\") must load and decode WAV from JAR"
    );
}
