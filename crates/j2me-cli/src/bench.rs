//! Process-isolated parallel corpus benchmark runner (`j2me-cli bench`).
//!
//! Spawns isolated worker subprocesses (`--bench-worker <jar>`) across a fixed
//! thread pool with a strict per-ROM wall-clock timeout, ensuring that host
//! aborts, OOMs, or native decoder hangs in one ROM can never terminate the
//! sweep. Emits resume-safe JSONL records enriched with systemic root-cause
//! cluster keys.

use crate::fuzzer::anomaly_sentinel::{AnomalySentinel, SentinelVerdict};
use crate::fuzzer::chaos_agent::ChaosAgent;
use crate::fuzzer::clustering::{
    classify_root_cause, normalize_game_title, ClassificationInput, FailureClass,
};
use crate::fuzzer::menu_driver::WhiteBoxMenuDriver;
use crate::fuzzer::replay_recorder::{ReplayLog, ReplayRecorder};
use crate::util::{resolve_manifest_jar_path, sha256_hex as sha256_digest};
use j2me_stdlib::midp::rms::record_store::RmsManager;
use j2me_stdlib::{CanvasObsEvent, CanvasObsKind, J2meEmulator};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct BenchOptions {
    pub roms_dir: Option<PathBuf>,
    pub manifest_path: Option<PathBuf>,
    pub out_jsonl: PathBuf,
    pub jobs: usize,
    pub limit: Option<usize>,
    pub offset: usize,
    pub ticks: usize,
    pub seed: u64,
    pub timeout_ms: u64,
    pub strict_mode: bool,
    pub resume: bool,
    pub use_menu_driver: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WitnessType {
    HudChange,
    ScoreChange,
    LevelTransition,
    DisplayableTransition,
    GameplayProgression,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProgressionWitness {
    pub witness_type: WitnessType,
    pub before: String,
    pub after: String,
    pub tick: usize,
    pub caused_by_input: bool,
    pub control_diverged: bool,
}

#[derive(Debug, Clone, Default)]
pub struct AudioSignalStats {
    pub total_samples: usize,
    pub nonzero_samples: usize,
    pub clipped_samples: usize,
    pub has_nan_inf: bool,
    pub min_sample: f32,
    pub max_sample: f32,
    pub first_sample_init: bool,
}

impl AudioSignalStats {
    pub fn observe(&mut self, slice: &[f32]) {
        for &s in slice {
            self.total_samples += 1;
            if !s.is_finite() {
                self.has_nan_inf = true;
                continue;
            }
            if !self.first_sample_init {
                self.min_sample = s;
                self.max_sample = s;
                self.first_sample_init = true;
            } else {
                if s < self.min_sample {
                    self.min_sample = s;
                }
                if s > self.max_sample {
                    self.max_sample = s;
                }
            }
            let abs = s.abs();
            if abs > 1e-4 {
                self.nonzero_samples += 1;
            }
            if abs >= 0.999 {
                self.clipped_samples += 1;
            }
        }
    }

    pub fn peak_to_peak(&self) -> f32 {
        if !self.first_sample_init {
            0.0
        } else {
            self.max_sample - self.min_sample
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchRecord {
    pub slug: String,
    pub normalized_title: String,
    pub jar_path: String,
    pub jar_sha256: String,
    pub strict_mode: bool,
    pub ticks_target: usize,
    pub ticks_executed: usize,
    pub wall_ms: u64,
    pub verdict: String,
    pub failure_class: FailureClass,
    pub root_cause_key: String,
    pub subsystem: String,
    pub instructions_executed: u64,
    pub fb_publishes: u64,
    pub fb_changes: u64,
    pub unique_scenes: usize,
    pub causal_reactions: usize,
    pub causal_probes: usize,
    pub coverage_edges: usize,
    pub audio_api_invoked: bool,
    pub audio_energy: f64,
    pub rms_writes: u64,
    pub rms_errors: u64,
    pub swallowed_critical_exceptions: usize,
    pub auto_healing_count: usize,
    pub unhandled_native_calls: u64,
    pub unhandled_natives: Vec<(String, u64)>,
    pub last_native_call: Option<String>,
    pub last_uncaught_exception: Option<String>,
    #[serde(default)]
    pub final_frame_hash: u64,
    #[serde(default)]
    pub uniform_color_stuck: bool,
    #[serde(default)]
    pub geometry_anomaly: bool,
    #[serde(default)]
    pub stage_reached: String,
    #[serde(default)]
    pub l7_audio: String,
    #[serde(default)]
    pub l8_rms: String,
    #[serde(default)]
    pub rms_reads: u64,
    #[serde(default)]
    pub rms_roundtrip_ok: bool,
    #[serde(default)]
    pub control_diverged: bool,
    #[serde(default)]
    pub progression_witness: Option<ProgressionWitness>,
    #[serde(default)]
    pub progression_steps: usize,
    #[serde(default)]
    pub gameplay_entered: bool,
    #[serde(default)]
    pub canvas_evidence: Vec<CanvasObsEvent>,
    #[serde(default)]
    pub invoked_apis: Vec<String>,
    #[serde(default)]
    pub replay_path: Option<String>,
    #[serde(default)]
    pub trace_path: Option<String>,
    pub summary: Option<String>,
}

struct StageEvalInput {
    instructions: u64,
    fb_publishes: u64,
    max_non_black_pixels: usize,
    uniform_color_stuck: bool,
    geometry_anomaly: bool,
    causal_reactions: usize,
    unique_scenes: usize,
    ticks_executed: usize,
    has_anomaly: bool,
    swallowed_critical_exceptions: usize,
    verdict: SentinelVerdict,
    control_diverged: bool,
    ctrl_ticks_matched: bool,
    progression_steps: usize,
    progression_witness: Option<ProgressionWitness>,
    audio_api_invoked: bool,
    audio_energy: f64,
    audio_stats: AudioSignalStats,
    rms_writes: u64,
    rms_reads: u64,
    rms_errors: u64,
    rms_roundtrip_ok: bool,
}

fn evaluate_stage_vector(input: &StageEvalInput) -> (String, String, String) {
    // DisplayableTransition alone is only GAMEPLAY_ENTRY, never PROVEN_GAMEPLAY (L6).
    let witness_valid = input.progression_witness.as_ref().is_some_and(|w| {
        w.caused_by_input
            && w.control_diverged
            && w.witness_type != WitnessType::DisplayableTransition
    });

    let stage = if input.instructions == 0
        || input.fb_publishes == 0
        || input.max_non_black_pixels < 500
        || input.uniform_color_stuck
    {
        "L1"
    } else if input.causal_reactions == 0 {
        "L2"
    } else if input.unique_scenes < 3 || input.causal_reactions < 2 {
        "L3"
    } else if input.ticks_executed < 150
        || input.has_anomaly
        || input.swallowed_critical_exceptions >= 50
    {
        "L4"
    } else if input.verdict == SentinelVerdict::FullGameplayPass
        && !input.geometry_anomaly
        && input.control_diverged
        && input.ctrl_ticks_matched
        && input.progression_steps >= 2
        && witness_valid
    {
        "L6"
    } else {
        "L5"
    };

    let l7 = if !input.audio_api_invoked && input.audio_stats.nonzero_samples == 0 {
        "NotUsed"
    } else if input.audio_stats.has_nan_inf
        || (input.audio_stats.nonzero_samples > 0 && input.audio_stats.peak_to_peak() < 1e-4)
    {
        "Failed"
    } else if input.audio_stats.clipped_samples >= 1500
        || (input.audio_stats.nonzero_samples > 0
            && input.audio_stats.clipped_samples * 4 > input.audio_stats.nonzero_samples)
    {
        "Clipped"
    } else if input.audio_stats.nonzero_samples < 64
        || input.audio_energy <= 1e-6
        || input.audio_stats.peak_to_peak() < 1e-3
    {
        "Silent"
    } else {
        "Pass"
    };

    let l8 = if input.rms_writes == 0 && input.rms_reads == 0 && input.rms_errors == 0 {
        "NotUsed"
    } else if input.rms_errors > 0 || (input.rms_writes > 0 && !input.rms_roundtrip_ok) {
        "Failed"
    } else if input.rms_writes > 0 && input.rms_reads > 0 && input.rms_roundtrip_ok {
        "Pass"
    } else {
        // Wrote without reading back, or read without writing
        "WriteOnly"
    };

    (stage.to_string(), l7.to_string(), l8.to_string())
}

/// Optional manifest format (compatible with `golden_100_manifest.json` or simple path lists).
#[derive(Debug, Deserialize)]
struct ManifestWrapper {
    #[serde(default)]
    roms: Vec<ManifestEntry>,
}

#[derive(Debug, Deserialize)]
struct ManifestEntry {
    jar_path: String,
}

fn collect_jars_from_dir(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut jars = Vec::new();
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read directory '{}': {}", dir.display(), e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|s| s.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("jar"))
                .unwrap_or(false)
        {
            jars.push(path);
        }
    }
    jars.sort();
    Ok(jars)
}

fn collect_jars_from_manifest(manifest_path: &Path) -> Result<Vec<PathBuf>, String> {
    let content = fs::read_to_string(manifest_path)
        .map_err(|e| format!("Failed to read manifest '{}': {}", manifest_path.display(), e))?;
    if let Ok(wrapper) = serde_json::from_str::<ManifestWrapper>(&content) {
        if !wrapper.roms.is_empty() {
            return Ok(wrapper
                .roms
                .into_iter()
                .map(|r| resolve_manifest_jar_path(&r.jar_path))
                .collect());
        }
    }
    if let Ok(paths) = serde_json::from_str::<Vec<String>>(&content) {
        return Ok(paths
            .into_iter()
            .map(|p| resolve_manifest_jar_path(&p))
            .collect());
    }
    Err(format!(
        "Unsupported manifest JSON schema in '{}'",
        manifest_path.display()
    ))
}

fn load_completed_paths(out_jsonl: &Path) -> HashSet<String> {
    let mut done = HashSet::new();
    let file = match File::open(out_jsonl) {
        Ok(f) => f,
        Err(_) => return done,
    };
    let reader = BufReader::new(file);
    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(rec) = serde_json::from_str::<BenchRecord>(trimmed) {
            done.insert(rec.jar_path);
        }
    }
    done
}

/// Executes the parent parallel process-isolated benchmark pool.
pub fn run_bench(opts: &BenchOptions) -> Result<(), String> {
    let mut jars = if let Some(ref manifest) = opts.manifest_path {
        collect_jars_from_manifest(manifest)?
    } else if let Some(ref dir) = opts.roms_dir {
        collect_jars_from_dir(dir)?
    } else {
        return Err("Either --dir or --manifest must be specified for bench".to_string());
    };

    if opts.offset > 0 {
        if opts.offset >= jars.len() {
            jars.clear();
        } else {
            jars = jars.split_off(opts.offset);
        }
    }
    if let Some(limit) = opts.limit {
        jars.truncate(limit);
    }

    if let Some(parent) = opts.out_jsonl.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }
    }

    let completed = if opts.resume {
        load_completed_paths(&opts.out_jsonl)
    } else {
        let _ = fs::remove_file(&opts.out_jsonl);
        HashSet::new()
    };

    let pending: Vec<PathBuf> = jars
        .into_iter()
        .filter(|p| !completed.contains(&p.to_string_lossy().to_string()))
        .collect();

    let total_pending = pending.len();
    println!(
        "[BENCH] Starting process-isolated sweep: {} pending ROMs ({} already resumed), jobs={}, ticks={}, timeout={}ms, strict={}",
        total_pending,
        completed.len(),
        opts.jobs,
        opts.ticks,
        opts.timeout_ms,
        opts.strict_mode
    );

    if total_pending == 0 {
        println!("[BENCH] Nothing to run.");
        return Ok(());
    }

    let exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate current executable: {}", e))?;

    let out_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&opts.out_jsonl)
        .map_err(|e| format!("Failed to open '{}': {}", opts.out_jsonl.display(), e))?;
    let out_mutex = Mutex::new(out_file);
    let next_idx = AtomicUsize::new(0);
    let done_count = AtomicUsize::new(0);
    let pass_count = AtomicUsize::new(0);
    let fail_count = AtomicUsize::new(0);
    let start_wall = Instant::now();

    let worker_count = opts.jobs.max(1).min(total_pending);

    thread::scope(|scope| {
        for _ in 0..worker_count {
            let exe_ref = &exe;
            let pending_ref = &pending;
            let out_ref = &out_mutex;
            let next_ref = &next_idx;
            let done_ref = &done_count;
            let pass_ref = &pass_count;
            let fail_ref = &fail_count;

            scope.spawn(move || loop {
                let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                if idx >= pending_ref.len() {
                    break;
                }
                let jar_path = &pending_ref[idx];
                let rec = invoke_worker_subprocess(exe_ref, jar_path, opts);
                if matches!(rec.failure_class, FailureClass::Pass) {
                    pass_ref.fetch_add(1, Ordering::Relaxed);
                } else {
                    fail_ref.fetch_add(1, Ordering::Relaxed);
                }

                if let Ok(line) = serde_json::to_string(&rec) {
                    if let Ok(mut guard) = out_ref.lock() {
                        let _ = writeln!(guard, "{}", line);
                        let _ = guard.flush();
                    }
                }

                let finished = done_ref.fetch_add(1, Ordering::Relaxed) + 1;
                if finished.is_multiple_of(25) || finished == total_pending {
                    let elapsed = start_wall.elapsed().as_secs_f64().max(0.001);
                    let rate = finished as f64 / elapsed;
                    println!(
                        "[BENCH] Progress: {}/{} ({:.1} roms/s) | pass={} | issues={}",
                        finished,
                        total_pending,
                        rate,
                        pass_ref.load(Ordering::Relaxed),
                        fail_ref.load(Ordering::Relaxed)
                    );
                }
            });
        }
    });

    let elapsed = start_wall.elapsed().as_secs_f64();
    println!(
        "[BENCH] Completed {} ROMs in {:.2}s ({:.1} roms/s) -> {}",
        total_pending,
        elapsed,
        total_pending as f64 / elapsed.max(0.001),
        opts.out_jsonl.display()
    );
    Ok(())
}

fn invoke_worker_subprocess(exe: &Path, jar_path: &Path, opts: &BenchOptions) -> BenchRecord {
    let start = Instant::now();
    let slug = jar_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();
    let normalized_title = normalize_game_title(&slug);
    let jar_str = jar_path.to_string_lossy().to_string();

    let mut cmd = Command::new(exe);
    cmd.arg("--bench-worker")
        .arg(jar_path)
        .arg("--ticks")
        .arg(opts.ticks.to_string())
        .arg("--seed")
        .arg(opts.seed.to_string());
    if opts.strict_mode {
        cmd.arg("--strict");
    }
    if !opts.use_menu_driver {
        cmd.arg("--driver").arg("chaos");
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return make_fallback_record(
                slug,
                normalized_title,
                jar_str,
                opts,
                start.elapsed().as_millis() as u64,
                false,
                Some(format!("Failed to spawn worker: {}", e)),
            );
        }
    };

    // Drain stdout & stderr concurrently on background threads so large worker logs
    // can never fill the OS 64 KB pipe buffer and deadlock `try_wait()`.
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });

    let deadline = Duration::from_millis(opts.timeout_ms);
    let mut timed_out = false;
    let mut exit_code: Option<i32> = None;

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_code = status.code();
                break;
            }
            Ok(None) => {
                if start.elapsed() >= deadline {
                    timed_out = true;
                    let _ = child.kill();
                    if let Ok(status) = child.wait() {
                        exit_code = status.code();
                    }
                    break;
                }
                thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return make_fallback_record(
                    slug,
                    normalized_title,
                    jar_str,
                    opts,
                    start.elapsed().as_millis() as u64,
                    false,
                    Some(format!("Worker wait error: {}", e)),
                );
            }
        }
    }

    let stdout_bytes = stdout_reader.join().unwrap_or_default();
    let stderr_bytes = stderr_reader.join().unwrap_or_default();

    if timed_out {
        return make_fallback_record(
            slug,
            normalized_title,
            jar_str,
            opts,
            start.elapsed().as_millis() as u64,
            true,
            None,
        );
    }

    let stdout_str = String::from_utf8_lossy(&stdout_bytes);
    // Find the last JSON line printed by the worker
    for line in stdout_str.lines().rev() {
        let trimmed = line.trim();
        if trimmed.starts_with('{') {
            if let Ok(rec) = serde_json::from_str::<BenchRecord>(trimmed) {
                return rec;
            }
        }
    }

    let stderr_str = String::from_utf8_lossy(&stderr_bytes);
    let panic_summary = if !stderr_str.trim().is_empty() {
        stderr_str
            .lines()
            .find(|l| l.contains("panicked") || l.contains("fatal") || l.contains("SIG"))
            .unwrap_or_else(|| stderr_str.lines().last().unwrap_or("Worker crashed without JSON"))
            .to_string()
    } else {
        format!(
            "Worker exited with status {:?} without JSON output",
            exit_code
        )
    };

    make_fallback_record(
        slug,
        normalized_title,
        jar_str,
        opts,
        start.elapsed().as_millis() as u64,
        false,
        Some(panic_summary),
    )
}

fn make_fallback_record(
    slug: String,
    normalized_title: String,
    jar_path: String,
    opts: &BenchOptions,
    wall_ms: u64,
    wall_timeout: bool,
    host_panic: Option<String>,
) -> BenchRecord {
    let verdict = if wall_timeout {
        SentinelVerdict::HardAnomaly
    } else {
        SentinelVerdict::Panic
    };
    let cls = classify_root_cause(&ClassificationInput {
        verdict,
        wall_timeout,
        load_error: None,
        host_panic: host_panic.as_deref(),
        anomaly: None,
        unhandled_natives: &[],
        last_native_call: None,
        last_uncaught_exception: None,
        swallowed_classes: &[],
        audio_api_invoked: false,
        audio_energy: 0.0,
        rms_errors: 0,
    });
    BenchRecord {
        slug,
        normalized_title,
        jar_path,
        jar_sha256: String::new(),
        strict_mode: opts.strict_mode,
        ticks_target: opts.ticks,
        ticks_executed: 0,
        wall_ms,
        verdict: verdict.to_string(),
        failure_class: cls.failure_class,
        root_cause_key: cls.root_cause_key,
        subsystem: cls.subsystem,
        instructions_executed: 0,
        fb_publishes: 0,
        fb_changes: 0,
        unique_scenes: 0,
        causal_reactions: 0,
        causal_probes: 0,
        coverage_edges: 0,
        audio_api_invoked: false,
        audio_energy: 0.0,
        rms_writes: 0,
        rms_errors: 0,
        swallowed_critical_exceptions: 0,
        auto_healing_count: 0,
        unhandled_native_calls: 0,
        unhandled_natives: Vec::new(),
        last_native_call: None,
        last_uncaught_exception: None,
        final_frame_hash: 0,
        uniform_color_stuck: false,
        geometry_anomaly: false,
        stage_reached: "L0".to_string(),
        l7_audio: "NotUsed".to_string(),
        l8_rms: "NotUsed".to_string(),
        rms_reads: 0,
        rms_roundtrip_ok: false,
        control_diverged: false,
        progression_witness: None,
        progression_steps: 0,
        gameplay_entered: false,
        canvas_evidence: Vec::new(),
        invoked_apis: Vec::new(),
        replay_path: None,
        trace_path: None,
        summary: host_panic.or_else(|| {
            if wall_timeout {
                Some(format!("Wall timeout after {}ms", wall_ms))
            } else {
                None
            }
        }),
    }
}

#[derive(Debug, Clone, Default)]
struct NegativeControlBaseline {
    valid: bool,
    ticks_executed: usize,
    state_seq: Vec<(u64, String, usize)>,
    displayable_seq: Vec<String>,
    seen_texts: HashSet<String>,
    canvas_signatures: HashSet<(u8, u32, i32, i32, i32)>,
    coverage_edges: usize,
}

fn canvas_kind_tag(k: &CanvasObsKind) -> u8 {
    match k {
        CanvasObsKind::DrawImage => 1,
        CanvasObsKind::DrawRegion => 2,
        CanvasObsKind::SpritePosition => 3,
        CanvasObsKind::SpriteFrame => 4,
        CanvasObsKind::TiledCell => 5,
        CanvasObsKind::LayerPosition => 6,
    }
}

fn run_negative_control(
    jar_bytes: &[u8],
    filename: &str,
    ticks: usize,
    strict_mode: bool,
) -> NegativeControlBaseline {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.context.strict_mode = strict_mode;
    emu.set_whitebox_enabled(true);
    if emu.load_jar_with_filename(jar_bytes, Some(filename)).is_err() {
        return NegativeControlBaseline::default();
    }

    let mut state_seq = Vec::new();
    let mut displayable_seq = Vec::new();
    let mut seen_texts = HashSet::new();
    let mut canvas_signatures = HashSet::new();
    let mut executed = 0usize;

    for tick in 1..=ticks {
        let _ = emu.tick(16.666_666);
        executed = tick;
        if let Some(ref wb) = emu.context.whitebox {
            for t in &wb.last_frame_texts {
                let s = t.text.trim();
                if !s.is_empty() {
                    seen_texts.insert(s.to_string());
                }
            }
            for ev in &wb.last_frame_canvas_events {
                canvas_signatures.insert((
                    canvas_kind_tag(&ev.kind),
                    ev.object_id,
                    ev.x,
                    ev.y,
                    ev.value,
                ));
            }
        }
        if tick % 25 == 0 || tick == ticks {
            let ui = emu.inspect_ui_snapshot();
            let edges = emu
                .context
                .whitebox
                .as_ref()
                .map(|wb| wb.coverage.unique_edges())
                .unwrap_or(0);
            let disp_cls = ui.displayable_class.unwrap_or_default();
            state_seq.push((emu.context.last_framebuffer_hash, disp_cls.clone(), edges));
            if displayable_seq.last() != Some(&disp_cls) {
                displayable_seq.push(disp_cls);
            }
        }
        let has_pending_timers = emu.context.timers.active_tasks_count() > 0;
        let has_active_ui = emu.context.current_displayable.is_some();
        let has_pending_ui = !emu.context.ui_queue.is_empty();
        if !emu.is_running
            || (emu.scheduler.active_thread_count() == 0
                && !has_pending_timers
                && !has_active_ui
                && !has_pending_ui
                && tick > 10)
        {
            break;
        }
    }

    let coverage_edges = emu
        .context
        .whitebox
        .as_ref()
        .map(|wb| wb.coverage.unique_edges())
        .unwrap_or(0);

    NegativeControlBaseline {
        valid: executed >= 20,
        ticks_executed: executed,
        state_seq,
        displayable_seq,
        seen_texts,
        canvas_signatures,
        coverage_edges,
    }
}

fn looks_like_level_text(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains("level")
        || lower.contains("lvl")
        || lower.contains("stage")
        || lower.contains("wave")
        || lower.contains("lap")
        || lower.contains("уровень")
        || lower.contains("этап")
        || lower.contains("круг")
}

fn looks_like_score_text(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    (lower.contains("score")
        || lower.contains("pts")
        || lower.contains("coin")
        || lower.contains("hp")
        || lower.contains("очк")
        || lower.contains("счет"))
        && s.chars().any(|c| c.is_ascii_digit())
}

type ObjectStateKey = (u8, u32);
type ObjectStateVal = (i32, i32, i32);

struct WitnessObs<'a> {
    tick: usize,
    displayable_kind: &'a str,
    displayable_class: &'a str,
    fb_hash: u64,
    texts: &'a [String],
    canvas_events: &'a [CanvasObsEvent],
    causal_reactions: usize,
}

struct WitnessTracker {
    initial_displayable: Option<String>,
    last_displayable: Option<String>,
    last_hud_snapshot: Vec<String>,
    last_input_tick: Option<usize>,
    pre_input_fb_hash: u64,
    gameplay_entered: bool,
    progression_steps: usize,
    last_progress_tick: usize,
    object_states: HashMap<ObjectStateKey, Vec<ObjectStateVal>>,
    canvas_evidence: Vec<CanvasObsEvent>,
    entry_witness: Option<ProgressionWitness>,
    candidate: Option<ProgressionWitness>,
}

impl WitnessTracker {
    fn new() -> Self {
        Self {
            initial_displayable: None,
            last_displayable: None,
            last_hud_snapshot: Vec::new(),
            last_input_tick: None,
            pre_input_fb_hash: 0,
            gameplay_entered: false,
            progression_steps: 0,
            last_progress_tick: 0,
            object_states: HashMap::new(),
            canvas_evidence: Vec::new(),
            entry_witness: None,
            candidate: None,
        }
    }

    fn note_input(&mut self, tick: usize, fb_hash: u64) {
        self.last_input_tick = Some(tick);
        self.pre_input_fb_hash = fb_hash;
    }

    fn observe(&mut self, obs: WitnessObs<'_>, ctrl: &NegativeControlBaseline) {
        let tick = obs.tick;
        let displayable_kind = obs.displayable_kind;
        let displayable_class = obs.displayable_class;
        let fb_hash = obs.fb_hash;
        let texts = obs.texts;
        let canvas_events = obs.canvas_events;
        let causal_reactions = obs.causal_reactions;
        if self.initial_displayable.is_none() && !displayable_class.is_empty() {
            self.initial_displayable = Some(displayable_class.to_string());
            self.last_displayable = Some(displayable_class.to_string());
        }

        let caused_by_input = self
            .last_input_tick
            .is_some_and(|t| tick >= t && tick - t <= 35)
            && causal_reactions > 0
            && fb_hash != self.pre_input_fb_hash;

        // 1. GAMEPLAY_ENTRY: transition from LCDUI menu or intro Displayable into Canvas
        if let Some(ref prev_cls) = self.last_displayable {
            if !displayable_class.is_empty()
                && prev_cls != displayable_class
                && caused_by_input
                && !ctrl.displayable_seq.contains(&displayable_class.to_string())
            {
                self.gameplay_entered = true;
                self.entry_witness = Some(ProgressionWitness {
                    witness_type: WitnessType::DisplayableTransition,
                    before: prev_cls.clone(),
                    after: displayable_class.to_string(),
                    tick,
                    caused_by_input: true,
                    control_diverged: false,
                });
            }
        }
        if displayable_kind == "Canvas" && tick >= 60 {
            self.gameplay_entered = true;
        }
        self.last_displayable = Some(displayable_class.to_string());

        if !caused_by_input || !self.gameplay_entered {
            return;
        }

        // 2. GAMEPLAY_PROGRESS via HUD/Level/Score texts
        if displayable_kind == "Canvas" && !texts.is_empty() {
            let novel_texts: Vec<String> = texts
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && !ctrl.seen_texts.contains(s))
                .collect();

            if !novel_texts.is_empty()
                && !self.last_hud_snapshot.is_empty()
                && novel_texts != self.last_hud_snapshot
                && tick > self.last_progress_tick + 3
            {
                let before_joined = self.last_hud_snapshot.join(" | ");
                let after_joined = novel_texts.join(" | ");
                self.progression_steps += 1;
                self.last_progress_tick = tick;
                let wtype = if novel_texts.iter().any(|t| looks_like_level_text(t)) {
                    WitnessType::LevelTransition
                } else if novel_texts.iter().any(|t| looks_like_score_text(t)) {
                    WitnessType::ScoreChange
                } else {
                    WitnessType::HudChange
                };
                self.candidate = Some(ProgressionWitness {
                    witness_type: wtype,
                    before: before_joined,
                    after: after_joined,
                    tick,
                    caused_by_input: true,
                    control_diverged: false,
                });
            }
            if !novel_texts.is_empty() {
                self.last_hud_snapshot = novel_texts;
            }
        }

        // 3. GAMEPLAY_PROGRESS via filtered Canvas object/sprite/tile events
        // Rejects: (a) any state seen in zero-input control, (b) 2-state blinking/cyclic loops
        if displayable_kind == "Canvas" && !canvas_events.is_empty() && tick > self.last_progress_tick + 4 {
            for ev in canvas_events {
                let tag = canvas_kind_tag(&ev.kind);
                let sig = (tag, ev.object_id, ev.x, ev.y, ev.value);
                if ctrl.canvas_signatures.contains(&sig) {
                    continue;
                }
                let state = (ev.x, ev.y, ev.value);
                let hist = self.object_states.entry((tag, ev.object_id)).or_default();
                if hist.last() == Some(&state) {
                    continue;
                }
                // Filter blinking/cyclic 2-state oscillation (A -> B -> A)
                let is_cyclic_repeat = hist.len() >= 2 && hist[hist.len() - 2] == state;
                let unique_states_before: HashSet<(i32, i32, i32)> = hist.iter().copied().collect();
                let is_novel_state = !unique_states_before.contains(&state);
                hist.push(state);
                if hist.len() > 16 {
                    hist.remove(0);
                }
                if !is_cyclic_repeat && is_novel_state && hist.len() >= 2 {
                    self.progression_steps += 1;
                    self.last_progress_tick = tick;
                    if self.canvas_evidence.len() < 32 {
                        self.canvas_evidence.push(ev.clone());
                    }
                    let prev = hist[hist.len() - 2];
                    if self.candidate.is_none() {
                        self.candidate = Some(ProgressionWitness {
                            witness_type: WitnessType::GameplayProgression,
                            before: format!("{:?}#{}@({},{},{})", ev.kind, ev.object_id, prev.0, prev.1, prev.2),
                            after: format!("{:?}#{}@({},{},{})", ev.kind, ev.object_id, state.0, state.1, state.2),
                            tick,
                            caused_by_input: true,
                            control_diverged: false,
                        });
                    }
                    break;
                }
            }
        }
    }
}

fn verify_rms_roundtrip(rms: &RmsManager) -> bool {
    let serialized = rms.serialize();
    let mut restored = RmsManager::new();
    if restored.deserialize(&serialized).is_err() {
        return false;
    }
    if restored.stores.len() != rms.stores.len() {
        return false;
    }
    for (name, store) in &rms.stores {
        let Some(other) = restored.stores.get(name) else {
            return false;
        };
        if store.records != other.records {
            return false;
        }
    }
    true
}

/// Runs inside an isolated child process (`--bench-worker`) and prints a single
/// JSON `BenchRecord` line to stdout.
pub fn run_bench_worker(
    jar_path: &Path,
    ticks: usize,
    seed: u64,
    strict_mode: bool,
    use_menu_driver: bool,
) {
    let start = Instant::now();
    let slug = jar_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();
    let normalized_title = normalize_game_title(&slug);
    let jar_str = jar_path.to_string_lossy().to_string();

    let jar_bytes = match fs::read(jar_path) {
        Ok(b) => b,
        Err(e) => {
            let err_msg = format!("Failed to read JAR: {}", e);
            let cls = classify_root_cause(&ClassificationInput {
                verdict: SentinelVerdict::LoadError,
                wall_timeout: false,
                load_error: Some(&err_msg),
                host_panic: None,
                anomaly: None,
                unhandled_natives: &[],
                last_native_call: None,
                last_uncaught_exception: None,
                swallowed_classes: &[],
                audio_api_invoked: false,
                audio_energy: 0.0,
                rms_errors: 0,
            });
            let rec = BenchRecord {
                slug,
                normalized_title,
                jar_path: jar_str,
                jar_sha256: String::new(),
                strict_mode,
                ticks_target: ticks,
                ticks_executed: 0,
                wall_ms: start.elapsed().as_millis() as u64,
                verdict: SentinelVerdict::LoadError.to_string(),
                failure_class: cls.failure_class,
                root_cause_key: cls.root_cause_key,
                subsystem: cls.subsystem,
                instructions_executed: 0,
                fb_publishes: 0,
                fb_changes: 0,
                unique_scenes: 0,
                causal_reactions: 0,
                causal_probes: 0,
                coverage_edges: 0,
                audio_api_invoked: false,
                audio_energy: 0.0,
                rms_writes: 0,
                rms_errors: 0,
                swallowed_critical_exceptions: 0,
                auto_healing_count: 0,
                unhandled_native_calls: 0,
                unhandled_natives: Vec::new(),
                last_native_call: None,
                last_uncaught_exception: None,
                final_frame_hash: 0,
                uniform_color_stuck: false,
                geometry_anomaly: false,
                stage_reached: "L0".to_string(),
                l7_audio: "NotUsed".to_string(),
                l8_rms: "NotUsed".to_string(),
                rms_reads: 0,
                rms_roundtrip_ok: false,
                control_diverged: false,
                progression_witness: None,
                progression_steps: 0,
                gameplay_entered: false,
                canvas_evidence: Vec::new(),
                invoked_apis: Vec::new(),
                replay_path: None,
                trace_path: None,
                summary: Some(err_msg),
            };
            if let Ok(s) = serde_json::to_string(&rec) {
                println!("{}", s);
            }
            return;
        }
    };

    let jar_sha256 = sha256_digest(&jar_bytes);
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.context.strict_mode = strict_mode;
    emu.set_whitebox_enabled(true);

    let filename = jar_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("game.jar");

    if let Err(e) = emu.load_jar_with_filename(&jar_bytes, Some(filename)) {
        let cls = classify_root_cause(&ClassificationInput {
            verdict: SentinelVerdict::LoadError,
            wall_timeout: false,
            load_error: Some(&e),
            host_panic: None,
            anomaly: None,
            unhandled_natives: &[],
            last_native_call: None,
            last_uncaught_exception: None,
            swallowed_classes: &[],
            audio_api_invoked: false,
            audio_energy: 0.0,
            rms_errors: 0,
        });
        let rec = BenchRecord {
            slug,
            normalized_title,
            jar_path: jar_str,
            jar_sha256,
            strict_mode,
            ticks_target: ticks,
            ticks_executed: 0,
            wall_ms: start.elapsed().as_millis() as u64,
            verdict: SentinelVerdict::LoadError.to_string(),
            failure_class: cls.failure_class,
            root_cause_key: cls.root_cause_key,
            subsystem: cls.subsystem,
            instructions_executed: 0,
            fb_publishes: 0,
            fb_changes: 0,
            unique_scenes: 0,
            causal_reactions: 0,
            causal_probes: 0,
            coverage_edges: 0,
            audio_api_invoked: false,
            audio_energy: 0.0,
            rms_writes: 0,
            rms_errors: 0,
            swallowed_critical_exceptions: 0,
            auto_healing_count: 0,
            unhandled_native_calls: 0,
            unhandled_natives: Vec::new(),
            last_native_call: None,
            last_uncaught_exception: None,
            final_frame_hash: 0,
            uniform_color_stuck: false,
            geometry_anomaly: false,
            stage_reached: "L0".to_string(),
            l7_audio: "NotUsed".to_string(),
            l8_rms: "NotUsed".to_string(),
            rms_reads: 0,
            rms_roundtrip_ok: false,
            control_diverged: false,
            progression_witness: None,
            progression_steps: 0,
            gameplay_entered: false,
            canvas_evidence: Vec::new(),
            invoked_apis: Vec::new(),
            replay_path: None,
            trace_path: None,
            summary: Some(e),
        };
        if let Ok(s) = serde_json::to_string(&rec) {
            println!("{}", s);
        }
        return;
    }

    let ctrl = run_negative_control(&jar_bytes, filename, ticks, strict_mode);

    let mut chaos_agent = ChaosAgent::new(seed);
    let mut menu_driver = WhiteBoxMenuDriver::new(seed);
    let mut sentinel = AnomalySentinel::new();
    let mut recorder = ReplayRecorder::new(slug.clone(), jar_str.clone(), seed);
    let mut witness_tracker = WitnessTracker::new();
    let mut audio_stats = AudioSignalStats::default();
    let mut act_state_seq: Vec<(u64, String, usize)> = Vec::new();
    let mut act_displayable_seq: Vec<String> = Vec::new();
    let mut first_anomaly = None;
    let mut ticks_executed = 0usize;
    let mut audio_buf = vec![0.0f32; 2048];
    let mut consecutive_uniform_ticks = 0usize;
    let mut uniform_color_stuck = false;

    for tick in 1..=ticks {
        let prev_events = recorder.events.len();
        if use_menu_driver {
            menu_driver.step_with_recorder(tick, &mut emu, &mut sentinel, Some(&mut recorder));
        } else {
            chaos_agent.step_with_sentinel(tick, &mut emu, &mut recorder, &mut sentinel);
        }
        if recorder.events.len() > prev_events {
            witness_tracker.note_input(tick, emu.context.last_framebuffer_hash);
        }

        let _ = emu.tick(16.666_666);
        ticks_executed = tick;

        let num_samples = emu.read_audio_samples(&mut audio_buf);
        let audio_slice = &audio_buf[..num_samples];
        audio_stats.observe(audio_slice);

        // Observe progression witness & state sequence
        let ui = emu.inspect_ui_snapshot();
        let texts: Vec<String> = emu
            .context
            .whitebox
            .as_ref()
            .map(|wb| wb.last_frame_texts.iter().map(|t| t.text.clone()).collect())
            .unwrap_or_default();
        let canvas_events: Vec<CanvasObsEvent> = emu
            .context
            .whitebox
            .as_ref()
            .map(|wb| wb.last_frame_canvas_events.clone())
            .unwrap_or_default();
        let disp_cls = ui.displayable_class.unwrap_or_default();
        witness_tracker.observe(
            WitnessObs {
                tick,
                displayable_kind: &ui.displayable_kind,
                displayable_class: &disp_cls,
                fb_hash: emu.context.last_framebuffer_hash,
                texts: &texts,
                canvas_events: &canvas_events,
                causal_reactions: sentinel.causal_input_reactions,
            },
            &ctrl,
        );
        if tick % 25 == 0 || tick == ticks {
            let edges = emu
                .context
                .whitebox
                .as_ref()
                .map(|wb| wb.coverage.unique_edges())
                .unwrap_or(0);
            act_state_seq.push((
                emu.context.last_framebuffer_hash,
                disp_cls.clone(),
                edges,
            ));
            if act_displayable_seq.last() != Some(&disp_cls) {
                act_displayable_seq.push(disp_cls);
            }
        }

        // Detect solid single-color non-black stuck screen (e.g. white/grey screen of death)
        if tick.is_multiple_of(10) {
            if let Some(&first_px) = emu.context.framebuffer.first() {
                let first_rgb = first_px & 0x00FF_FFFF;
                let all_same = emu
                    .context
                    .framebuffer
                    .iter()
                    .step_by(17)
                    .all(|&p| (p & 0x00FF_FFFF) == first_rgb);
                if all_same {
                    consecutive_uniform_ticks += 10;
                    if consecutive_uniform_ticks >= 180 {
                        uniform_color_stuck = true;
                    }
                } else {
                    consecutive_uniform_ticks = 0;
                }
            }
        }

        if let Some(report) = sentinel.check_tick(tick, &mut emu, audio_slice) {
            first_anomaly = Some(report);
            break;
        }

        let has_pending_timers = emu.context.timers.active_tasks_count() > 0;
        let has_active_ui = emu.context.current_displayable.is_some();
        let has_pending_ui = !emu.context.ui_queue.is_empty();
        if !emu.is_running
            || (emu.scheduler.active_thread_count() == 0
                && !has_pending_timers
                && !has_active_ui
                && !has_pending_ui
                && tick > 10)
        {
            break;
        }
    }

    let (verdict, _flags) = sentinel.evaluate_verdict(&emu, ticks_executed, &first_anomaly);
    let obs = emu.evaluate_observability(false);

    // Collect unhandled native counts from WhiteBoxState if available, falling back to VmContext set.
    let mut unhandled_map: HashMap<String, u64> = HashMap::new();
    if let Some(ref wb) = emu.context.whitebox {
        for (sig, rec) in &wb.unhandled_api_counts {
            unhandled_map.insert(sig.clone(), rec.count);
        }
    }
    for sig in &emu.context.unhandled_natives {
        unhandled_map.entry(sig.clone()).or_insert(1);
    }
    let mut unhandled_natives: Vec<(String, u64)> = unhandled_map.into_iter().collect();
    unhandled_natives.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let coverage_edges = emu
        .context
        .whitebox
        .as_ref()
        .map(|wb| wb.coverage.unique_edges())
        .unwrap_or(0);

    let last_uncaught_cls = obs
        .last_uncaught_exception
        .as_ref()
        .map(|e| e.exception_class.clone());

    let audio_api_invoked = emu.context.audio_api_invoked;
    let audio_energy = sentinel.total_audio_energy;
    let rms_errors = emu.context.rms_errors_count;

    let cls = classify_root_cause(&ClassificationInput {
        verdict,
        wall_timeout: false,
        load_error: None,
        host_panic: None,
        anomaly: first_anomaly.as_ref(),
        unhandled_natives: &unhandled_natives,
        last_native_call: obs.last_native_call.as_deref(),
        last_uncaught_exception: last_uncaught_cls.as_deref(),
        swallowed_classes: &obs.unique_swallowed_classes,
        audio_api_invoked,
        audio_energy,
        rms_errors,
    });

    let geometry_anomaly = detect_geometry_anomaly(
        &emu.context.framebuffer,
        emu.context.screen_width as usize,
        emu.context.screen_height as usize,
    );
    let ctrl_ticks_matched = ctrl.valid && ctrl.ticks_executed == ticks_executed;
    let control_diverged = ctrl_ticks_matched
        && act_state_seq != ctrl.state_seq
        && (coverage_edges > ctrl.coverage_edges || act_displayable_seq != ctrl.displayable_seq);
    let progression_steps = witness_tracker.progression_steps;
    let gameplay_entered = witness_tracker.gameplay_entered;
    let canvas_evidence = witness_tracker.canvas_evidence;
    let progression_witness = witness_tracker
        .candidate
        .or(witness_tracker.entry_witness)
        .map(|mut w| {
            w.control_diverged = control_diverged;
            w
        });
    let rms_reads = emu.context.rms_reads_count;
    let rms_roundtrip_ok = if emu.context.rms_writes_count > 0 {
        verify_rms_roundtrip(&emu.context.rms)
    } else {
        false
    };
    let mut invoked_apis: Vec<String> = emu.context.apis_invoked.iter().cloned().collect();
    invoked_apis.sort();
    invoked_apis.truncate(256);

    let (stage_reached, l7_audio, l8_rms) = evaluate_stage_vector(&StageEvalInput {
        instructions: obs.instructions_executed,
        fb_publishes: obs.fb_publishes_count,
        max_non_black_pixels: sentinel.max_non_black_pixels,
        uniform_color_stuck,
        geometry_anomaly,
        causal_reactions: sentinel.causal_input_reactions,
        unique_scenes: sentinel.unique_scene_hashes.len(),
        ticks_executed,
        has_anomaly: first_anomaly.is_some(),
        swallowed_critical_exceptions: obs.swallowed_exceptions_count,
        verdict,
        control_diverged,
        ctrl_ticks_matched,
        progression_steps,
        progression_witness: progression_witness.clone(),
        audio_api_invoked,
        audio_energy,
        audio_stats,
        rms_writes: emu.context.rms_writes_count,
        rms_reads,
        rms_errors,
        rms_roundtrip_ok,
    });

    let mut replay_path = None;
    let mut trace_path = None;
    if cls.failure_class != FailureClass::Pass {
        if let Ok(ev_dir) = std::env::var("J2ME_EVIDENCE_DIR") {
            let ev_root = Path::new(&ev_dir);
            if fs::create_dir_all(ev_root).is_ok() {
                let sha_short: String = jar_sha256.chars().take(8).collect();
                let safe_slug: String = slug
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                    .collect();
                let r_path = ev_root.join(format!("{}_{}_replay.json", safe_slug, sha_short));
                let t_path = ev_root.join(format!("{}_{}_trace.json", safe_slug, sha_short));
                let replay_log = ReplayLog {
                    game_id: recorder.game_id.clone(),
                    jar_path: recorder.jar_path.clone(),
                    seed: recorder.seed,
                    total_ticks: ticks_executed,
                    anomaly: first_anomaly.clone(),
                    events: recorder.events.clone(),
                };
                if let Ok(r_json) = serde_json::to_string_pretty(&replay_log) {
                    if fs::write(&r_path, r_json).is_ok() {
                        replay_path = Some(r_path.to_string_lossy().to_string());
                    }
                }
                let ui_snap = emu.inspect_ui_snapshot();
                let wb_trace = serde_json::json!({
                    "slug": slug,
                    "jar_sha256": jar_sha256,
                    "stage_reached": stage_reached,
                    "failure_class": cls.failure_class,
                    "root_cause_key": cls.root_cause_key,
                    "subsystem": cls.subsystem,
                    "ui_snapshot": ui_snap,
                    "recent_native_calls": emu.context.recent_native_calls,
                    "unhandled_natives": unhandled_natives,
                    "last_uncaught_exception": last_uncaught_cls,
                    "guest_call_stack": obs.guest_call_stack,
                    "last_frame_texts": emu.context.whitebox.as_ref().map(|wb| &wb.last_frame_texts),
                    "canvas_evidence": canvas_evidence,
                    "recent_exceptions": emu.context.whitebox.as_ref().map(|wb| &wb.recent_exceptions),
                });
                if let Ok(t_json) = serde_json::to_string_pretty(&wb_trace) {
                    if fs::write(&t_path, t_json).is_ok() {
                        trace_path = Some(t_path.to_string_lossy().to_string());
                    }
                }
            }
        }
    }

    let rec = BenchRecord {
        slug,
        normalized_title,
        jar_path: jar_str,
        jar_sha256,
        strict_mode,
        ticks_target: ticks,
        ticks_executed,
        wall_ms: start.elapsed().as_millis() as u64,
        verdict: verdict.to_string(),
        failure_class: cls.failure_class,
        root_cause_key: cls.root_cause_key,
        subsystem: cls.subsystem,
        instructions_executed: obs.instructions_executed,
        fb_publishes: obs.fb_publishes_count,
        fb_changes: obs.fb_changes_count,
        unique_scenes: sentinel.unique_scene_hashes.len(),
        causal_reactions: sentinel.causal_input_reactions,
        causal_probes: sentinel.causal_probes_sent,
        coverage_edges,
        audio_api_invoked,
        audio_energy,
        rms_writes: emu.context.rms_writes_count,
        rms_errors,
        swallowed_critical_exceptions: obs.swallowed_exceptions_count,
        auto_healing_count: obs.auto_healing_events.len(),
        unhandled_native_calls: obs.unhandled_native_calls,
        unhandled_natives: unhandled_natives.into_iter().take(16).collect(),
        last_native_call: obs.last_native_call,
        last_uncaught_exception: last_uncaught_cls,
        final_frame_hash: emu.context.last_framebuffer_hash,
        uniform_color_stuck,
        geometry_anomaly,
        stage_reached,
        l7_audio,
        l8_rms,
        rms_reads,
        rms_roundtrip_ok,
        control_diverged,
        progression_witness,
        progression_steps,
        gameplay_entered,
        canvas_evidence,
        invoked_apis,
        replay_path,
        trace_path,
        summary: first_anomaly.map(|a| a.summary),
    };

    if let Ok(s) = serde_json::to_string(&rec) {
        println!("{}", s);
    }
}

/// Detect likely resolution/viewport mismatch where top-left renders real content
/// while >=25% of the right or bottom strip remains completely dead black.
fn detect_geometry_anomaly(fb: &[u32], w: usize, h: usize) -> bool {
    if w < 176 || h < 208 || fb.len() < w * h {
        return false;
    }
    let half_w = w / 2;
    let half_h = h / 2;
    let mut tl_non_black = 0usize;
    for y in 0..half_h {
        let row = &fb[y * w..y * w + half_w];
        tl_non_black += row.iter().filter(|&&p| (p & 0x00FF_FFFF) != 0).count();
    }
    if tl_non_black < 64 {
        return false;
    }
    let right_start = (w * 3) / 4;
    let right_dead = (0..h).all(|y| {
        fb[y * w + right_start..y * w + w]
            .iter()
            .all(|&p| (p & 0x00FF_FFFF) == 0)
    });
    let bottom_start = (h * 3) / 4;
    let bottom_dead = (bottom_start..h).all(|y| {
        fb[y * w..y * w + w]
            .iter()
            .all(|&p| (p & 0x00FF_FFFF) == 0)
    });
    right_dead || bottom_dead
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_stage_input() -> StageEvalInput {
        StageEvalInput {
            instructions: 10_000,
            fb_publishes: 10,
            max_non_black_pixels: 5000,
            uniform_color_stuck: false,
            geometry_anomaly: false,
            causal_reactions: 4,
            unique_scenes: 5,
            ticks_executed: 200,
            has_anomaly: false,
            swallowed_critical_exceptions: 0,
            verdict: SentinelVerdict::FullGameplayPass,
            control_diverged: true,
            ctrl_ticks_matched: true,
            progression_steps: 2,
            progression_witness: Some(ProgressionWitness {
                witness_type: WitnessType::ScoreChange,
                before: "Score: 0".to_string(),
                after: "Score: 100".to_string(),
                tick: 120,
                caused_by_input: true,
                control_diverged: true,
            }),
            audio_api_invoked: false,
            audio_energy: 0.0,
            audio_stats: AudioSignalStats::default(),
            rms_writes: 0,
            rms_reads: 0,
            rms_errors: 0,
            rms_roundtrip_ok: false,
        }
    }

    #[test]
    fn test_l6_requires_witness_and_negative_control_divergence() {
        // 1. Valid witness + control_diverged => L6
        let (st, l7, l8) = evaluate_stage_vector(&base_stage_input());
        assert_eq!(st, "L6");
        assert_eq!(l7, "NotUsed");
        assert_eq!(l8, "NotUsed");

        // 2. Missing witness => capped at L5 even when FullGameplayPass
        let mut no_witness = base_stage_input();
        no_witness.progression_witness = None;
        assert_eq!(evaluate_stage_vector(&no_witness).0, "L5");

        // 3. No negative-control divergence => capped at L5
        let mut no_ctrl = base_stage_input();
        no_ctrl.control_diverged = false;
        assert_eq!(evaluate_stage_vector(&no_ctrl).0, "L5");

        // 4. Witness not caused by input (e.g. idle animation) => capped at L5
        let mut idle_anim = base_stage_input();
        idle_anim.progression_witness = Some(ProgressionWitness {
            witness_type: WitnessType::HudChange,
            before: "Frame 1".to_string(),
            after: "Frame 2".to_string(),
            tick: 80,
            caused_by_input: false,
            control_diverged: true,
        });
        assert_eq!(evaluate_stage_vector(&idle_anim).0, "L5");

        // 5. DisplayableTransition alone (GAMEPLAY_ENTRY only) => capped at L5
        let mut entry_only = base_stage_input();
        entry_only.progression_witness = Some(ProgressionWitness {
            witness_type: WitnessType::DisplayableTransition,
            before: "MenuCanvas".to_string(),
            after: "GameCanvas".to_string(),
            tick: 80,
            caused_by_input: true,
            control_diverged: true,
        });
        assert_eq!(evaluate_stage_vector(&entry_only).0, "L5");

        // 6. Fewer than 2 progression steps => capped at L5
        let mut single_step = base_stage_input();
        single_step.progression_steps = 1;
        assert_eq!(evaluate_stage_vector(&single_step).0, "L5");

        // 7. Mismatched zero-input control tick duration => capped at L5
        let mut mismatched_ctrl = base_stage_input();
        mismatched_ctrl.ctrl_ticks_matched = false;
        assert_eq!(evaluate_stage_vector(&mismatched_ctrl).0, "L5");
    }

    #[test]
    fn test_witness_tracker_types_and_false_positive_rejection() {
        let mut ctrl = NegativeControlBaseline {
            valid: true,
            ticks_executed: 200,
            ..Default::default()
        };
        ctrl.seen_texts.insert("IdleSplash".to_string());
        ctrl.displayable_seq.push("SplashCanvas".to_string());
        ctrl.canvas_signatures
            .insert((canvas_kind_tag(&CanvasObsKind::SpritePosition), 7, 10, 10, 0));

        // Without input, changes must NOT produce a witness
        let mut tracker = WitnessTracker::new();
        tracker.observe(
            WitnessObs {
                tick: 70,
                displayable_kind: "Canvas",
                displayable_class: "GameCanvas",
                fb_hash: 100,
                texts: &["Score: 10".to_string()],
                canvas_events: &[],
                causal_reactions: 0,
            },
            &ctrl,
        );
        assert!(tracker.candidate.is_none());

        // With input + causal reaction: DisplayableTransition is recorded as entry_witness, NOT L6 candidate
        tracker.note_input(75, 100);
        tracker.observe(
            WitnessObs {
                tick: 80,
                displayable_kind: "Canvas",
                displayable_class: "PlayCanvas",
                fb_hash: 101,
                texts: &["Score: 0".to_string()],
                canvas_events: &[],
                causal_reactions: 1,
            },
            &ctrl,
        );
        assert!(tracker.gameplay_entered);
        assert_eq!(
            tracker.entry_witness.as_ref().map(|w| &w.witness_type),
            Some(&WitnessType::DisplayableTransition)
        );
        assert!(tracker.candidate.is_none());

        // Cyclic 2-state blinking/idle animation on Sprite#99 (A -> B -> A) must be filtered out
        let ev_a = CanvasObsEvent {
            tick: 85,
            kind: CanvasObsKind::SpriteFrame,
            object_id: 99,
            x: 0,
            y: 0,
            value: 0,
        };
        let ev_b = CanvasObsEvent {
            tick: 92,
            kind: CanvasObsKind::SpriteFrame,
            object_id: 99,
            x: 0,
            y: 0,
            value: 1,
        };
        tracker.note_input(84, 101);
        tracker.observe(
            WitnessObs {
                tick: 85,
                displayable_kind: "Canvas",
                displayable_class: "PlayCanvas",
                fb_hash: 102,
                texts: &[],
                canvas_events: std::slice::from_ref(&ev_a),
                causal_reactions: 2,
            },
            &ctrl,
        );
        tracker.note_input(90, 102);
        tracker.observe(
            WitnessObs {
                tick: 92,
                displayable_kind: "Canvas",
                displayable_class: "PlayCanvas",
                fb_hash: 103,
                texts: &[],
                canvas_events: &[ev_b],
                causal_reactions: 2,
            },
            &ctrl,
        );
        let steps_before_repeat = tracker.progression_steps;
        tracker.note_input(98, 103);
        tracker.observe(
            WitnessObs {
                tick: 99,
                displayable_kind: "Canvas",
                displayable_class: "PlayCanvas",
                fb_hash: 104,
                texts: &[],
                canvas_events: std::slice::from_ref(&ev_a),
                causal_reactions: 2,
            },
            &ctrl,
        );
        assert_eq!(
            tracker.progression_steps, steps_before_repeat,
            "Cyclic A->B->A animation must not increment progression_steps"
        );

        // Novel Canvas sprite movement (not in ctrl, non-cyclic) + ScoreChange + LevelTransition
        let move_ev = CanvasObsEvent {
            tick: 105,
            kind: CanvasObsKind::SpritePosition,
            object_id: 7,
            x: 24,
            y: 10,
            value: 0,
        };
        tracker.note_input(103, 104);
        tracker.observe(
            WitnessObs {
                tick: 105,
                displayable_kind: "Canvas",
                displayable_class: "PlayCanvas",
                fb_hash: 105,
                texts: &["Score: 50".to_string()],
                canvas_events: &[move_ev],
                causal_reactions: 3,
            },
            &ctrl,
        );
        assert_eq!(
            tracker.candidate.as_ref().map(|w| &w.witness_type),
            Some(&WitnessType::ScoreChange)
        );

        tracker.note_input(110, 105);
        tracker.observe(
            WitnessObs {
                tick: 115,
                displayable_kind: "Canvas",
                displayable_class: "PlayCanvas",
                fb_hash: 106,
                texts: &["Level 2".to_string()],
                canvas_events: &[],
                causal_reactions: 4,
            },
            &ctrl,
        );
        assert_eq!(
            tracker.candidate.as_ref().map(|w| &w.witness_type),
            Some(&WitnessType::LevelTransition)
        );
        assert!(tracker.progression_steps >= 2);
    }

    #[test]
    fn test_l7_audio_states() {
        let mut inp = base_stage_input();
        inp.audio_api_invoked = true;
        inp.audio_energy = 1.0;

        // Valid oscillating waveform => Pass
        let mut good = AudioSignalStats::default();
        let wave: Vec<f32> = (0..256).map(|i| ((i as f32) * 0.2).sin() * 0.4).collect();
        good.observe(&wave);
        inp.audio_stats = good;
        assert_eq!(evaluate_stage_vector(&inp).1, "Pass");

        // Constant DC offset (nonzero energy, zero peak-to-peak) => Failed
        let mut dc = AudioSignalStats::default();
        dc.observe(&vec![0.25f32; 256]);
        inp.audio_stats = dc;
        assert_eq!(evaluate_stage_vector(&inp).1, "Failed");

        // Heavy clipping => Clipped
        let mut clip = AudioSignalStats::default();
        let clipped: Vec<f32> = (0..256)
            .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
            .collect();
        clip.observe(&clipped);
        inp.audio_stats = clip;
        assert_eq!(evaluate_stage_vector(&inp).1, "Clipped");

        // Silent => Silent
        let mut silent = AudioSignalStats::default();
        silent.observe(&vec![0.0f32; 256]);
        inp.audio_stats = silent;
        inp.audio_energy = 0.0;
        assert_eq!(evaluate_stage_vector(&inp).1, "Silent");
    }

    #[test]
    fn test_l8_rms_roundtrip_states() {
        let mut rms = RmsManager::new();
        {
            let store = rms.open("SaveData", true).unwrap();
            let id = store.add_record(b"hero_level_3");
            assert_eq!(id, 1);
            assert_eq!(store.get_record(id), Some(b"hero_level_3".as_slice()));
        }
        assert!(verify_rms_roundtrip(&rms));

        // WriteOnly (no reads)
        let mut inp = base_stage_input();
        inp.rms_writes = 1;
        inp.rms_reads = 0;
        inp.rms_roundtrip_ok = true;
        assert_eq!(evaluate_stage_vector(&inp).2, "WriteOnly");

        // Write + Read + Roundtrip => Pass
        inp.rms_reads = 1;
        assert_eq!(evaluate_stage_vector(&inp).2, "Pass");

        // Roundtrip failed => Failed
        inp.rms_roundtrip_ok = false;
        assert_eq!(evaluate_stage_vector(&inp).2, "Failed");
    }
}
