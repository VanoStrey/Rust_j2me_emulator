use j2me_stdlib::bridge::context::{RuntimeObservabilityReport, TestVerdict};
use j2me_stdlib::midp::lcdui::image::Image;
use j2me_stdlib::J2meEmulator;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn default_tick_step() -> f64 {
    16.66667
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioResolution {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioInputEvent {
    pub tick: usize,
    pub key: i32,
    pub action: String, // "press", "release", "down", "up"
    #[serde(default)]
    pub free_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DifferentialScenario {
    pub schema_version: String,
    pub game_id: String,
    pub jar_file: String,
    #[serde(default)]
    pub jar_sha256: Option<String>,
    pub resolution: ScenarioResolution,
    pub scenario_type: String,
    pub description: String,
    pub total_ticks: usize,
    #[serde(default = "default_tick_step")]
    pub tick_step_ms: f64,
    #[serde(default)]
    pub inputs: Vec<ScenarioInputEvent>,
    #[serde(default)]
    pub snapshot_ticks: Vec<usize>,
    #[serde(default)]
    pub expected_behavior: Option<String>,
    #[serde(default)]
    pub expected_checkpoints: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioSnapshotMeta {
    pub tick: usize,
    pub png_file: String,
    pub raw_file: String,
    pub raw_sha256: String,
    pub width: u32,
    pub height: u32,
    pub non_black_pixels: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioExecutionReport {
    pub game_id: String,
    pub scenario_type: String,
    pub scenario_file: String,
    pub jar_file: String,
    pub jar_sha256: String,
    pub resolution: ScenarioResolution,
    pub total_ticks_executed: usize,
    pub wall_time_ms: f64,
    pub ticks_per_sec: f64,
    pub instructions_executed: u64,
    pub snapshots: Vec<ScenarioSnapshotMeta>,
    pub criteria_report: RuntimeObservabilityReport,
    pub peak_heap_objects: usize,
    pub final_heap_objects: usize,
    pub gc_count: usize,
    pub verdict: String,
    pub passed: bool,
}

pub use crate::util::sha256_hex as sha256_bytes;

fn resolve_jar_path(jar_file: &str) -> Option<PathBuf> {
    let candidates = [
        PathBuf::from(jar_file),
        PathBuf::from("web").join(jar_file),
        PathBuf::from("../web").join(jar_file),
        PathBuf::from("../../web").join(jar_file),
    ];
    for p in &candidates {
        if p.is_file() {
            return Some(p.clone());
        }
    }
    None
}

pub fn run_scenario(
    scenario_path: &str,
    out_dir_override: Option<&str>,
    strict_mode: bool,
) -> Result<ScenarioExecutionReport, String> {
    let content = fs::read_to_string(scenario_path)
        .map_err(|e| format!("Failed to read scenario file '{}': {}", scenario_path, e))?;
    let scenario: DifferentialScenario = serde_json::from_str(&content)
        .map_err(|e| format!("Failed to parse JSON scenario '{}': {}", scenario_path, e))?;

    let jar_path = resolve_jar_path(&scenario.jar_file).ok_or_else(|| {
        format!(
            "JAR file '{}' referenced in scenario not found in workspace",
            scenario.jar_file
        )
    })?;

    let jar_bytes = fs::read(&jar_path)
        .map_err(|e| format!("Failed to read JAR '{}': {}", jar_path.display(), e))?;
    let actual_sha = sha256_bytes(&jar_bytes);
    if let Some(ref exp_sha) = scenario.jar_sha256 {
        if !exp_sha.eq_ignore_ascii_case(&actual_sha) {
            return Err(format!(
                "SHA-256 mismatch for '{}': expected {}, got {}",
                jar_path.display(),
                exp_sha,
                actual_sha
            ));
        }
    }

    let scenario_stem = Path::new(scenario_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("scenario");

    let out_dir = if let Some(base) = out_dir_override {
        PathBuf::from(base)
            .join(&scenario.game_id)
            .join(scenario_stem)
    } else {
        PathBuf::from("tests/results")
            .join(&scenario.game_id)
            .join(scenario_stem)
    };
    fs::create_dir_all(&out_dir).map_err(|e| {
        format!(
            "Failed to create output dir '{}': {}",
            out_dir.display(),
            e
        )
    })?;

    let mut emu = J2meEmulator::new(
        scenario.resolution.width,
        scenario.resolution.height,
        44100,
    );
    emu.set_strict_mode(strict_mode);

    emu.load_jar(&jar_bytes)
        .map_err(|e| format!("Failed to load JAR in emulator: {}", e))?;

    // Pre-organize input events by tick
    let mut input_map: HashMap<usize, Vec<(i32, bool)>> = HashMap::new();
    for ev in &scenario.inputs {
        let is_down = ev.action.starts_with('p')
            || ev.action.contains("down")
            || ev.action.contains("press")
            || ev.action == "1";
        input_map.entry(ev.tick).or_default().push((ev.key, is_down));
    }

    let mut snapshots = Vec::new();
    let mut peak_heap_objects = 0;

    let t0 = Instant::now();
    for tick in 1..=scenario.total_ticks {
        // Dispatch scheduled inputs
        if let Some(events) = input_map.get(&tick) {
            for &(key, pressed) in events {
                emu.key_event(key, pressed);
            }
        }

        emu.tick(scenario.tick_step_ms);

        let live_objs = emu.heap.live_objects();
        if live_objs > peak_heap_objects {
            peak_heap_objects = live_objs;
        }

        if scenario.snapshot_ticks.contains(&tick) {
            let fb = &emu.context.framebuffer;
            let w = emu.context.screen_width as u32;
            let h = emu.context.screen_height as u32;
            let non_black = fb.iter().filter(|&&p| (p & 0x00FFFFFF) != 0).count();

            let png_bytes = Image::encode_png(fb, w, h);
            let png_name = format!("rust_tick_{:04}.png", tick);
            let png_path = out_dir.join(&png_name);
            let _ = fs::write(&png_path, &png_bytes);

            let raw_bytes: Vec<u8> = fb.iter().flat_map(|&p| p.to_le_bytes()).collect();
            let raw_sha256 = sha256_bytes(&raw_bytes);
            let raw_name = format!("rust_tick_{:04}.raw", tick);
            let raw_path = out_dir.join(&raw_name);
            let _ = fs::write(&raw_path, &raw_bytes);

            snapshots.push(ScenarioSnapshotMeta {
                tick,
                png_file: png_name,
                raw_file: raw_name,
                raw_sha256,
                width: w,
                height: h,
                non_black_pixels: non_black,
            });
        }
    }
    let wall_time_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let ticks_per_sec = (scenario.total_ticks as f64) / (wall_time_ms / 1000.0).max(0.001);

    // Verify visual evolution across snapshots (if captured)
    let has_non_black = snapshots.iter().any(|s| s.non_black_pixels > 0);
    let snapshots_evolved = if snapshots.len() > 1 {
        let first_sha = &snapshots[0].raw_sha256;
        snapshots.iter().skip(1).any(|s| &s.raw_sha256 != first_sha)
    } else {
        has_non_black
    };

    let sc_upper = scenario.scenario_type.to_ascii_uppercase();
    let checkpoints_met = if sc_upper == "GAMEPLAY" {
        if !scenario.expected_checkpoints.is_empty() {
            let all_checkpoints_have_snapshots = scenario.expected_checkpoints.iter().all(|&cp_tick| {
                snapshots.iter().any(|s| s.tick >= cp_tick && s.non_black_pixels > 0)
            });
            let cp_snapshots: Vec<&ScenarioSnapshotMeta> = snapshots
                .iter()
                .filter(|s| scenario.expected_checkpoints.iter().any(|&cp_tick| s.tick >= cp_tick))
                .collect();
            let cp_evolved = if cp_snapshots.len() > 1 {
                let first_cp_sha = &cp_snapshots[0].raw_sha256;
                cp_snapshots.iter().skip(1).any(|s| &s.raw_sha256 != first_cp_sha)
            } else {
                !cp_snapshots.is_empty()
            };
            has_non_black && all_checkpoints_have_snapshots && cp_evolved
        } else {
            let last_input_tick = scenario.inputs.iter().map(|i| i.tick).max().unwrap_or(0);
            let post_input_snapshots: Vec<&ScenarioSnapshotMeta> =
                snapshots.iter().filter(|s| s.tick >= last_input_tick).collect();
            let post_input_evolved = if post_input_snapshots.len() > 1 {
                let first_sha = &post_input_snapshots[0].raw_sha256;
                post_input_snapshots.iter().skip(1).any(|s| &s.raw_sha256 != first_sha)
            } else {
                false
            };
            has_non_black && post_input_evolved
        }
    } else {
        has_non_black && snapshots_evolved
    };

    // Verify RMS round-trip integrity on emulator storage
    let rms_ok = emu.context.rms.verify_round_trip();
    emu.context.rms_round_trip_verified = rms_ok;

    let criteria_report = emu.evaluate_observability_for_scenario(
        &scenario.scenario_type,
        false,
        checkpoints_met,
    );
    let passed = criteria_report.verdict == TestVerdict::Pass;
    let verdict_str = format!("{:?}", criteria_report.verdict);

    let report = ScenarioExecutionReport {
        game_id: scenario.game_id.clone(),
        scenario_type: scenario.scenario_type.clone(),
        scenario_file: scenario_path.to_string(),
        jar_file: scenario.jar_file.clone(),
        jar_sha256: actual_sha,
        resolution: scenario.resolution.clone(),
        total_ticks_executed: scenario.total_ticks,
        wall_time_ms,
        ticks_per_sec,
        instructions_executed: emu.scheduler.total_instructions(),
        snapshots,
        criteria_report,
        peak_heap_objects,
        final_heap_objects: emu.heap.live_objects(),
        gc_count: emu.gc_count,
        verdict: verdict_str,
        passed,
    };

    let report_json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("Failed to serialize report: {}", e))?;
    let report_path = out_dir.join("rust_execution.json");
    fs::write(&report_path, report_json)
        .map_err(|e| format!("Failed to write report '{}': {}", report_path.display(), e))?;

    Ok(report)
}
