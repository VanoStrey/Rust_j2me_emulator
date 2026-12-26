//! Batch Fuzzing Runner for J2ME Market.
//!
//! Provides automated, high-throughput fuzz testing over large catalogs of games
//! with deterministic game sampling, panic isolation, crash recording, and structured reporting.
//! Upgraded to Sentinel 2.0 with multi-dimensional Verdict Matrix.

use super::anomaly_sentinel::{AnomalyKind, AnomalyReport, AnomalySentinel, SentinelVerdict};
use super::chaos_agent::{ChaosAgent, DeterministicPrng};
use super::clustering::{classify_root_cause, ClassificationInput};
use super::explorer::{explore_emulator, ExploreStrategy, ExplorerConfig};
use super::replay_recorder::{ReplayLog, ReplayRecorder};
use j2me_stdlib::J2meEmulator;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
pub struct BatchOptions {
    pub recursive: bool,
    pub use_explorer: bool,
    pub write_reports: bool,
    pub stop_on_bugs: Option<usize>,
    pub stop_on_clusters: Option<usize>,
    pub offset: usize,
    pub jobs: usize,
}

impl Default for BatchOptions {
    fn default() -> Self {
        Self {
            recursive: false,
            use_explorer: false,
            write_reports: true,
            stop_on_bugs: None,
            stop_on_clusters: None,
            offset: 0,
            jobs: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchGameRecord {
    pub index: usize,
    pub game_id: String,
    pub jar_path: String,
    pub verdict: SentinelVerdict,
    pub ticks_executed: usize,
    pub max_non_black_pixels: usize,
    pub screen_coverage_pct: f64,
    pub unique_scenes: usize,
    pub causal_reactions: usize,
    pub causal_probes: usize,
    pub swallowed_critical_exceptions: u64,
    pub swallowed_classes: Vec<String>,
    pub audio_energy: f64,
    pub silent_audio: bool,
    pub instructions: u64,
    pub events_injected: usize,
    pub patterns_triggered: usize,
    pub elapsed_secs: f64,
    pub ticks_per_sec: f64,
    pub anomaly_kind: Option<String>,
    pub anomaly_detail: Option<String>,
    pub flags: Vec<String>,
    pub replay_file: Option<String>,
    pub screen_width: u32,
    pub screen_height: u32,
    pub vendor_stubs: Vec<String>,
    #[serde(default)]
    pub coverage_edges: usize,
    #[serde(default)]
    pub unhandled_apis: Vec<String>,
    #[serde(default)]
    pub vm_errors: u64,
    #[serde(default)]
    pub last_vm_error: Option<String>,
    #[serde(default)]
    pub uncaught_exceptions: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchFuzzSummary {
    pub total_sampled: usize,
    pub full_gameplay_passes: usize,
    pub menu_reached_passes: usize,
    pub splash_loop_suspicious: usize,
    pub silent_exception_failures: usize,
    pub hard_anomalies: usize,
    pub load_errors: usize,
    pub panics: usize,
    pub total_ticks: usize,
    pub total_instructions: u64,
    pub total_elapsed_secs: f64,
    pub records: Vec<BatchGameRecord>,
    #[serde(default)]
    pub total_coverage_edges: usize,
    #[serde(default)]
    pub total_vm_errors: u64,
    #[serde(default)]
    pub total_uncaught_exceptions: u64,
    #[serde(default)]
    pub top_unhandled_apis: Vec<(String, usize)>,
    #[serde(default)]
    pub top_swallowed_exceptions: Vec<(String, usize)>,
    #[serde(default)]
    pub vm_error_games: Vec<(String, String)>,
    #[serde(default)]
    pub crash_clusters: Vec<(String, usize, Vec<String>)>,
}

fn sanitize_stem(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "game".to_string()
    } else {
        cleaned
    }
}

fn collect_jar_paths(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|e| format!("Failed to read directory {:?}: {}", dir, e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if recursive {
                let _ = collect_jar_paths(&path, true, out);
            }
        } else if path.is_file() {
            if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
                if ext.eq_ignore_ascii_case("jar") {
                    out.push(path);
                }
            }
        }
    }
    Ok(())
}

/// Run batch bug-hunting (Chaos Fuzzing or Go-Explore BugHunter) over a ROM catalog.
pub fn run_batch_fuzzer_with_options(
    roms_dir: &str,
    count: usize,
    ticks_per_game: usize,
    seed: u64,
    crashes_dir: &str,
    report_md_path: Option<&str>,
    opts: BatchOptions,
) -> Result<BatchFuzzSummary, String> {
    let dir = Path::new(roms_dir);
    if !dir.is_dir() {
        return Err(format!("ROM directory not found: {:?}", roms_dir));
    }

    let engine_label = if opts.use_explorer {
        "GO-EXPLORE BUG-HUNTER BATCH"
    } else {
        "CHAOS MONKEY BATCH FUZZER 2.0"
    };
    println!("============================================================");
    println!(" 🐵 [{}] Initializing Multi-ROM Run", engine_label);
    println!(
        " Directory: {} (recursive={})",
        roms_dir, opts.recursive
    );
    println!(
        " Requested Games: {} | Ticks per game: {} | Seed: {}",
        count, ticks_per_game, seed
    );
    println!(" Crash Replays Target: {}", crashes_dir);
    println!("============================================================");

    // 1. Discover .jar files
    let mut all_jars: Vec<PathBuf> = Vec::new();
    collect_jar_paths(dir, opts.recursive, &mut all_jars)?;

    if all_jars.is_empty() {
        return Err(format!("No .jar files found in {:?}", roms_dir));
    }

    // Sort to guarantee deterministic order before sampling
    all_jars.sort();
    println!(" [DISCOVERY] Found {} total JAR ROMs in catalog.", all_jars.len());

    // 2. Deterministic pseudo-random selection with seed
    let sample_count = count.min(all_jars.len());
    let mut prng = DeterministicPrng::new(seed);
    let mut indices: Vec<usize> = (0..all_jars.len()).collect();
    for i in (1..indices.len()).rev() {
        let j = (prng.next_u64() % ((i + 1) as u64)) as usize;
        indices.swap(i, j);
    }
    let selected_jars: Vec<PathBuf> = indices
        .into_iter()
        .skip(opts.offset)
        .take(sample_count)
        .map(|idx| all_jars[idx].clone())
        .collect();

    println!(" [SAMPLE] Selected {} games deterministically using seed {}.", selected_jars.len(), seed);
    println!("------------------------------------------------------------");

    let total_start = Instant::now();
    let num_jobs = opts.jobs.max(1).min(selected_jars.len().max(1));
    println!(" [WORKERS] Running with {} parallel worker thread(s).", num_jobs);

    struct BatchAcc {
        records: Vec<BatchGameRecord>,
        full_gameplay_passes: usize,
        menu_reached_passes: usize,
        splash_loop_suspicious: usize,
        silent_exception_failures: usize,
        hard_anomalies: usize,
        load_errors: usize,
        panics: usize,
        total_ticks: usize,
        total_instructions: u64,
        unique_clusters: BTreeSet<String>,
    }

    let acc = std::sync::Mutex::new(BatchAcc {
        records: Vec::new(),
        full_gameplay_passes: 0,
        menu_reached_passes: 0,
        splash_loop_suspicious: 0,
        silent_exception_failures: 0,
        hard_anomalies: 0,
        load_errors: 0,
        panics: 0,
        total_ticks: 0,
        total_instructions: 0,
        unique_clusters: BTreeSet::new(),
    });
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let stop_flag = std::sync::atomic::AtomicBool::new(false);

    std::thread::scope(|s| {
        for _ in 0..num_jobs {
            s.spawn(|| {
                loop {
                    if stop_flag.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    let idx = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if idx >= selected_jars.len() {
                        break;
                    }
                    let jar_path = &selected_jars[idx];
                    let game_num = idx + 1;
                    let game_id = jar_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("game")
                        .to_string();

                    let game_seed = seed.wrapping_add((idx as u64).wrapping_mul(7919));

                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        if opts.use_explorer {
                            run_single_explore_game(jar_path, game_seed, ticks_per_game, crashes_dir)
                        } else {
                            run_single_fuzz_game(jar_path, game_seed, ticks_per_game, crashes_dir)
                        }
                    }));

                    let record = match res {
                        Ok(Ok(mut rec)) => {
                            rec.index = game_num;
                            rec
                        }
                        Ok(Err(load_err)) => BatchGameRecord {
                            index: game_num,
                            game_id: game_id.clone(),
                            jar_path: jar_path.to_string_lossy().to_string(),
                            verdict: SentinelVerdict::LoadError,
                            ticks_executed: 0,
                            max_non_black_pixels: 0,
                            screen_coverage_pct: 0.0,
                            unique_scenes: 0,
                            causal_reactions: 0,
                            causal_probes: 0,
                            swallowed_critical_exceptions: 0,
                            swallowed_classes: Vec::new(),
                            audio_energy: 0.0,
                            silent_audio: false,
                            instructions: 0,
                            events_injected: 0,
                            patterns_triggered: 0,
                            elapsed_secs: 0.0,
                            ticks_per_sec: 0.0,
                            anomaly_kind: Some("LoadError".to_string()),
                            anomaly_detail: Some(load_err),
                            flags: vec!["LOAD_ERROR".to_string()],
                            replay_file: None,
                            screen_width: 240,
                            screen_height: 320,
                            vendor_stubs: Vec::new(),
                            coverage_edges: 0,
                            unhandled_apis: Vec::new(),
                            vm_errors: 0,
                            last_vm_error: None,
                            uncaught_exceptions: 0,
                        },
                        Err(panic_payload) => {
                            let panic_msg = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                                s.to_string()
                            } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                                s.clone()
                            } else {
                                "Box<Any> panic without text".to_string()
                            };

                            let crash_path = Path::new(crashes_dir).join(format!(
                                "{}_panic_seed_{}.json",
                                sanitize_stem(&game_id),
                                game_seed
                            ));
                            let panic_log = ReplayLog {
                                game_id: game_id.clone(),
                                jar_path: jar_path.to_string_lossy().to_string(),
                                seed: game_seed,
                                total_ticks: 0,
                                anomaly: Some(AnomalyReport {
                                    tick: 0,
                                    kind: AnomalyKind::HostCrash {
                                        error: format!("Host panic: {}", panic_msg),
                                    },
                                    total_instructions: 0,
                                    active_threads: 0,
                                    summary: format!("Host panic: {}", panic_msg),
                                    debug_context: None,
                                }),
                                events: Vec::new(),
                            };
                            if let Ok(json) = serde_json::to_string_pretty(&panic_log) {
                                let _ = fs::create_dir_all(crashes_dir);
                                let _ = fs::write(&crash_path, json);
                            }

                            BatchGameRecord {
                                index: game_num,
                                game_id: game_id.clone(),
                                jar_path: jar_path.to_string_lossy().to_string(),
                                verdict: SentinelVerdict::Panic,
                                ticks_executed: 0,
                                max_non_black_pixels: 0,
                                screen_coverage_pct: 0.0,
                                unique_scenes: 0,
                                causal_reactions: 0,
                                causal_probes: 0,
                                swallowed_critical_exceptions: 0,
                                swallowed_classes: Vec::new(),
                                audio_energy: 0.0,
                                silent_audio: false,
                                instructions: 0,
                                events_injected: 0,
                                patterns_triggered: 0,
                                elapsed_secs: 0.0,
                                ticks_per_sec: 0.0,
                                anomaly_kind: Some("HostPanic".to_string()),
                                anomaly_detail: Some(panic_msg),
                                flags: vec!["HOST_PANIC".to_string()],
                                replay_file: Some(crash_path.to_string_lossy().to_string()),
                                screen_width: 240,
                                screen_height: 320,
                                vendor_stubs: Vec::new(),
                                coverage_edges: 0,
                                unhandled_apis: Vec::new(),
                                vm_errors: 0,
                                last_vm_error: None,
                                uncaught_exceptions: 0,
                            }
                        }
                    };

                    let mut st = acc.lock().unwrap();
                    match record.verdict {
                        SentinelVerdict::FullGameplayPass => st.full_gameplay_passes += 1,
                        SentinelVerdict::MenuReachedPass => st.menu_reached_passes += 1,
                        SentinelVerdict::SplashLoopSuspicious => st.splash_loop_suspicious += 1,
                        SentinelVerdict::SilentExceptionFailure => {
                            st.silent_exception_failures += 1
                        }
                        SentinelVerdict::HardAnomaly => st.hard_anomalies += 1,
                        SentinelVerdict::LoadError => st.load_errors += 1,
                        SentinelVerdict::Panic => st.panics += 1,
                    }
                    st.total_ticks += record.ticks_executed;
                    st.total_instructions += record.instructions;
                    if let Some(cluster_key) = classify_crash_cluster(&record) {
                        st.unique_clusters.insert(cluster_key);
                    }

                    let verdict_str = match record.verdict {
                        SentinelVerdict::FullGameplayPass => "\x1b[32m[FULL_PASS]\x1b[0m",
                        SentinelVerdict::MenuReachedPass => "\x1b[36m[MENU_PASS]\x1b[0m",
                        SentinelVerdict::SplashLoopSuspicious => "\x1b[33m[SPLASH_LOOP]\x1b[0m",
                        SentinelVerdict::SilentExceptionFailure => "\x1b[35m[SILENT_EXC]\x1b[0m",
                        SentinelVerdict::HardAnomaly => "\x1b[31m[HARD_ANOM]\x1b[0m",
                        SentinelVerdict::LoadError => "\x1b[34m[LOAD_ERR]\x1b[0m",
                        SentinelVerdict::Panic => "\x1b[41m[PANIC]\x1b[0m",
                    };

                    let detail_str = if let Some(ref anom) = record.anomaly_kind {
                        format!(" -> {}", anom)
                    } else {
                        let flags_str = if record.flags.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", record.flags.join(", "))
                        };
                        format!(
                            " | scenes: {} | react: {}/{} | exc: {} | {} px ({:.0}%){}",
                            record.unique_scenes,
                            record.causal_reactions,
                            record.causal_probes,
                            record.swallowed_critical_exceptions,
                            record.max_non_black_pixels,
                            record.screen_coverage_pct,
                            flags_str
                        )
                    };

                    println!(
                        " [{:02}/{:02}] {:12} {:30} (ticks: {:04}){}",
                        game_num,
                        sample_count,
                        verdict_str,
                        truncate_str(&record.game_id, 30),
                        record.ticks_executed,
                        detail_str
                    );

                    st.records.push(record);

                    let bugs_found =
                        st.hard_anomalies + st.silent_exception_failures + st.panics;
                    if let Some(limit) = opts.stop_on_bugs {
                        if limit > 0
                            && bugs_found >= limit
                            && !stop_flag.swap(true, std::sync::atomic::Ordering::Relaxed)
                        {
                            println!(
                                " [EARLY STOP] Reached bug threshold ({}/{} bugs) after {}/{} games (offset={}).",
                                bugs_found,
                                limit,
                                st.records.len(),
                                selected_jars.len(),
                                opts.offset
                            );
                        }
                    }
                    if let Some(cluster_limit) = opts.stop_on_clusters {
                        if cluster_limit > 0
                            && st.unique_clusters.len() >= cluster_limit
                            && !stop_flag.swap(true, std::sync::atomic::Ordering::Relaxed)
                        {
                            println!(
                                " [EARLY STOP] Reached unique cluster threshold ({}/{} clusters) after {}/{} games (offset={}).",
                                st.unique_clusters.len(),
                                cluster_limit,
                                st.records.len(),
                                selected_jars.len(),
                                opts.offset
                            );
                        }
                    }
                }
            });
        }
    });

    let mut acc = acc.into_inner().unwrap();
    acc.records.sort_by_key(|r| r.index);
    let records = acc.records;
    let full_gameplay_passes = acc.full_gameplay_passes;
    let menu_reached_passes = acc.menu_reached_passes;
    let splash_loop_suspicious = acc.splash_loop_suspicious;
    let silent_exception_failures = acc.silent_exception_failures;
    let hard_anomalies = acc.hard_anomalies;
    let load_errors = acc.load_errors;
    let panics = acc.panics;
    let total_ticks = acc.total_ticks;
    let total_instructions = acc.total_instructions;

    let total_elapsed = total_start.elapsed().as_secs_f64();

    let mut api_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut exc_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut vm_error_games: Vec<(String, String)> = Vec::new();
    let mut total_coverage_edges = 0usize;
    let mut total_vm_errors = 0u64;
    let mut total_uncaught_exceptions = 0u64;

    for r in &records {
        total_coverage_edges += r.coverage_edges;
        total_vm_errors += r.vm_errors;
        total_uncaught_exceptions += r.uncaught_exceptions;
        if let Some(ref vm_err) = r.last_vm_error {
            vm_error_games.push((r.game_id.clone(), vm_err.clone()));
        }
        let uniq_apis: BTreeSet<&String> = r.unhandled_apis.iter().collect();
        for api in uniq_apis {
            *api_counts.entry(api.clone()).or_insert(0) += 1;
        }
        let uniq_excs: BTreeSet<&String> = r.swallowed_classes.iter().collect();
        for cls in uniq_excs {
            *exc_counts.entry(cls.clone()).or_insert(0) += 1;
        }
    }

    let mut top_unhandled_apis: Vec<(String, usize)> = api_counts.into_iter().collect();
    top_unhandled_apis.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_unhandled_apis.truncate(25);

    let mut top_swallowed_exceptions: Vec<(String, usize)> = exc_counts.into_iter().collect();
    top_swallowed_exceptions.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_swallowed_exceptions.truncate(15);

    let mut cluster_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in &records {
        if let Some(cluster) = classify_crash_cluster(r) {
            cluster_map.entry(cluster).or_default().push(r.game_id.clone());
        }
    }
    let mut crash_clusters: Vec<(String, usize, Vec<String>)> = cluster_map
        .into_iter()
        .map(|(sig, mut games)| {
            let cnt = games.len();
            games.truncate(6);
            (sig, cnt, games)
        })
        .collect();
    crash_clusters.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    crash_clusters.truncate(20);

    let total_sampled = records.len().max(1);
    let summary = BatchFuzzSummary {
        total_sampled: records.len(),
        full_gameplay_passes,
        menu_reached_passes,
        splash_loop_suspicious,
        silent_exception_failures,
        hard_anomalies,
        load_errors,
        panics,
        total_ticks,
        total_instructions,
        total_elapsed_secs: total_elapsed,
        records,
        total_coverage_edges,
        total_vm_errors,
        total_uncaught_exceptions,
        top_unhandled_apis,
        top_swallowed_exceptions,
        vm_error_games,
        crash_clusters,
    };

    let _ = total_sampled;
    println!("============================================================");
    println!(" 📊 [CHAOS MONKEY SENTINEL 2.0 BATCH SUMMARY]");
    let denom = summary.total_sampled.max(1) as f64;
    println!(" Total Games Tested: {}", summary.total_sampled);
    println!("   🌟 FULL_GAMEPLAY_PASS:        {} ({:.1}%)", summary.full_gameplay_passes, (summary.full_gameplay_passes as f64 / denom) * 100.0);
    println!("   🎮 MENU_REACHED_PASS:         {} ({:.1}%)", summary.menu_reached_passes, (summary.menu_reached_passes as f64 / denom) * 100.0);
    println!("   ⚠️  SPLASH_LOOP_SUSPICIOUS:    {} ({:.1}%)", summary.splash_loop_suspicious, (summary.splash_loop_suspicious as f64 / denom) * 100.0);
    println!("   🔇 SILENT_EXCEPTION_FAILURE:  {} ({:.1}%)", summary.silent_exception_failures, (summary.silent_exception_failures as f64 / denom) * 100.0);
    println!("   🚨 HARD_ANOMALIES (Crashes):   {} ({:.1}%)", summary.hard_anomalies, (summary.hard_anomalies as f64 / denom) * 100.0);
    println!("   ℹ️  LOAD ERRORS:               {} ({:.1}%)", summary.load_errors, (summary.load_errors as f64 / denom) * 100.0);
    println!("   💥 HOST PANICS:                {} ({:.1}%)", summary.panics, (summary.panics as f64 / denom) * 100.0);
    println!(" Total Ticks Simulated:  {} ({:.1} avg ticks/s)", summary.total_ticks, summary.total_ticks as f64 / total_elapsed.max(0.001));
    println!(" Total VM Instructions:  {} | Coverage Edges: {} | VM Errors: {} | Uncaught Thr: {}",
        summary.total_instructions, summary.total_coverage_edges, summary.total_vm_errors, summary.total_uncaught_exceptions);
    if !summary.top_unhandled_apis.is_empty() {
        println!(" --- Top Unhandled Native APIs (by ROM count) ---");
        for (sig, cnt) in summary.top_unhandled_apis.iter().take(10) {
            println!("   [{:02} ROMs] {}", cnt, sig);
        }
    }
    if !summary.crash_clusters.is_empty() {
        println!(" --- Top Crash Clusters ---");
        for (sig, cnt, examples) in summary.crash_clusters.iter().take(8) {
            println!("   [{:02} ROMs] {} -> [{}]", cnt, sig, examples.join(", "));
        }
    }
    if !summary.vm_error_games.is_empty() {
        println!(" --- Fatal VM Errors ---");
        for (gid, err) in &summary.vm_error_games {
            println!("   {} -> {}", gid, err);
        }
    }
    println!("============================================================");

    if opts.write_reports {
        let md_path = report_md_path.unwrap_or("reports/batch_fuzz_report.md");
        if let Err(e) = write_markdown_report(&summary, md_path) {
            eprintln!("[WARN] Failed to write Markdown report to {}: {}", md_path, e);
        } else {
            println!(" [REPORT] Full Markdown analysis saved to: {}", md_path);
        }

        let json_path = Path::new(md_path).with_extension("json");
        if let Some(parent) = json_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json_str) = serde_json::to_string_pretty(&summary) {
            let _ = fs::write(&json_path, json_str);
            println!(" [REPORT] Structured JSON summary saved to: {}", json_path.display());
        }
    }

    Ok(summary)
}

fn run_single_fuzz_game(
    jar_path: &Path,
    seed: u64,
    target_ticks: usize,
    crashes_dir: &str,
) -> Result<BatchGameRecord, String> {
    let jar_bytes = fs::read(jar_path)
        .map_err(|e| format!("Read error: {}", e))?;

    let game_id = jar_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("game")
        .to_string();

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.set_whitebox_enabled(true);

    // Check for optional companion .jad descriptor
    let jad_candidate = jar_path.with_extension("jad");
    if jad_candidate.exists() {
        if let Ok(jad_content) = fs::read_to_string(&jad_candidate) {
            emu.load_jad_str(&jad_content);
        }
    }

    let fname = jar_path.file_name().and_then(|s| s.to_str());
    emu.load_jar_with_filename(&jar_bytes, fname)
        .map_err(|e| format!("MIDlet load failed: {}", e))?;

    let mut agent = ChaosAgent::new(seed);
    let mut sentinel = AnomalySentinel::new();
    let mut recorder = ReplayRecorder::new(game_id.clone(), jar_path.to_string_lossy().to_string(), seed);

    let t_start = Instant::now();
    let mut detected_anomaly: Option<AnomalyReport> = None;
    let mut audio_buf = vec![0.0f32; 2048];
    let mut saved_replay_path: Option<String> = None;
    let mut max_non_black = 0usize;
    let mut executed_ticks = 0usize;

    for tick in 1..=target_ticks {
        executed_ticks = tick;
        agent.step_with_sentinel(tick, &mut emu, &mut recorder, &mut sentinel);

        emu.tick(16.66667);

        // Track frame rendering coverage
        let non_black = emu
            .context
            .framebuffer
            .iter()
            .filter(|&&p| (p & 0x00FFFFFF) != 0)
            .count();
        if non_black > max_non_black {
            max_non_black = non_black;
        }

        let num_samples = emu.read_audio_samples(&mut audio_buf);
        let audio_slice = &audio_buf[..num_samples];

        if let Some(anomaly) = sentinel.check_tick(tick, &mut emu, audio_slice) {
            // Save replay
            let _ = fs::create_dir_all(crashes_dir);
            let filename = format!("{}_seed_{}.json", sanitize_stem(&game_id), seed);
            let path = Path::new(crashes_dir).join(filename);

            let log = ReplayLog {
                game_id: game_id.clone(),
                jar_path: jar_path.to_string_lossy().to_string(),
                seed,
                total_ticks: tick,
                anomaly: Some(anomaly.clone()),
                events: recorder.events.clone(),
            };

            if let Ok(json) = serde_json::to_string_pretty(&log) {
                let _ = fs::write(&path, json);
                saved_replay_path = Some(path.to_string_lossy().to_string());
            }

            detected_anomaly = Some(anomaly);
            break;
        }

        let has_pending_timers = emu.context.timers.active_tasks_count() > 0;
        let has_active_ui = emu.context.current_displayable.is_some();
        let has_pending_ui = !emu.context.ui_queue.is_empty();
        let is_destroyed = !emu.is_running;
        if is_destroyed || (emu.scheduler.active_thread_count() == 0 && !has_pending_timers && !has_active_ui && !has_pending_ui && tick > 10) {
            // Natural termination
            break;
        }
    }

    let elapsed = t_start.elapsed().as_secs_f64();
    let total_px =
        (emu.context.screen_width as usize * emu.context.screen_height as usize).max(1) as f64;
    let coverage_pct = (max_non_black as f64 / total_px) * 100.0;
    let tps = executed_ticks as f64 / elapsed.max(0.001);

    let (verdict, flags) = sentinel.evaluate_verdict(&emu, executed_ticks, &detected_anomaly);
    let silent_audio = flags.iter().any(|f| f == "FLAG_SILENT_AUDIO");

    let (anom_kind, anom_detail) = if let Some(ref a) = detected_anomaly {
        (Some(format!("{:?}", a.kind)), Some(a.summary.clone()))
    } else if verdict == SentinelVerdict::HardAnomaly && flags.iter().any(|f| f == "BLACK_SCREEN") {
        (
            Some("BlackScreen".to_string()),
            Some(format!(
                "Low coverage black screen: max {} non-black px after {} ticks",
                max_non_black, executed_ticks
            )),
        )
    } else {
        (None, None)
    };

    let (unhandled_apis, vendor_stubs) = collect_unhandled_and_vendor_stubs(&emu);

    Ok(BatchGameRecord {
        index: 0,
        game_id,
        jar_path: jar_path.to_string_lossy().to_string(),
        verdict,
        ticks_executed: executed_ticks,
        max_non_black_pixels: max_non_black,
        screen_coverage_pct: coverage_pct,
        unique_scenes: sentinel.unique_scene_hashes.len(),
        causal_reactions: sentinel.causal_input_reactions,
        causal_probes: sentinel.causal_probes_sent,
        swallowed_critical_exceptions: sentinel.critical_swallowed_exceptions,
        swallowed_classes: sentinel.caught_exception_classes,
        audio_energy: sentinel.total_audio_energy,
        silent_audio,
        instructions: emu.scheduler.total_instructions(),
        events_injected: agent.total_events_sent,
        patterns_triggered: agent.patterns_triggered,
        elapsed_secs: elapsed,
        ticks_per_sec: tps,
        anomaly_kind: anom_kind,
        anomaly_detail: anom_detail,
        flags,
        replay_file: saved_replay_path,
        screen_width: emu.context.screen_width,
        screen_height: emu.context.screen_height,
        vendor_stubs,
        coverage_edges: emu.coverage_edge_count(),
        unhandled_apis,
        vm_errors: emu.context.exception_telemetry.vm_errors_count,
        last_vm_error: emu.context.exception_telemetry.last_vm_error.clone(),
        uncaught_exceptions: emu.context.exception_telemetry.guest_exceptions_uncaught,
    })
}

fn extract_vendor_stubs(unhandled_apis: &[String]) -> Vec<String> {
    unhandled_apis
        .iter()
        .filter(|m| {
            let s = m.to_lowercase();
            s.contains("nokia")
                || s.contains("siemens")
                || s.contains("motorola")
                || s.contains("samsung")
                || s.contains("sony")
                || s.contains("vodafone")
                || s.contains("m3g")
                || s.contains("micro3d")
        })
        .cloned()
        .collect()
}

fn classify_crash_cluster(r: &BatchGameRecord) -> Option<String> {
    if !matches!(
        r.verdict,
        SentinelVerdict::SilentExceptionFailure
            | SentinelVerdict::HardAnomaly
            | SentinelVerdict::Panic
    ) {
        return None;
    }

    let unhandled_pairs: Vec<(String, u64)> =
        r.unhandled_apis.iter().map(|s| (s.clone(), 1)).collect();

    let kind_str = r.anomaly_kind.as_deref().unwrap_or("");
    let reconstructed_kind = if kind_str.starts_with("FatalGuestException") {
        let exc_cls = kind_str
            .split("exception_class: \"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .unwrap_or("Exception")
            .to_string();
        Some(AnomalyKind::FatalGuestException {
            exception_class: exc_cls,
            message: r.anomaly_detail.clone().unwrap_or_default(),
        })
    } else if kind_str.starts_with("DeadlockOrInfiniteLoop") {
        Some(AnomalyKind::DeadlockOrInfiniteLoop {
            details: r
                .anomaly_detail
                .clone()
                .unwrap_or_else(|| kind_str.to_string()),
        })
    } else if kind_str.starts_with("VisualFreeze") {
        Some(AnomalyKind::VisualFreeze {
            ssim: 1.0,
            frozen_ticks: r.ticks_executed,
        })
    } else if kind_str.starts_with("BlackScreen") || r.flags.iter().any(|f| f == "BLACK_SCREEN") {
        Some(AnomalyKind::BlackScreen {
            ticks_count: r.ticks_executed,
        })
    } else if kind_str.starts_with("AudioAnomaly") {
        Some(AnomalyKind::AudioAnomaly {
            details: r
                .anomaly_detail
                .clone()
                .unwrap_or_else(|| kind_str.to_string()),
        })
    } else if kind_str.starts_with("HeapLeak") {
        Some(AnomalyKind::HeapLeak {
            live_objects: 0,
            freed_by_gc: 0,
        })
    } else if kind_str.starts_with("HostCrash") {
        Some(AnomalyKind::HostCrash {
            error: r
                .anomaly_detail
                .clone()
                .unwrap_or_else(|| kind_str.to_string()),
        })
    } else if kind_str.starts_with("SilentExceptionLoop") {
        Some(AnomalyKind::SilentExceptionLoop {
            count: r.swallowed_critical_exceptions,
            classes: r.swallowed_classes.clone(),
        })
    } else {
        None
    };

    let reconstructed_report = reconstructed_kind.map(|kind| AnomalyReport {
        tick: r.ticks_executed,
        kind,
        total_instructions: r.instructions,
        active_threads: 0,
        summary: r.anomaly_detail.clone().unwrap_or_default(),
        debug_context: None,
    });

    let host_panic = if r.verdict == SentinelVerdict::Panic {
        Some(r.anomaly_detail.as_deref().unwrap_or("host panic"))
    } else {
        None
    };

    let cls = classify_root_cause(&ClassificationInput {
        verdict: r.verdict,
        wall_timeout: false,
        load_error: None,
        host_panic,
        anomaly: reconstructed_report.as_ref(),
        unhandled_natives: &unhandled_pairs,
        last_native_call: None,
        last_uncaught_exception: r.last_vm_error.as_deref(),
        swallowed_classes: &r.swallowed_classes,
        audio_api_invoked: r.silent_audio,
        audio_energy: r.audio_energy,
        rms_errors: 0,
    });

    Some(cls.root_cause_key)
}

fn collect_unhandled_and_vendor_stubs(emu: &J2meEmulator) -> (Vec<String>, Vec<String>) {
    let wb_snap = emu.whitebox_snapshot();
    let mut unhandled_set: BTreeSet<String> = emu.context.unhandled_natives.iter().cloned().collect();
    for rec in &wb_snap.recent_unhandled_apis {
        unhandled_set.insert(rec.signature.clone());
    }
    let unhandled_apis: Vec<String> = unhandled_set.into_iter().collect();
    let vendor_stubs = extract_vendor_stubs(&unhandled_apis);
    (unhandled_apis, vendor_stubs)
}

fn run_single_explore_game(
    jar_path: &Path,
    seed: u64,
    target_ticks: usize,
    crashes_dir: &str,
) -> Result<BatchGameRecord, String> {
    let jar_bytes = fs::read(jar_path).map_err(|e| format!("Read error: {}", e))?;
    let game_id = jar_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("game")
        .to_string();

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.set_whitebox_enabled(true);
    let jad_candidate = jar_path.with_extension("jad");
    if jad_candidate.exists() {
        if let Ok(jad_content) = fs::read_to_string(&jad_candidate) {
            emu.load_jad_str(&jad_content);
        }
    }
    let fname = jar_path.file_name().and_then(|s| s.to_str());
    emu.load_jar_with_filename(&jar_bytes, fname)
        .map_err(|e| format!("MIDlet load failed: {}", e))?;

    let t_start = Instant::now();
    let cfg = ExplorerConfig {
        budget_ticks: target_ticks,
        seed,
        strategy: ExploreStrategy::BugHunter,
        crashes_dir: Some(PathBuf::from(crashes_dir)),
        game_id: game_id.clone(),
        jar_path: jar_path.to_string_lossy().to_string(),
        ..Default::default()
    };
    let summary = explore_emulator(&mut emu, &cfg)?;
    let elapsed = t_start.elapsed().as_secs_f64();

    let total_px =
        (emu.context.screen_width as usize * emu.context.screen_height as usize).max(1) as f64;
    let max_non_black = summary.max_non_black_pixels;
    let mut unhandled_set: BTreeSet<String> = summary.unhandled_apis.into_iter().collect();
    let (ctx_unhandled, _) = collect_unhandled_and_vendor_stubs(&emu);
    unhandled_set.extend(ctx_unhandled);
    let unhandled_apis: Vec<String> = unhandled_set.into_iter().collect();
    let vendor_stubs = extract_vendor_stubs(&unhandled_apis);

    let mut flags = Vec::new();
    if !unhandled_apis.is_empty() {
        flags.push(format!("UNHANDLED_APIS:{}", unhandled_apis.len()));
    }
    let silent_audio = summary.audio_api_invoked && summary.audio_energy < 1e-6;
    if silent_audio {
        flags.push("FLAG_SILENT_AUDIO".to_string());
    }

    let primary_anom = summary.detected_anomalies.first();
    let (anom_kind, anom_detail) = if let Some(a) = primary_anom {
        (Some(format!("{:?}", a.kind)), Some(a.summary.clone()))
    } else if summary.verdict == SentinelVerdict::HardAnomaly && max_non_black < 500 {
        flags.push("BLACK_SCREEN".to_string());
        (
            Some("BlackScreen".to_string()),
            Some(format!(
                "Low coverage black screen: max {} non-black px after {} ticks",
                max_non_black, summary.ticks_executed
            )),
        )
    } else {
        (None, None)
    };

    Ok(BatchGameRecord {
        index: 0,
        game_id,
        jar_path: jar_path.to_string_lossy().to_string(),
        verdict: summary.verdict,
        ticks_executed: summary.ticks_executed,
        max_non_black_pixels: max_non_black,
        screen_coverage_pct: ((max_non_black as f64 / total_px) * 100.0).min(100.0),
        unique_scenes: summary.unique_scenes,
        causal_reactions: summary.causal_reactions,
        causal_probes: summary.branches_explored,
        swallowed_critical_exceptions: summary.swallowed_critical_exceptions,
        swallowed_classes: summary.swallowed_classes,
        audio_energy: summary.audio_energy,
        silent_audio,
        instructions: summary.total_instructions,
        events_injected: summary.prioritized_start_commands + summary.causal_reactions,
        patterns_triggered: summary.branches_explored,
        elapsed_secs: elapsed,
        ticks_per_sec: summary.ticks_executed as f64 / elapsed.max(0.001),
        anomaly_kind: anom_kind,
        anomaly_detail: anom_detail,
        flags,
        replay_file: summary
            .saved_replay_path
            .map(|p| p.to_string_lossy().to_string()),
        screen_width: emu.context.screen_width,
        screen_height: emu.context.screen_height,
        vendor_stubs,
        coverage_edges: summary.final_coverage_edges,
        unhandled_apis,
        vm_errors: summary.vm_errors,
        last_vm_error: summary.last_vm_error,
        uncaught_exceptions: summary.uncaught_exceptions,
    })
}

fn write_markdown_report(summary: &BatchFuzzSummary, file_path: &str) -> std::io::Result<()> {
    if let Some(parent) = Path::new(file_path).parent() {
        fs::create_dir_all(parent)?;
    }

    let mut md = String::new();
    md.push_str("# 🐵 Chaos Monkey Sentinel 2.0: Batch Fuzzing Report\n\n");
    md.push_str(&format!("* **Generated At:** {}\n", chrono_timestamp()));
    md.push_str(&format!("* **Total Games Tested:** {}\n", summary.total_sampled));
    md.push_str(&format!("* **Total Emulated Ticks:** {}\n", summary.total_ticks));
    md.push_str(&format!("* **Total VM Bytecode Instructions:** {}\n", summary.total_instructions));
    md.push_str(&format!("* **Elapsed Run Time:** {:.2}s\n\n", summary.total_elapsed_secs));

    let total_denom = summary.total_sampled.max(1) as f64;
    md.push_str("## 1. Multi-Dimensional Verdict Matrix\n\n");
    md.push_str("| Verdict Classification | Count | Percentage | Description |\n");
    md.push_str("|---|---|---|---|\n");
    md.push_str(&format!("| **🌟 FULL_GAMEPLAY_PASS** | **{}** | **{:.1}%** | $\\ge 3$ visual phases, proven causal input response, clean runtime |\n", summary.full_gameplay_passes, (summary.full_gameplay_passes as f64 / total_denom) * 100.0));
    md.push_str(&format!("| **🎮 MENU_REACHED_PASS** | **{}** | **{:.1}%** | $\\ge 2$ visual phases or reactive menu, awaiting longer navigation |\n", summary.menu_reached_passes, (summary.menu_reached_passes as f64 / total_denom) * 100.0));
    md.push_str(&format!("| **⚠️ SPLASH_LOOP_SUSPICIOUS** | **{}** | **{:.1}%** | *False Negative Risk:* $< 3$ scenes & zero input reaction (stuck on splash) |\n", summary.splash_loop_suspicious, (summary.splash_loop_suspicious as f64 / total_denom) * 100.0));
    md.push_str(&format!("| **🔇 SILENT_EXCEPTION_FAILURE** | **{}** | **{:.1}%** | *False Negative Risk:* $> 50$ critical exceptions swallowed in `try-catch` |\n", summary.silent_exception_failures, (summary.silent_exception_failures as f64 / total_denom) * 100.0));
    md.push_str(&format!("| **🚨 HARD_ANOMALIES** | **{}** | **{:.1}%** | Deadlock, freeze, black screen, uncaught crash |\n", summary.hard_anomalies, (summary.hard_anomalies as f64 / total_denom) * 100.0));
    md.push_str(&format!("| **ℹ️ LOAD ERRORS** | **{}** | **{:.1}%** | Corrupted JAR or bad manifest |\n", summary.load_errors, (summary.load_errors as f64 / total_denom) * 100.0));
    md.push_str(&format!("| **💥 HOST PANICS** | **{}** | **{:.1}%** | Isolated host emulator panic |\n\n", summary.panics, (summary.panics as f64 / total_denom) * 100.0));

    md.push_str("## 2. Emulation Bug-Hunting Hotspots\n\n");
    if !summary.top_unhandled_apis.is_empty() {
        md.push_str("### Top Unhandled Native APIs\n| ROMs | Native API Signature |\n|---|---|\n");
        for (sig, cnt) in &summary.top_unhandled_apis {
            md.push_str(&format!("| {} | `{}` |\n", cnt, sig));
        }
        md.push('\n');
    }
    if !summary.vm_error_games.is_empty() {
        md.push_str("### Fatal VM Execution Errors\n| Game ID | Error |\n|---|---|\n");
        for (gid, err) in &summary.vm_error_games {
            md.push_str(&format!("| `{}` | `{}` |\n", gid, err));
        }
        md.push('\n');
    }
    if !summary.crash_clusters.is_empty() {
        md.push_str("### Crash & Failure Clusters (Deduplicated Root Causes)\n| ROMs | Root Cluster | Sample ROMs |\n|---|---|---|\n");
        for (sig, cnt, examples) in &summary.crash_clusters {
            md.push_str(&format!("| {} | `{}` | {} |\n", cnt, sig, examples.join(", ")));
        }
        md.push('\n');
    }

    md.push_str("## 3. Replay Instructions for Captured Anomalies\n\n");
    md.push_str("To deterministically reproduce any detected crash or anomaly, run:\n");
    md.push_str("```bash\n");
    md.push_str("cargo run --release -p j2me-cli -- replay --file <path_to_replay_json>\n");
    md.push_str("```\n\n");

    md.push_str("## 3. Detailed Results Table\n\n");
    md.push_str("| # | Game ID | Verdict | Ticks | Scenes | Causal React | Swallowed Exc | Audio | Max Px | Cov | TPS | Instructions | Flags / Notes | Replay |\n");
    md.push_str("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");

    for r in &summary.records {
        let v_icon = match r.verdict {
            SentinelVerdict::FullGameplayPass => "🌟 FULL_PASS",
            SentinelVerdict::MenuReachedPass => "🎮 MENU_PASS",
            SentinelVerdict::SplashLoopSuspicious => "⚠️ SPLASH_LOOP",
            SentinelVerdict::SilentExceptionFailure => "🔇 SILENT_EXC",
            SentinelVerdict::HardAnomaly => "🚨 HARD_ANOM",
            SentinelVerdict::LoadError => "ℹ️ LOAD_ERR",
            SentinelVerdict::Panic => "💥 PANIC",
        };

        let audio_str = if r.silent_audio {
            "🔇 SILENT"
        } else if r.audio_energy > 0.0 {
            "🔊 ACTIVE"
        } else {
            "⚪ NONE"
        };

        let notes = if !r.flags.is_empty() {
            r.flags.join(", ")
        } else if let Some(ref detail) = r.anomaly_detail {
            detail.clone()
        } else {
            "-".to_string()
        };

        let replay = r.replay_file.as_deref().unwrap_or("-");

        md.push_str(&format!(
            "| {} | `{}` | {} | {} | {} | {}/{} | {} | {} | {} | {:.1}% | {:.0} | {} | {} | `{}` |\n",
            r.index,
            r.game_id,
            v_icon,
            r.ticks_executed,
            r.unique_scenes,
            r.causal_reactions,
            r.causal_probes,
            r.swallowed_critical_exceptions,
            audio_str,
            r.max_non_black_pixels,
            r.screen_coverage_pct,
            r.ticks_per_sec,
            r.instructions,
            notes,
            replay
        ));
    }

    fs::write(file_path, md)
}

fn truncate_str(s: &str, max_len: usize) -> String {
    if s.len() <= max_len {
        s.to_string()
    } else {
        format!("{}...", &s[..max_len.saturating_sub(3)])
    }
}

fn chrono_timestamp() -> String {
    let now = std::time::SystemTime::now();
    let duration = now.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    format!("Unix Epoch +{}s", duration.as_secs())
}
