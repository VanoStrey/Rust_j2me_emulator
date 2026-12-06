use j2me_stdlib::bridge::context::hash_framebuffer;
use j2me_stdlib::emulator::{DeviceProfile, J2meEmulator};

#[test]
fn test_device_profile_dimensions_and_platform_strings() {
    assert_eq!(DeviceProfile::from_id(0), DeviceProfile::Generic240x320);
    assert_eq!(DeviceProfile::from_id(1).dimensions(), (128, 160));
    assert_eq!(DeviceProfile::from_id(2).dimensions(), (176, 208));
    assert_eq!(DeviceProfile::from_id(3).dimensions(), (240, 320));
    assert_eq!(DeviceProfile::from_id(4).dimensions(), (240, 320));
    assert_eq!(DeviceProfile::from_id(5).dimensions(), (176, 220));
    assert!(DeviceProfile::NokiaN95_240x320.platform_name().contains("Nokia"));
    assert!(DeviceProfile::SonyEricssonJP8_240x320
        .platform_name()
        .contains("SonyEricsson"));

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.set_device_profile(DeviceProfile::SonyEricssonJP8_240x320);
    assert_eq!(emu.device_profile, DeviceProfile::SonyEricssonJP8_240x320);
}

#[test]
fn test_rewind_ring_buffer_deterministic_10s_state_hash() {
    let jar_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("web/bounce_tales.jar");
    let jar_bytes = std::fs::read(&jar_path).expect("web/bounce_tales.jar must exist");

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.load_jar_with_filename(&jar_bytes, Some("bounce_tales.jar"))
        .expect("bounce_tales.jar must load");
    emu.enable_rewind(true);

    // Run 300 ticks (10 seconds at 30 FPS) and record framebuffer hashes at keyframe boundaries (every 15 ticks)
    let mut recorded_hashes = std::collections::HashMap::new();
    for _ in 0..300 {
        emu.tick(33.333);
        let tc = emu.context.tick_count;
        if tc.is_multiple_of(15) {
            recorded_hashes.insert(tc, hash_framebuffer(&emu.context.framebuffer));
        }
    }

    assert_eq!(emu.context.tick_count, 300);
    assert!(
        emu.rewind_available_ticks() >= 250,
        "10s rewind ring buffer must retain at least 250 ticks, got {}",
        emu.rewind_available_ticks()
    );

    // Rewind 150 ticks (5 seconds back) -> target tick 150
    let rewound_tick = emu.rewind_ticks(150).expect("rewind_ticks(150) must succeed");
    assert_eq!(rewound_tick, 150);
    assert_eq!(emu.context.tick_count, 150);

    let expected_hash = *recorded_hashes
        .get(&150)
        .expect("tick 150 keyframe hash must have been recorded");
    let actual_hash = hash_framebuffer(&emu.context.framebuffer);
    assert_eq!(
        actual_hash, expected_hash,
        "Rewound framebuffer hash at tick 150 must match original keyframe bit-for-bit"
    );

    // Rewind again to tick 60
    let rewound_tick_2 = emu.rewind_ticks(90).expect("second rewind must succeed");
    assert_eq!(rewound_tick_2, 60);
    assert_eq!(
        hash_framebuffer(&emu.context.framebuffer),
        *recorded_hashes.get(&60).unwrap()
    );
}
