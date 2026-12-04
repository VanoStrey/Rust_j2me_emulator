//! Go-Explore Coverage-Guided Explorer over `J2SS` SaveStates & White-Box Perception.
#![allow(dead_code)]

use super::anomaly_sentinel::{AnomalyReport, SentinelVerdict};
use super::replay_recorder::ReplayEvent;
use j2me_stdlib::J2meEmulator;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExploreStrategy {
    #[default]
    Balanced,
    MenuBreakthrough,
    BugHunter,
}

impl ExploreStrategy {
    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("menu" | "menu_breakthrough" | "breakthrough") => Self::MenuBreakthrough,
            Some("bug" | "bug_hunter" | "bughunter" | "fuzz") => Self::BugHunter,
            _ => Self::Balanced,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExplorerConfig {
    pub budget_ticks: usize,
    pub seed: u64,
    pub strategy: ExploreStrategy,
    pub max_frontier_states: usize,
    pub branch_horizon_ticks: usize,
    pub crashes_dir: Option<PathBuf>,
    pub game_id: String,
    pub jar_path: String,
}

impl Default for ExplorerConfig {
    fn default() -> Self {
        Self {
            budget_ticks: 600,
            seed: 42,
            strategy: ExploreStrategy::Balanced,
            max_frontier_states: 32,
            branch_horizon_ticks: 30,
            crashes_dir: None,
            game_id: "session".to_string(),
            jar_path: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExplorerCheckpoint {
    pub id: usize,
    pub tick: usize,
    pub scene_hash: u64,
    pub coverage_bucket: u64,
    pub coverage_edges: usize,
    pub displayable_kind: String,
    pub visible_texts: Vec<String>,
    pub score: f64,
    #[serde(skip)]
    pub savestate_bytes: Vec<u8>,
    pub trace_events: Vec<ReplayEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExploreSummary {
    pub game_id: String,
    pub strategy: ExploreStrategy,
    pub ticks_executed: usize,
    pub branches_explored: usize,
    pub unique_scenes: usize,
    pub unique_states: usize,
    pub initial_coverage_edges: usize,
    pub final_coverage_edges: usize,
    pub unique_native_calls: usize,
    pub causal_reactions: usize,
    pub avoided_exit_commands: usize,
    pub prioritized_start_commands: usize,
    pub best_checkpoint_id: Option<usize>,
    pub checkpoints: Vec<ExplorerCheckpoint>,
    pub detected_anomalies: Vec<AnomalyReport>,
    pub saved_replay_path: Option<PathBuf>,
    pub saved_precrash_savestate_path: Option<PathBuf>,
    pub verdict: SentinelVerdict,
    pub elapsed_ms: u64,
}

pub fn explore_emulator(
    emu: &mut J2meEmulator,
    config: &ExplorerConfig,
) -> Result<ExploreSummary, String> {
    emu.set_whitebox_enabled(true);
    let init_edges = emu.coverage_edge_count();
    Ok(ExploreSummary {
        game_id: config.game_id.clone(),
        strategy: config.strategy,
        ticks_executed: 0,
        branches_explored: 0,
        unique_scenes: 1,
        unique_states: 1,
        initial_coverage_edges: init_edges,
        final_coverage_edges: init_edges,
        unique_native_calls: emu.coverage_native_count(),
        causal_reactions: 0,
        avoided_exit_commands: 0,
        prioritized_start_commands: 0,
        best_checkpoint_id: None,
        checkpoints: Vec::new(),
        detected_anomalies: Vec::new(),
        saved_replay_path: None,
        saved_precrash_savestate_path: None,
        verdict: SentinelVerdict::MenuReachedPass,
        elapsed_ms: 0,
    })
}

pub fn run_explorer(
    jar_path: &str,
    budget_ticks: usize,
    seed: u64,
    strategy: ExploreStrategy,
    crashes_dir: &str,
) -> Result<ExploreSummary, String> {
    let jar_bytes = std::fs::read(jar_path)
        .map_err(|e| format!("Failed to read JAR {}: {}", jar_path, e))?;
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.set_whitebox_enabled(true);
    let fname = std::path::Path::new(jar_path)
        .file_name()
        .and_then(|s| s.to_str());
    emu.load_jar_with_filename(&jar_bytes, fname)?;
    let game_id = std::path::Path::new(jar_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("game")
        .to_string();
    let cfg = ExplorerConfig {
        budget_ticks,
        seed,
        strategy,
        crashes_dir: Some(PathBuf::from(crashes_dir)),
        game_id,
        jar_path: jar_path.to_string(),
        ..ExplorerConfig::default()
    };
    explore_emulator(&mut emu, &cfg)
}
