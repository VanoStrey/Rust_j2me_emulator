use j2me_stdlib::J2meEmulator;
use std::path::Path;
use std::time::Instant;

fn fnv1a_fb(fb: &[u32]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &p in fb {
        h ^= p as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn bench_rom(path: &str, ticks: usize) {
    let p = Path::new(path);
    if !p.exists() {
        println!("SKIP missing: {}", path);
        return;
    }
    let bytes = std::fs::read(p).expect("read jar");
    let slug = p.file_stem().unwrap().to_string_lossy().to_string();

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.load_jar(&bytes).expect("load jar");
    emu.set_sound_enabled(true);
    emu.set_target_fps(30);
    emu.context.track_native_telemetry = std::env::var_os("J2ME_BENCH_TELEMETRY").is_some();

    // Send a couple of key presses mid-way so we exercise menu/gameplay code paths too
    let t0 = Instant::now();
    for i in 0..ticks {
        if i == 40 || i == 90 {
            emu.key_event(-5, true); // FIRE/OK
        } else if i == 43 || i == 93 {
            emu.key_event(-5, false);
        } else if i == 120 {
            emu.key_event(-1, true); // UP
        } else if i == 125 {
            emu.key_event(-1, false);
        }
        let _ = emu.tick(33.333);
        let mut drain = [0.0f32; 2048];
        while emu.read_audio_samples(&mut drain) > 0 {}
    }
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let total_insts: u64 = emu
        .scheduler
        .threads
        .iter()
        .map(|t| t.instructions_executed)
        .sum();
    let vm_ms = emu.context.vm_time_us as f64 / 1000.0;
    let sched_ms = emu.context.scheduler_time_us as f64 / 1000.0;
    let rast_ms = emu.context.rasterizer_time_us as f64 / 1000.0;
    let audio_ms = emu.context.audio_time_us as f64 / 1000.0;
    let fb_hash = fnv1a_fb(&emu.context.framebuffer);
    let mips = if wall_ms > 0.0 {
        (total_insts as f64) / (wall_ms * 1000.0)
    } else {
        0.0
    };

    println!(
        "{:<26} wall={:7.1}ms ({:5.2}ms/t) | vm={:6.1} rast={:5.1} audio={:5.1} sched={:4.1} other={:6.1} | {:5.2}M inst ({:5.1} MIPS) | nat={:7} | gc={:2} | hash=0x{:016x}",
        slug,
        wall_ms,
        wall_ms / ticks as f64,
        vm_ms,
        rast_ms,
        audio_ms,
        sched_ms,
        (wall_ms - vm_ms - rast_ms - audio_ms - sched_ms).max(0.0),
        total_insts as f64 / 1e6,
        mips,
        emu.context.native_calls_count,
        emu.gc_count,
        fb_hash
    );
    if emu.context.native_calls_count > 50_000 {
        println!(
            "  draw_img={} draw_reg={} paints={} fb_pub={}",
            emu.context.draw_image_count,
            emu.context.draw_region_count,
            emu.context.paint_calls_count,
            emu.context.fb_publishes_count
        );
        println!("  recent_native_calls: {:?}", emu.context.recent_native_calls);
    }
}

#[test]
#[ignore]
fn bench_catalog_baseline() {
    let roms_root = std::env::var("J2ME_ROMS_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../j2me_market/roms")
        });
    let rel_roms = [
        "raw/god_of_war.jar",
        "Games/GodOfWarBetrayal-240.jar",
        "Games/Bounce-v1.13.jar",
        "Games/CastlevaniaDoS-240.jar",
        "Games/DoomRPG.jar",
        "Games/Asphalt6_240x320.jar",
        "Games/Asphalt3_3D.jar",
    ];
    println!(
        "size_of::<Instruction>() = {} bytes, size_of::<JavaValue>() = {} bytes",
        std::mem::size_of::<j2me_core::vm::instruction::Instruction>(),
        std::mem::size_of::<j2me_core::heap::value::JavaValue>(),
    );
    for rel in rel_roms {
        let full = roms_root.join(rel);
        bench_rom(&full.to_string_lossy(), 150);
    }
    if let Ok(extra) = std::env::var("J2ME_EXTRA_ROMS") {
        for r in extra.split(':').filter(|s| !s.is_empty()) {
            bench_rom(r, 150);
        }
    }
}
