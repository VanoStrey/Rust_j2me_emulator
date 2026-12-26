//! Go-Explore Coverage-Guided Explorer over `J2SS` SaveStates & White-Box Perception.
//!
//! Combines:
//! 1. **Frontier Archive (`FrontierCell`)** keyed by `(visual_scene_hash, ui_state_sig, coverage_bucket)`
//!    backed by compressed `J2SS` VM snapshots (`export_savestate` / `import_savestate`) and exact
//!    causal `trace_events` from tick 0 without rollback noise.
//! 2. **White-Box AI Player** reading `J2meEmulator::whitebox_snapshot()` to block `EXIT`/`STOP`
//!    softkeys & menu items (`avoided_exit_commands`), prioritize `Start`/`Play`/`OK`/`Yes` menus &
//!    dialogs (`prioritized_start_commands`), break through custom `Canvas` splash/menus, and drive
//!    sustained directional + action gameplay macros (`4..12` ticks).
//! 3. **Bug Hunter Triage** with tail/delta trace minimization, deterministic `ReplayLog` export
//!    (`<game_id>_explore_crash.json`), and pre-crash parent `J2SS` snapshot (`<game_id>_precrash.j2ss`).
#![allow(dead_code)]

use super::anomaly_sentinel::{
    compute_scene_hash, AnomalyKind, AnomalyReport, AnomalySentinel, SentinelVerdict,
};
use super::chaos_agent::DeterministicPrng;
use super::replay_recorder::{FuzzAction, ReplayEvent, ReplayLog, ReplayRecorder};
use crate::scenario::{
    sha256_bytes, DifferentialScenario, ScenarioInputEvent, ScenarioResolution,
};
use j2me_stdlib::bridge::context::ExceptionTelemetry;
use j2me_stdlib::{
    CommandInfo, EdgeCoverageBitmap, FrameTextEntry, J2meEmulator, UiSnapshot, WhiteBoxSnapshot,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

const TICK_STEP_MS: f64 = 16.66667;

const KEY_UP: i32 = -1;
const KEY_DOWN: i32 = -2;
const KEY_LEFT: i32 = -3;
const KEY_RIGHT: i32 = -4;
const KEY_FIRE: i32 = -5;
const KEY_SOFT1: i32 = -6;
const KEY_SOFT2: i32 = -7;
const KEY_VENDOR_SOFT1: i32 = -21;
const KEY_VENDOR_SOFT2: i32 = -22;

const KEY_NUM0: i32 = 48;
const KEY_NUM2: i32 = 50;
const KEY_NUM4: i32 = 52;
const KEY_NUM5: i32 = 53;
const KEY_NUM6: i32 = 54;
const KEY_NUM8: i32 = 56;
const KEY_STAR: i32 = 42;
const KEY_POUND: i32 = 35;

/// Composite Go-Explore state archive key: `(visual_scene_hash, ui_state_sig, coverage_bucket)`.
pub type CellKey = (u64, u64, u64);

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

/// Go-Explore frontier archive cell backed by a compressed `J2SS` VM snapshot.
#[derive(Debug, Clone)]
pub struct FrontierCell {
    pub id: usize,
    pub key: CellKey,
    pub savestate_bytes: Vec<u8>,
    pub trace_events: Vec<ReplayEvent>,
    pub tick: usize,
    pub visits: u32,
    pub stagnant_visits: u32,
    pub score: f64,
    pub coverage_edges: usize,
    pub new_edges_bonus: usize,
    pub non_black_pixels: usize,
    pub visual_entropy: f64,
    pub displayable_kind: String,
    pub visible_texts: Vec<String>,
    coverage_bitmap: EdgeCoverageBitmap,
    frame_texts: Vec<FrameTextEntry>,
    exception_telemetry: ExceptionTelemetry,
    consecutive_black_ticks: usize,
}

impl FrontierCell {
    pub fn to_checkpoint(&self) -> ExplorerCheckpoint {
        ExplorerCheckpoint {
            id: self.id,
            tick: self.tick,
            scene_hash: self.key.0,
            coverage_bucket: self.key.2,
            coverage_edges: self.coverage_edges,
            displayable_kind: self.displayable_kind.clone(),
            visible_texts: self.visible_texts.clone(),
            score: self.score,
            savestate_bytes: self.savestate_bytes.clone(),
            trace_events: self.trace_events.clone(),
        }
    }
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
    pub max_non_black_pixels: usize,
    pub audio_energy: f64,
    pub audio_api_invoked: bool,
    pub total_instructions: u64,
    pub unhandled_apis: Vec<String>,
    pub swallowed_critical_exceptions: u64,
    pub swallowed_classes: Vec<String>,
    pub vm_errors: u64,
    pub last_vm_error: Option<String>,
    pub uncaught_exceptions: u64,
}

#[derive(Default)]
struct BranchTelemetryCursor {
    base_vm_errs: u64,
    base_uncaught: u64,
    base_crit: u64,
    prev_instr: u64,
}

impl BranchTelemetryCursor {
    fn from_emu(emu: &J2meEmulator) -> Self {
        Self {
            base_vm_errs: emu.context.exception_telemetry.vm_errors_count,
            base_uncaught: emu.context.exception_telemetry.guest_exceptions_uncaught,
            base_crit: emu.context.exception_telemetry.critical_exceptions_caught,
            prev_instr: emu.scheduler.total_instructions(),
        }
    }
}

#[derive(Default)]
struct CrossBranchTelemetry {
    max_non_black_pixels: usize,
    audio_energy: f64,
    audio_api_invoked: bool,
    total_instructions: u64,
    unhandled_apis: std::collections::BTreeSet<String>,
    swallowed_classes: std::collections::BTreeSet<String>,
    swallowed_critical_exceptions: u64,
    vm_errors: u64,
    last_vm_error: Option<String>,
    uncaught_exceptions: u64,
}

impl CrossBranchTelemetry {
    fn observe_tick(
        &mut self,
        emu: &J2meEmulator,
        audio_slice: &[f32],
        non_black: usize,
        cursor: &mut BranchTelemetryCursor,
    ) {
        let cur_instr = emu.scheduler.total_instructions();
        let instr_delta = cur_instr.saturating_sub(cursor.prev_instr);
        cursor.prev_instr = cur_instr;
        self.total_instructions = self.total_instructions.saturating_add(instr_delta);
        if non_black > self.max_non_black_pixels {
            self.max_non_black_pixels = non_black;
        }
        self.audio_api_invoked |= emu.context.audio_api_invoked;
        for &s in audio_slice {
            self.audio_energy += (s as f64).abs();
        }
        for sig in &emu.context.unhandled_natives {
            self.unhandled_apis.insert(sig.clone());
        }
        if let Some(ref wb) = emu.context.whitebox {
            for rec in wb.recent_unhandled_apis() {
                self.unhandled_apis.insert(rec.signature);
            }
        }
        let tel = &emu.context.exception_telemetry;
        for cls in &tel.caught_exception_classes {
            self.swallowed_classes.insert(cls.clone());
        }
        if tel.last_vm_error.is_some() {
            self.last_vm_error = tel.last_vm_error.clone();
        }
        if tel.vm_errors_count > cursor.base_vm_errs {
            self.vm_errors = self
                .vm_errors
                .saturating_add(tel.vm_errors_count - cursor.base_vm_errs);
            cursor.base_vm_errs = tel.vm_errors_count;
        }
        if tel.guest_exceptions_uncaught > cursor.base_uncaught {
            self.uncaught_exceptions = self
                .uncaught_exceptions
                .saturating_add(tel.guest_exceptions_uncaught - cursor.base_uncaught);
            cursor.base_uncaught = tel.guest_exceptions_uncaught;
        }
        if tel.critical_exceptions_caught > cursor.base_crit {
            self.swallowed_critical_exceptions = self
                .swallowed_critical_exceptions
                .saturating_add(tel.critical_exceptions_caught - cursor.base_crit);
            cursor.base_crit = tel.critical_exceptions_caught;
        }
    }
}

/// Scheduled relative input event inside a single branch macro-action (`0 <= offset_tick < horizon`).
#[derive(Debug, Clone)]
pub(crate) struct ScheduledStepEvent {
    pub offset_tick: usize,
    pub action: FuzzAction,
}

/// Synthesized branch macro-action together with white-box telemetry counters.
#[derive(Debug, Clone)]
pub(crate) struct SynthesizedMacro {
    pub events: Vec<ScheduledStepEvent>,
    pub avoided_exits: usize,
    pub prioritized_starts: usize,
}

// ============================================================================
// 1. State Hashing, Entropy & Frontier Archive Management
// ============================================================================

#[inline]
fn fnv1a_mix_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[inline]
fn fnv1a_mix_u64(hash: u64, val: u64) -> u64 {
    fnv1a_mix_bytes(hash, &val.to_le_bytes())
}

/// Computes a deterministic UI signature that distinguishes `Displayable` kind, `List` cursor
/// `selected_index`, softkey bindings (`soft1`/`soft2`), attached commands, and drawn menu strings.
pub(crate) fn compute_ui_state_sig(ui: &UiSnapshot, frame_texts: &[FrameTextEntry]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    h = fnv1a_mix_bytes(h, ui.displayable_kind.as_bytes());
    h = fnv1a_mix_u64(h, 0xFF);

    if let Some(ref title) = ui.title {
        h = fnv1a_mix_bytes(h, title.trim().as_bytes());
    }
    h = fnv1a_mix_u64(h, ui.selected_index.unwrap_or(-1) as i64 as u64);
    h = fnv1a_mix_u64(h, ui.list_items.len() as u64);

    if let Some(sel) = ui.selected_index {
        if sel >= 0 {
            if let Some(item) = ui.list_items.get(sel as usize) {
                h = fnv1a_mix_bytes(h, item.trim().as_bytes());
            }
        }
    }

    if let Some(ref s1) = ui.soft1 {
        h = fnv1a_mix_u64(h, s1.command_type as u64);
        h = fnv1a_mix_bytes(h, s1.label.trim().as_bytes());
    } else {
        h = fnv1a_mix_u64(h, 0xDEAD_0001);
    }

    if let Some(ref s2) = ui.soft2 {
        h = fnv1a_mix_u64(h, s2.command_type as u64);
        h = fnv1a_mix_bytes(h, s2.label.trim().as_bytes());
    } else {
        h = fnv1a_mix_u64(h, 0xDEAD_0002);
    }

    if let Some(ref alert) = ui.alert_text {
        h = fnv1a_mix_bytes(h, alert.trim().as_bytes());
    }

    for entry in frame_texts.iter().take(16) {
        if entry.target != "Image" {
            h = fnv1a_mix_bytes(h, entry.text.trim().as_bytes());
            h = fnv1a_mix_u64(h, ((entry.x / 8) as i64 as u64) ^ (((entry.y / 8) as i64 as u64) << 16));
        }
    }

    h
}

/// Computes normalized visual color/spatial entropy in `[0.0, 1.0]` over a 32x32 sample grid,
/// plus total non-black pixel count.
fn analyze_framebuffer(fb: &[u32], w: usize, h: usize) -> (usize, f64) {
    let non_black = fb.iter().filter(|&&p| (p & 0x00FF_FFFF) != 0).count();
    if fb.is_empty() || w == 0 || h == 0 || non_black == 0 {
        return (non_black, 0.0);
    }

    let grid_w = 32usize;
    let grid_h = 32usize;
    let step_x = (w / grid_w).max(1);
    let step_y = (h / grid_h).max(1);

    let mut color_buckets = [0u16; 64];
    let mut distinct_buckets = 0usize;
    let mut spatial_transitions = 0usize;
    let mut prev_bucket = u8::MAX;

    for gy in 0..grid_h {
        let sy = (gy * step_y).min(h - 1);
        for gx in 0..grid_w {
            let sx = (gx * step_x).min(w - 1);
            let px = fb.get(sy * w + sx).copied().unwrap_or(0);
            let r = ((px >> 22) & 0x3) as u8;
            let g = ((px >> 14) & 0x3) as u8;
            let b = ((px >> 6) & 0x3) as u8;
            let bucket = (r << 4) | (g << 2) | b;
            if color_buckets[bucket as usize] == 0 {
                distinct_buckets += 1;
            }
            color_buckets[bucket as usize] = color_buckets[bucket as usize].saturating_add(1);
            if prev_bucket != u8::MAX && prev_bucket != bucket {
                spatial_transitions += 1;
            }
            prev_bucket = bucket;
        }
    }

    let color_div = (distinct_buckets as f64 / 24.0).min(1.0);
    let edge_div = (spatial_transitions as f64 / 512.0).min(1.0);
    let entropy = (0.55 * color_div + 0.45 * edge_div).clamp(0.0, 1.0);
    (non_black, entropy)
}

fn collect_visible_texts(wb: &WhiteBoxSnapshot) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push_unique = |s: &str| {
        if out.len() >= 24 {
            return;
        }
        let trimmed = s.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    };

    if let Some(ref t) = wb.ui.title {
        push_unique(t);
    }
    if let Some(ref a) = wb.ui.alert_text {
        push_unique(a);
    }
    for item in &wb.ui.list_items {
        push_unique(item);
    }
    for item in &wb.ui.form_items {
        push_unique(item);
    }
    if let Some(ref s1) = wb.ui.soft1 {
        push_unique(&s1.label);
    }
    if let Some(ref s2) = wb.ui.soft2 {
        push_unique(&s2.label);
    }
    for ft in &wb.frame_texts {
        if ft.target != "Image" {
            push_unique(&ft.text);
        }
    }
    out
}

fn is_canvas_kind(kind: &str) -> bool {
    matches!(kind, "Canvas" | "GameCanvas" | "FullCanvas")
}

/// Computes the intrinsic quality score of a state (used to rank checkpoints and pick `best_checkpoint_id`).
fn compute_checkpoint_score(
    wb: &WhiteBoxSnapshot,
    non_black_pixels: usize,
    total_pixels: usize,
    visual_entropy: f64,
    new_edges_bonus: usize,
    is_running: bool,
    is_paused: bool,
) -> f64 {
    if !is_running {
        return -500.0;
    }

    let mut score = (wb.coverage_edges as f64) * 0.25 + (new_edges_bonus as f64) * 1.25;

    let fill_ratio = if total_pixels > 0 {
        (non_black_pixels as f64 / total_pixels as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };

    if non_black_pixels < 100 {
        score -= 140.0;
    } else {
        score += fill_ratio * 40.0 + visual_entropy * 95.0;
    }

    match wb.ui.displayable_kind.as_str() {
        "GameCanvas" | "FullCanvas" | "Canvas" => {
            if non_black_pixels >= 300 {
                score += 110.0;
                // Gameplay frames without menu prompt text and high visual entropy get extra credit
                let has_menu_words = wb
                    .frame_texts
                    .iter()
                    .any(|t| is_positive_start_label(&t.text) || is_dangerous_exit_label(&t.text));
                if !has_menu_words && visual_entropy > 0.22 && wb.tick_count > 45 {
                    score += 45.0;
                }
            } else {
                score += 20.0;
            }
        }
        "List" | "Form" => {
            score += 65.0;
            if let Some(sel) = wb.ui.selected_index {
                if sel >= 0 {
                    if let Some(item) = wb.ui.list_items.get(sel as usize) {
                        if !is_dangerous_exit_label(item) && is_positive_start_label(item) {
                            score += 20.0;
                        }
                    }
                }
            }
        }
        "Alert" | "TextBox" => score += 35.0,
        "None" => score -= 45.0,
        _ => score += 25.0,
    }

    score += (wb.tick_count.min(1200) as f64) * 0.04;

    if is_paused {
        score -= 100.0;
    }

    score
}

/// Computes Go-Explore cell branching priority combining novelty `1 / sqrt(1 + visits)`,
/// coverage edge discovery bonus, Canvas + visual entropy bonus, and black-screen penalty.
fn compute_selection_priority(cell: &FrontierCell, strategy: ExploreStrategy) -> f64 {
    let novelty = 1.0 / (1.0 + cell.visits as f64).sqrt();
    let coverage_bonus =
        (cell.new_edges_bonus as f64 * 2.2).min(75.0) + (cell.coverage_edges as f64 * 0.08);

    let canvas_bonus = if is_canvas_kind(&cell.displayable_kind) && cell.non_black_pixels >= 250 {
        let mult = match strategy {
            ExploreStrategy::MenuBreakthrough => 55.0,
            ExploreStrategy::Balanced => 75.0,
            ExploreStrategy::BugHunter => 80.0,
        };
        25.0 + cell.visual_entropy * mult
    } else if matches!(cell.displayable_kind.as_str(), "List" | "Alert" | "Form") {
        match strategy {
            ExploreStrategy::MenuBreakthrough => 65.0,
            _ => 40.0,
        }
    } else {
        5.0
    };

    let black_penalty = if cell.non_black_pixels < 100 {
        95.0
    } else {
        0.0
    };

    let stagnation_penalty = (cell.stagnant_visits as f64) * 14.0;
    let raw = (40.0 + coverage_bonus + canvas_bonus) * novelty - black_penalty - stagnation_penalty;
    raw.max(0.05)
}

/// Selects a cell index from the frontier archive using weighted tournament / roulette selection.
fn select_frontier_cell(
    archive: &[FrontierCell],
    strategy: ExploreStrategy,
    prng: &mut DeterministicPrng,
) -> usize {
    if archive.len() <= 1 {
        return 0;
    }

    let weights: Vec<f64> = archive
        .iter()
        .map(|c| compute_selection_priority(c, strategy))
        .collect();

    // 70% pick best of a 3-way tournament (biases strongly toward top novelty+coverage cells),
    // 30% full weighted roulette across the archive for broad exploration.
    if prng.next_f64() < 0.70 {
        let mut best_idx = prng.next_range(0, archive.len() - 1);
        for _ in 0..2 {
            let cand = prng.next_range(0, archive.len() - 1);
            if weights[cand] > weights[best_idx] {
                best_idx = cand;
            }
        }
        return best_idx;
    }

    let total: f64 = weights.iter().sum();
    if total <= 0.0 {
        return prng.next_range(0, archive.len() - 1);
    }
    let mut target = prng.next_f64() * total;
    for (idx, &w) in weights.iter().enumerate() {
        target -= w;
        if target <= 0.0 {
            return idx;
        }
    }
    archive.len() - 1
}

fn best_cell_id(archive: &[FrontierCell]) -> Option<usize> {
    archive
        .iter()
        .max_by(|a, b| {
            a.score
                .partial_cmp(&b.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|c| c.id)
}

/// Inserts or updates a cell in the bounded Go-Explore archive without ever evicting the root
/// checkpoint (`id == 0`) or the highest-scoring gameplay checkpoint.
fn upsert_frontier_cell(
    archive: &mut Vec<FrontierCell>,
    candidate: FrontierCell,
    max_states: usize,
    strategy: ExploreStrategy,
) -> Option<usize> {
    let cap = max_states.max(1);

    if let Some(existing) = archive.iter_mut().find(|c| c.key == candidate.key) {
        let shorter_path = candidate.trace_events.len() < existing.trace_events.len();
        let richer_cov = candidate.coverage_edges > existing.coverage_edges;
        if richer_cov || (shorter_path && candidate.score >= existing.score) {
            let preserved_id = existing.id;
            let preserved_visits = existing.visits;
            let preserved_stagnant = existing.stagnant_visits;
            *existing = candidate;
            existing.id = preserved_id;
            existing.visits = preserved_visits;
            existing.stagnant_visits = preserved_stagnant;
            return Some(preserved_id);
        }
        return None;
    }

    if archive.len() < cap {
        let id = candidate.id;
        archive.push(candidate);
        return Some(id);
    }

    if cap == 1 {
        if let Some(first) = archive.first_mut() {
            if candidate.score > first.score {
                let id = candidate.id;
                *first = candidate;
                return Some(id);
            }
        }
        return None;
    }

    let protected_best = best_cell_id(archive);
    let mut worst_idx: Option<usize> = None;
    let mut worst_prio = f64::INFINITY;

    for (idx, cell) in archive.iter().enumerate() {
        if cell.id == 0 || Some(cell.id) == protected_best {
            continue;
        }
        let prio = compute_selection_priority(cell, strategy);
        if prio < worst_prio {
            worst_prio = prio;
            worst_idx = Some(idx);
        }
    }

    if let Some(evict_idx) = worst_idx {
        let cand_prio = compute_selection_priority(&candidate, strategy);
        if cand_prio >= worst_prio || candidate.score > archive[evict_idx].score || candidate.new_edges_bonus > 0 {
            let id = candidate.id;
            archive[evict_idx] = candidate;
            return Some(id);
        }
    }

    None
}

// ============================================================================
// 2. White-Box AI Player (Exit Avoidance, Menu Breakthrough & Gameplay Macros)
// ============================================================================

fn tokenize_lower_words(lower: &str) -> Vec<&str> {
    lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Detects dangerous exit / store / browser labels (case-insensitive, English + Russian).
pub(crate) fn is_dangerous_exit_label(label: &str) -> bool {
    let lower = label.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }

    const SUBSTRING_PATTERNS: &[&str] = &[
        "exit",
        "quit",
        "выход",
        "выйти",
        "close",
        "закрыть",
        "more games",
    ];
    if SUBSTRING_PATTERNS.iter().any(|pat| lower.contains(pat)) {
        return true;
    }

    let words = tokenize_lower_words(&lower);
    words.iter().any(|&w| matches!(w, "wap" | "buy"))
}

/// Returns `true` if a MIDP `Command` is `EXIT (7)` or `STOP (6)`, or carries a dangerous exit label.
pub(crate) fn is_dangerous_command(cmd: &CommandInfo) -> bool {
    cmd.command_type == 7
        || cmd.command_type == 6
        || is_dangerous_exit_label(&cmd.label)
        || cmd
            .long_label
            .as_deref()
            .is_some_and(is_dangerous_exit_label)
}

/// Detects positive menu / dialog / gameplay-entry labels (only when NOT a dangerous exit label).
pub(crate) fn is_positive_start_label(label: &str) -> bool {
    if is_dangerous_exit_label(label) {
        return false;
    }
    let lower = label.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }

    const SUBSTRING_PATTERNS: &[&str] = &[
        "start",
        "play",
        "new game",
        "continue",
        "select",
        "accept",
        "skip",
        "next",
        "level",
        "normal",
        "easy",
        "1 player",
        "english",
        "sound",
        "начать",
        "играть",
        "новая",
        "продолжить",
        "далее",
        "старт",
        "выбор",
    ];
    if SUBSTRING_PATTERNS.iter().any(|pat| lower.contains(pat)) {
        return true;
    }

    let words = tokenize_lower_words(&lower);
    words
        .iter()
        .any(|&w| matches!(w, "game" | "ok" | "yes" | "да" | "ок"))
}

/// Ranks positive `List` items so `"new game"` / `"start"` / `"play"` / `"continue"` beat secondary items.
fn positive_item_rank(label: &str) -> i32 {
    if !is_positive_start_label(label) {
        return 0;
    }
    let lower = label.trim().to_lowercase();
    if lower.contains("new game")
        || lower.contains("play")
        || lower.contains("start")
        || lower.contains("continue")
        || lower.contains("1 player")
        || lower.contains("начать")
        || lower.contains("играть")
        || lower.contains("новая")
        || lower.contains("продолжить")
        || lower.contains("старт")
    {
        3
    } else if lower.contains("english") || lower.contains("normal") || lower.contains("easy") || lower.contains("level") {
        2
    } else {
        1
    }
}

fn push_tap(
    events: &mut Vec<ScheduledStepEvent>,
    offset_tick: usize,
    key: i32,
    hold_ticks: usize,
    horizon: usize,
    blocked_keys: &HashSet<i32>,
) {
    if blocked_keys.contains(&key) || offset_tick >= horizon {
        return;
    }
    let release_tick = (offset_tick + hold_ticks.max(1)).min(horizon.saturating_sub(1));
    events.push(ScheduledStepEvent {
        offset_tick,
        action: FuzzAction::Key { key, pressed: true },
    });
    events.push(ScheduledStepEvent {
        offset_tick: release_tick.max(offset_tick),
        action: FuzzAction::Key {
            key,
            pressed: false,
        },
    });
}

/// Inspects `WhiteBoxSnapshot` and synthesizes a smart, exit-safe macro-action for one branch.
#[allow(clippy::too_many_arguments)]
pub(crate) fn synthesize_macro_action(
    wb: &WhiteBoxSnapshot,
    screen_w: u32,
    screen_h: u32,
    strategy: ExploreStrategy,
    cell_visits: u32,
    stagnant_visits: u32,
    branch_index: usize,
    horizon: usize,
    prng: &mut DeterministicPrng,
) -> SynthesizedMacro {
    let horizon = horizon.max(2);
    let mut blocked_keys = HashSet::new();
    let mut avoided_exits = 0usize;
    let mut prioritized_starts = 0usize;

    // ------------------------------------------------------------------------
    // Step A: Exit / Stop / Store Softkey & Menu Item Guard
    // ------------------------------------------------------------------------
    let block_soft1 = |blocked: &mut HashSet<i32>, avoided: &mut usize| {
        if blocked.insert(KEY_SOFT1) {
            blocked.insert(KEY_VENDOR_SOFT1);
            *avoided += 1;
        }
    };
    let block_soft2 = |blocked: &mut HashSet<i32>, avoided: &mut usize| {
        if blocked.insert(KEY_SOFT2) {
            blocked.insert(KEY_VENDOR_SOFT2);
            *avoided += 1;
        }
    };

    if let Some(ref s1) = wb.ui.soft1 {
        if is_dangerous_command(s1) {
            block_soft1(&mut blocked_keys, &mut avoided_exits);
        }
    }
    if let Some(ref s2) = wb.ui.soft2 {
        if is_dangerous_command(s2) {
            block_soft2(&mut blocked_keys, &mut avoided_exits);
        }
    }

    for cmd in &wb.ui.commands {
        if is_dangerous_command(cmd) {
            match cmd.bound_softkey.as_deref() {
                Some("SOFT1") => block_soft1(&mut blocked_keys, &mut avoided_exits),
                Some("SOFT2") => block_soft2(&mut blocked_keys, &mut avoided_exits),
                _ => {
                    if wb.ui.soft2.is_none() {
                        block_soft2(&mut blocked_keys, &mut avoided_exits);
                    }
                }
            }
        }
    }

    // Check custom Canvas softkey labels drawn near the bottom corners via Graphics.drawString
    let sw = screen_w.max(1) as i32;
    let sh = screen_h.max(1) as i32;
    let bottom_bar_y = (sh * 3) / 4;
    let mut bottom_left_positive = false;
    let mut bottom_right_positive = false;

    for ft in &wb.frame_texts {
        if ft.target == "Image" || ft.y < bottom_bar_y {
            continue;
        }
        let is_left_corner = ft.x <= sw / 3;
        let is_right_corner = ft.x >= (sw * 2) / 3 || (ft.x >= sw / 2 && (ft.anchor & 1) == 0);
        if is_dangerous_exit_label(&ft.text) {
            if is_left_corner {
                block_soft1(&mut blocked_keys, &mut avoided_exits);
            } else if is_right_corner {
                block_soft2(&mut blocked_keys, &mut avoided_exits);
            }
        } else if is_positive_start_label(&ft.text) {
            if is_left_corner {
                bottom_left_positive = true;
            } else if is_right_corner {
                bottom_right_positive = true;
            }
        }
    }

    // Check if an active MIDP List currently highlights a dangerous Exit/Quit item
    let mut list_selected_is_exit = false;
    if wb.ui.displayable_kind == "List" {
        if let Some(sel) = wb.ui.selected_index {
            if sel >= 0 {
                if let Some(item) = wb.ui.list_items.get(sel as usize) {
                    if is_dangerous_exit_label(item) {
                        list_selected_is_exit = true;
                        blocked_keys.insert(KEY_FIRE);
                        blocked_keys.insert(KEY_NUM5);
                        if wb.ui.list_type == Some(3)
                            || wb
                                .ui
                                .soft1
                                .as_ref()
                                .is_some_and(|c| matches!(c.command_type, 1 | 4 | 8))
                        {
                            blocked_keys.insert(KEY_SOFT1);
                            blocked_keys.insert(KEY_VENDOR_SOFT1);
                        }
                        avoided_exits += 1;
                    }
                }
            }
        }
    }

    let mut events = Vec::new();

    // ------------------------------------------------------------------------
    // Step B: MIDP Alert / Dialog Dismissal
    // ------------------------------------------------------------------------
    if wb.ui.displayable_kind == "Alert" {
        prioritized_starts += 1;
        let use_soft1 = !blocked_keys.contains(&KEY_SOFT1) && (cell_visits % 2 == 1 || blocked_keys.contains(&KEY_FIRE));
        let key = if use_soft1 { KEY_SOFT1 } else { KEY_FIRE };
        push_tap(&mut events, 0, key, 2, horizon, &blocked_keys);
        return SynthesizedMacro {
            events,
            avoided_exits,
            prioritized_starts,
        };
    }

    // ------------------------------------------------------------------------
    // Step C: Smart MIDP List Navigation & Selection
    // ------------------------------------------------------------------------
    if wb.ui.displayable_kind == "List" && !wb.ui.list_items.is_empty() {
        let sel = wb.ui.selected_index.unwrap_or(0).max(0) as usize;

        // Find highest-ranked safe positive item in the List
        let best_target = wb
            .ui
            .list_items
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| {
                let rank = positive_item_rank(item);
                if rank > 0 {
                    Some((idx, rank))
                } else {
                    None
                }
            })
            .max_by_key(|&(idx, rank)| (rank, std::cmp::Reverse(idx.abs_diff(sel))))
            .map(|(idx, _)| idx);

        if let Some(target_idx) = best_target {
            prioritized_starts += 1;
            if target_idx == sel && !list_selected_is_exit {
                let act_key = if cell_visits % 3 == 1 && !blocked_keys.contains(&KEY_SOFT1) {
                    KEY_SOFT1
                } else {
                    KEY_FIRE
                };
                push_tap(&mut events, 0, act_key, 2, horizon, &blocked_keys);
                return SynthesizedMacro {
                    events,
                    avoided_exits,
                    prioritized_starts,
                };
            }

            let nav_key = if target_idx > sel { KEY_DOWN } else { KEY_UP };
            let steps = target_idx.abs_diff(sel).min(6);
            let mut cur_off = 0usize;
            for _ in 0..steps {
                if cur_off + 2 >= horizon {
                    break;
                }
                push_tap(&mut events, cur_off, nav_key, 1, horizon, &blocked_keys);
                cur_off += 3;
            }
            // On even visits, also press FIRE once aligned if enough horizon remains
            if cell_visits.is_multiple_of(2) && cur_off + 3 < horizon {
                push_tap(&mut events, cur_off + 1, KEY_FIRE, 2, horizon, &blocked_keys);
            }
            return SynthesizedMacro {
                events,
                avoided_exits,
                prioritized_starts,
            };
        }

        if list_selected_is_exit {
            let nav_key = if sel + 1 < wb.ui.list_items.len() {
                KEY_DOWN
            } else {
                KEY_UP
            };
            push_tap(&mut events, 0, nav_key, 2, horizon, &blocked_keys);
            return SynthesizedMacro {
                events,
                avoided_exits,
                prioritized_starts,
            };
        }

        // Generic safe list exploration
        if cell_visits == 0 && !blocked_keys.contains(&KEY_FIRE) {
            push_tap(&mut events, 0, KEY_FIRE, 2, horizon, &blocked_keys);
        } else {
            let nav_key = if prng.next_f64() < 0.7 { KEY_DOWN } else { KEY_UP };
            push_tap(&mut events, 0, nav_key, 2, horizon, &blocked_keys);
            if horizon >= 8 && !blocked_keys.contains(&KEY_FIRE) && prng.next_f64() < 0.5 {
                push_tap(&mut events, 4, KEY_FIRE, 2, horizon, &blocked_keys);
            }
        }
        return SynthesizedMacro {
            events,
            avoided_exits,
            prioritized_starts,
        };
    }

    // ------------------------------------------------------------------------
    // Step D: Positive Softkey / Form / Dialog Command Prioritization
    // ------------------------------------------------------------------------
    let soft1_positive = !blocked_keys.contains(&KEY_SOFT1)
        && (bottom_left_positive
            || wb.ui.soft1.as_ref().is_some_and(|s1| {
                is_positive_start_label(&s1.label)
                    || s1.long_label.as_deref().is_some_and(is_positive_start_label)
                    || matches!(s1.command_type, 4 | 1 | 8)
            }));

    let soft2_positive = !blocked_keys.contains(&KEY_SOFT2)
        && (bottom_right_positive
            || wb.ui.soft2.as_ref().is_some_and(|s2| {
                is_positive_start_label(&s2.label)
                    || s2.long_label.as_deref().is_some_and(is_positive_start_label)
            }));

    let frame_has_positive_prompt = wb
        .frame_texts
        .iter()
        .any(|ft| ft.target != "Image" && is_positive_start_label(&ft.text));

    if matches!(wb.ui.displayable_kind.as_str(), "Form" | "TextBox" | "Displayable")
        || ((soft1_positive || soft2_positive) && cell_visits < 2)
    {
        if soft1_positive {
            prioritized_starts += 1;
            let key = if cell_visits == 0 {
                KEY_SOFT1
            } else if !blocked_keys.contains(&KEY_FIRE) {
                KEY_FIRE
            } else {
                KEY_SOFT1
            };
            push_tap(&mut events, 0, key, 2, horizon, &blocked_keys);
            return SynthesizedMacro {
                events,
                avoided_exits,
                prioritized_starts,
            };
        }
        if soft2_positive {
            prioritized_starts += 1;
            push_tap(&mut events, 0, KEY_SOFT2, 2, horizon, &blocked_keys);
            return SynthesizedMacro {
                events,
                avoided_exits,
                prioritized_starts,
            };
        }
    }

    // ------------------------------------------------------------------------
    // Step E: BugHunter Stress Patterns (Lifecycle Shock, Chord, Rapid-Fire, ITU-T)
    // ------------------------------------------------------------------------
    if strategy == ExploreStrategy::BugHunter && cell_visits >= 2 && wb.tick_count >= 150 {
        if horizon >= 10 && branch_index.is_multiple_of(6) {
            events.push(ScheduledStepEvent {
                offset_tick: 1,
                action: FuzzAction::PauseApp,
            });
            events.push(ScheduledStepEvent {
                offset_tick: 4,
                action: FuzzAction::ResumeApp,
            });
            if !blocked_keys.contains(&KEY_FIRE) {
                push_tap(&mut events, 6, KEY_FIRE, 2, horizon, &blocked_keys);
            }
            return SynthesizedMacro {
                events,
                avoided_exits,
                prioritized_starts,
            };
        }

        let stress_roll = prng.next_range(0, 2);
        if stress_roll == 0 {
            // Rapid-fire safe key burst
            let candidates = [KEY_FIRE, KEY_NUM5, KEY_RIGHT, KEY_LEFT, KEY_STAR, KEY_POUND, KEY_NUM0];
            let safe: Vec<i32> = candidates
                .into_iter()
                .filter(|k| !blocked_keys.contains(k))
                .collect();
            if let Some(&key) = safe.get(prng.next_range(0, safe.len().saturating_sub(1))) {
                let mut off = 0usize;
                for _ in 0..4 {
                    if off + 1 >= horizon {
                        break;
                    }
                    push_tap(&mut events, off, key, 1, horizon, &blocked_keys);
                    off += 2;
                }
                return SynthesizedMacro {
                    events,
                    avoided_exits,
                    prioritized_starts,
                };
            }
        } else if stress_roll == 1 && horizon >= 6 {
            // Opposite direction chord
            let (k1, k2) = if prng.next_f64() < 0.5 {
                (KEY_LEFT, KEY_RIGHT)
            } else {
                (KEY_UP, KEY_DOWN)
            };
            push_tap(&mut events, 0, k1, 4, horizon, &blocked_keys);
            push_tap(&mut events, 0, k2, 4, horizon, &blocked_keys);
            return SynthesizedMacro {
                events,
                avoided_exits,
                prioritized_starts,
            };
        } else {
            // Boundary ITU-T keys (*, #, 0)
            let boundary_keys = [KEY_STAR, KEY_POUND, KEY_NUM0];
            let key = prng.next_i32_choice(&boundary_keys);
            push_tap(&mut events, 0, key, 3, horizon, &blocked_keys);
            return SynthesizedMacro {
                events,
                avoided_exits,
                prioritized_starts,
            };
        }
    }

    // ------------------------------------------------------------------------
    // Step F: Canvas / GameCanvas / FullCanvas Menu Breakthrough + Gameplay Macros
    // ------------------------------------------------------------------------
    let menu_bias = match strategy {
        ExploreStrategy::MenuBreakthrough => 0.80,
        ExploreStrategy::Balanced => {
            if frame_has_positive_prompt || wb.tick_count < 120 {
                0.65
            } else {
                0.35
            }
        }
        ExploreStrategy::BugHunter => 0.30,
    };

    let try_menu_pattern =
        cell_visits == 0 || stagnant_visits > 0 && cell_visits <= 4 || prng.next_f64() < menu_bias;

    if try_menu_pattern {
        if frame_has_positive_prompt || soft1_positive || soft2_positive {
            prioritized_starts += 1;
        }

        // Deterministic diversification across visits so stuck custom Canvas menus try:
        // 0: FIRE (-5)
        // 1: SOFT1 (-6) (if safe) or '5' (53)
        // 2: DOWN (-2) -> FIRE (-5)
        // 3: '5' (53)
        // 4: DOWN (-2) x 2 -> FIRE (-5) or UP (-1) -> FIRE (-5)
        // 5: SOFT2 (-7) (ONLY if not blocked as EXIT!)
        let pattern_slot = (cell_visits + stagnant_visits) % 6;
        match pattern_slot {
            0 if !blocked_keys.contains(&KEY_FIRE) => {
                push_tap(&mut events, 0, KEY_FIRE, 3, horizon, &blocked_keys);
            }
            1 if !blocked_keys.contains(&KEY_SOFT1) => {
                push_tap(&mut events, 0, KEY_SOFT1, 3, horizon, &blocked_keys);
            }
            2 => {
                push_tap(&mut events, 0, KEY_DOWN, 2, horizon, &blocked_keys);
                if horizon >= 7 && !blocked_keys.contains(&KEY_FIRE) {
                    push_tap(&mut events, 4, KEY_FIRE, 3, horizon, &blocked_keys);
                }
            }
            3 if !blocked_keys.contains(&KEY_NUM5) => {
                push_tap(&mut events, 0, KEY_NUM5, 3, horizon, &blocked_keys);
            }
            4 => {
                let nav = if prng.next_f64() < 0.65 { KEY_DOWN } else { KEY_UP };
                push_tap(&mut events, 0, nav, 2, horizon, &blocked_keys);
                if horizon >= 10 {
                    push_tap(&mut events, 3, nav, 2, horizon, &blocked_keys);
                    if !blocked_keys.contains(&KEY_FIRE) {
                        push_tap(&mut events, 6, KEY_FIRE, 3, horizon, &blocked_keys);
                    }
                } else if horizon >= 6 && !blocked_keys.contains(&KEY_FIRE) {
                    push_tap(&mut events, 3, KEY_FIRE, 2, horizon, &blocked_keys);
                }
            }
            5 if !blocked_keys.contains(&KEY_SOFT2) && soft2_positive => {
                push_tap(&mut events, 0, KEY_SOFT2, 3, horizon, &blocked_keys);
            }
            _ => {
                if !blocked_keys.contains(&KEY_FIRE) {
                    push_tap(&mut events, 0, KEY_FIRE, 3, horizon, &blocked_keys);
                } else {
                    push_tap(&mut events, 0, KEY_DOWN, 2, horizon, &blocked_keys);
                }
            }
        }

        if !events.is_empty() {
            return SynthesizedMacro {
                events,
                avoided_exits,
                prioritized_starts,
            };
        }
    }

    // Sustained Gameplay Movement Macro (`4..12` ticks hold + reaction settle window)
    let hold_len = prng.next_range(4, 12.min(horizon.saturating_sub(2)).max(4));
    let move_choices: &[i32] = &[
        KEY_RIGHT, KEY_RIGHT, KEY_NUM6, KEY_LEFT, KEY_NUM4, KEY_UP, KEY_NUM2, KEY_DOWN, KEY_NUM8,
    ];
    let dir_key = prng.next_i32_choice(move_choices);
    push_tap(&mut events, 0, dir_key, hold_len, horizon, &blocked_keys);

    // Combine movement with jump / action tap (`FIRE` / `'5'` / `UP`) to traverse platformers & action levels
    if horizon >= 8 && prng.next_f64() < 0.60 {
        let act_candidates = [KEY_FIRE, KEY_NUM5, KEY_UP, KEY_NUM2];
        let act_key = prng.next_i32_choice(&act_candidates);
        if act_key != dir_key && !blocked_keys.contains(&act_key) {
            let act_offset = prng.next_range(1, 3.min(horizon - 3));
            push_tap(&mut events, act_offset, act_key, 4, horizon, &blocked_keys);
        }
    }

    SynthesizedMacro {
        events,
        avoided_exits,
        prioritized_starts,
    }
}

// ============================================================================
// 3. Snapshot Capture, Rewind & Hard-Anomaly Triage
// ============================================================================

fn build_frontier_cell(
    id: usize,
    emu: &J2meEmulator,
    savestate_bytes: Vec<u8>,
    trace_events: Vec<ReplayEvent>,
    new_edges_bonus: usize,
    consecutive_black_ticks: usize,
) -> FrontierCell {
    let wb = emu.whitebox_snapshot();
    let w = emu.context.screen_width as usize;
    let h = emu.context.screen_height as usize;
    let scene_hash = compute_scene_hash(&emu.context.framebuffer, w, h);
    let ui_sig = compute_ui_state_sig(&wb.ui, &wb.frame_texts);
    let cov_bucket = emu.coverage_bucket();
    let (non_black_pixels, visual_entropy) = analyze_framebuffer(&emu.context.framebuffer, w, h);
    let score = compute_checkpoint_score(
        &wb,
        non_black_pixels,
        w.saturating_mul(h),
        visual_entropy,
        new_edges_bonus,
        emu.is_running,
        emu.context.is_app_paused,
    );
    let visible_texts = collect_visible_texts(&wb);
    let (coverage_bitmap, frame_texts) = if let Some(ref wbs) = emu.context.whitebox {
        (wbs.coverage.clone(), wbs.current_frame_texts().to_vec())
    } else {
        (EdgeCoverageBitmap::new(), Vec::new())
    };

    FrontierCell {
        id,
        key: (scene_hash, ui_sig, cov_bucket),
        savestate_bytes,
        trace_events,
        tick: emu.context.tick_count as usize,
        visits: 0,
        stagnant_visits: 0,
        score,
        coverage_edges: wb.coverage_edges,
        new_edges_bonus,
        non_black_pixels,
        visual_entropy,
        displayable_kind: wb.ui.displayable_kind,
        visible_texts,
        coverage_bitmap,
        frame_texts,
        exception_telemetry: emu.context.exception_telemetry.clone(),
        consecutive_black_ticks,
    }
}

/// Restores `emu` and synchronizes white-box perception + `AnomalySentinel` baselines to `cell`.
fn restore_cell(
    emu: &mut J2meEmulator,
    cell: &FrontierCell,
    sentinel: &mut AnomalySentinel,
) -> Result<(), String> {
    emu.import_savestate(&cell.savestate_bytes)?;
    emu.context.tick_count = cell.tick as u64;
    emu.context.exception_telemetry = cell.exception_telemetry.clone();

    if let Some(wb) = emu.context.whitebox.as_mut() {
        wb.coverage = cell.coverage_bitmap.clone();
        wb.last_frame_texts = cell.frame_texts.clone();
        wb.staging_frame_texts.clear();
    }

    // Re-anchor per-branch sentinel counters so rewinding across branches never triggers false deltas
    sentinel.prev_instructions = emu.scheduler.total_instructions();
    sentinel.consecutive_black_screen_ticks = cell.consecutive_black_ticks;
    sentinel.consecutive_identical_frame_ticks = 0;
    sentinel.consecutive_deadlock_ticks = 0;
    sentinel.consecutive_cpu_spin_ticks = 0;
    sentinel.consecutive_loading_stall_ticks = 0;
    sentinel.audio_consecutive_clipped_samples = 0;
    sentinel.last_frame_hash = 0;
    sentinel.last_frame_luma.clear();
    sentinel.heap_history.clear();
    sentinel.pending_input_probe = None;
    sentinel.input_delivered_since_freeze_check = false;

    Ok(())
}

pub(crate) fn is_hard_crash_anomaly(kind: &AnomalyKind) -> bool {
    matches!(
        kind,
        AnomalyKind::HostCrash { .. }
            | AnomalyKind::FatalGuestException { .. }
            | AnomalyKind::DeadlockOrInfiniteLoop { .. }
            | AnomalyKind::SilentExceptionLoop { .. }
    )
}

fn sanitize_filename_stem(raw: &str) -> String {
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
        "session".to_string()
    } else {
        cleaned
    }
}

/// Checks whether replaying `candidate_suffix` from `parent_cell` reproduces a hard crash within `target_ticks`.
fn reproduces_hard_anomaly_from_parent(
    emu: &mut J2meEmulator,
    parent_cell: &FrontierCell,
    candidate_suffix: &[ReplayEvent],
    crash_tick: usize,
) -> bool {
    let mut probe_sentinel = AnomalySentinel::new();
    if restore_cell(emu, parent_cell, &mut probe_sentinel).is_err() {
        return false;
    }

    let mut audio_buf = [0.0f32; 2048];
    let start_tick = parent_cell.tick + 1;
    for t in start_tick..=crash_tick {
        for ev in candidate_suffix.iter().filter(|e| e.tick == t) {
            match ev.action {
                FuzzAction::Key { key, pressed } => {
                    emu.key_event(key, pressed);
                    probe_sentinel.note_input_delivered();
                }
                FuzzAction::PauseApp => emu.pause_app(),
                FuzzAction::ResumeApp => emu.resume_app(),
            }
        }
        emu.tick(TICK_STEP_MS);
        let n = emu.read_audio_samples(&mut audio_buf);
        if let Some(rep) = probe_sentinel.check_tick(t, emu, &audio_buf[..n]) {
            if is_hard_crash_anomaly(&rep.kind) {
                return true;
            }
        }
    }
    false
}

/// Minimizes trailing events after `crash_tick` and prunes redundant branch suffix inputs if reproducible.
fn minimize_crash_trace(
    emu: &mut J2meEmulator,
    parent_cell: Option<&FrontierCell>,
    prefix_events: &[ReplayEvent],
    branch_suffix_events: &[ReplayEvent],
    crash_tick: usize,
) -> Vec<ReplayEvent> {
    let mut trimmed_suffix: Vec<ReplayEvent> = branch_suffix_events
        .iter()
        .filter(|ev| ev.tick <= crash_tick)
        .cloned()
        .collect();

    if let Some(parent) = parent_cell {
        let span = crash_tick.saturating_sub(parent.tick);
        if !trimmed_suffix.is_empty() && span > 0 && span <= 45 {
            if reproduces_hard_anomaly_from_parent(emu, parent, &[], crash_tick) {
                trimmed_suffix.clear();
            } else if trimmed_suffix.len() >= 4 {
                let half = trimmed_suffix.len() / 2;
                let first_half = &trimmed_suffix[..half];
                if reproduces_hard_anomaly_from_parent(emu, parent, first_half, crash_tick) {
                    trimmed_suffix.truncate(half);
                }
            }
        }
    }

    let mut full: Vec<ReplayEvent> = prefix_events
        .iter()
        .filter(|ev| ev.tick <= crash_tick)
        .cloned()
        .collect();
    full.extend(trimmed_suffix);
    full
}

fn save_crash_artifacts(
    crashes_dir: &Path,
    config: &ExplorerConfig,
    anomaly: &AnomalyReport,
    crash_tick: usize,
    minimized_events: Vec<ReplayEvent>,
    precrash_savestate: &[u8],
) -> Result<(PathBuf, PathBuf), String> {
    if !crashes_dir.exists() {
        fs::create_dir_all(crashes_dir)
            .map_err(|e| format!("Failed to create crashes directory {:?}: {}", crashes_dir, e))?;
    }

    let stem = sanitize_filename_stem(&config.game_id);
    let replay_path = crashes_dir.join(format!("{}_explore_crash.json", stem));
    let precrash_path = crashes_dir.join(format!("{}_precrash.j2ss", stem));

    let mut recorder = ReplayRecorder::new(
        config.game_id.clone(),
        config.jar_path.clone(),
        config.seed,
    );
    recorder.events = minimized_events;

    let log = ReplayLog {
        game_id: recorder.game_id,
        jar_path: recorder.jar_path,
        seed: recorder.seed,
        total_ticks: crash_tick,
        anomaly: Some(anomaly.clone()),
        events: recorder.events,
    };

    let json = serde_json::to_string_pretty(&log)
        .map_err(|e| format!("Failed to serialize crash replay JSON: {}", e))?;
    fs::write(&replay_path, json)
        .map_err(|e| format!("Failed to write crash replay {:?}: {}", replay_path, e))?;

    fs::write(&precrash_path, precrash_savestate)
        .map_err(|e| format!("Failed to write pre-crash savestate {:?}: {}", precrash_path, e))?;

    Ok((replay_path, precrash_path))
}

/// Exports a Go-Explore `ExplorerCheckpoint` causal trace as a Gate G-07 `DifferentialScenario` JSON file.
pub fn export_checkpoint_g07_scenario(
    checkpoint: &ExplorerCheckpoint,
    game_id: &str,
    jar_path: &str,
    resolution: (u32, u32),
    out_path: &Path,
) -> Result<PathBuf, String> {
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create scenario parent dir {:?}: {}", parent, e))?;
        }
    }

    let jar_sha256 = if !jar_path.is_empty() && Path::new(jar_path).exists() {
        fs::read(jar_path).ok().map(|b| sha256_bytes(&b))
    } else {
        None
    };

    let inputs: Vec<ScenarioInputEvent> = checkpoint
        .trace_events
        .iter()
        .filter_map(|ev| match ev.action {
            FuzzAction::Key { key, pressed } => Some(ScenarioInputEvent {
                tick: ev.tick,
                key,
                action: if pressed { "press" } else { "release" }.to_string(),
                free_key: None,
            }),
            FuzzAction::PauseApp | FuzzAction::ResumeApp => None,
        })
        .collect();

    let target_tick = checkpoint.tick.max(1);
    let scenario = DifferentialScenario {
        schema_version: "1.0".to_string(),
        game_id: game_id.to_string(),
        jar_file: jar_path.to_string(),
        jar_sha256,
        resolution: ScenarioResolution {
            width: resolution.0,
            height: resolution.1,
        },
        scenario_type: "go_explore_checkpoint".to_string(),
        description: format!(
            "Go-Explore checkpoint #{} ({}, {} edges, score {:.1})",
            checkpoint.id, checkpoint.displayable_kind, checkpoint.coverage_edges, checkpoint.score
        ),
        total_ticks: target_tick,
        tick_step_ms: TICK_STEP_MS,
        inputs,
        snapshot_ticks: vec![target_tick],
        expected_behavior: Some(format!(
            "Reach {} state with >= {} coverage edges",
            checkpoint.displayable_kind, checkpoint.coverage_edges
        )),
        expected_checkpoints: vec![target_tick],
    };

    let json = serde_json::to_string_pretty(&scenario)
        .map_err(|e| format!("Failed to serialize G-07 scenario JSON: {}", e))?;
    fs::write(out_path, json)
        .map_err(|e| format!("Failed to write G-07 scenario {:?}: {}", out_path, e))?;

    Ok(out_path.to_path_buf())
}

// ============================================================================
// 4. Main Go-Explore Entrypoints (`explore_emulator` & `run_explorer`)
// ============================================================================

pub fn explore_emulator(
    emu: &mut J2meEmulator,
    config: &ExplorerConfig,
) -> Result<ExploreSummary, String> {
    let wall_start = Instant::now();
    emu.set_whitebox_enabled(true);

    let init_edges = emu.coverage_edge_count();
    let mut global_coverage = EdgeCoverageBitmap::new();
    if let Some(ref wb) = emu.context.whitebox {
        global_coverage.merge_from(&wb.coverage);
    }

    let mut max_native_calls = emu.coverage_native_count();
    let mut sentinel = AnomalySentinel::new();
    sentinel.prev_instructions = emu.scheduler.total_instructions();

    let mut prng = DeterministicPrng::new(config.seed);
    let mut all_scene_hashes: HashSet<u64> = HashSet::new();
    let mut all_state_keys: HashSet<CellKey> = HashSet::new();
    let mut detected_anomalies: Vec<AnomalyReport> = Vec::new();
    let mut saved_replay_path: Option<PathBuf> = None;
    let mut saved_precrash_savestate_path: Option<PathBuf> = None;
    let mut hard_anomaly_hit: Option<AnomalyReport> = None;

    let mut ticks_executed = 0usize;
    let mut branches_explored = 0usize;
    let mut causal_reactions = 0usize;
    let mut avoided_exit_commands = 0usize;
    let mut prioritized_start_commands = 0usize;
    let mut audio_buf = vec![0.0f32; 2048];
    let mut cross_tel = CrossBranchTelemetry::default();
    let mut warmup_cursor = BranchTelemetryCursor::from_emu(emu);

    // ------------------------------------------------------------------------
    // Phase 1: Initial Boot Warmup (only if freshly loaded at tick_count == 0)
    // ------------------------------------------------------------------------
    if emu.context.tick_count == 0 && config.budget_ticks > 0 {
        let boot_precrash_bytes = emu.export_savestate();
        let warmup_cap = (config.budget_ticks / 4).clamp(1, 45).min(config.budget_ticks);

        for _ in 0..warmup_cap {
            emu.tick(TICK_STEP_MS);
            ticks_executed += 1;
            let cur_tick = emu.context.tick_count as usize;
            let n = emu.read_audio_samples(&mut audio_buf);

            if let Some(ref wb) = emu.context.whitebox {
                global_coverage.merge_from(&wb.coverage);
            }
            max_native_calls = max_native_calls.max(emu.coverage_native_count());

            let w = emu.context.screen_width as usize;
            let h = emu.context.screen_height as usize;
            let (non_black, _) = analyze_framebuffer(&emu.context.framebuffer, w, h);
            if non_black > 50 {
                let sh = compute_scene_hash(&emu.context.framebuffer, w, h);
                all_scene_hashes.insert(sh);
                sentinel.unique_scene_hashes.insert(sh);
            }

            cross_tel.observe_tick(emu, &audio_buf[..n], non_black, &mut warmup_cursor);

            if let Some(anom) = sentinel.check_tick(cur_tick, emu, &audio_buf[..n]) {
                let is_hard = is_hard_crash_anomaly(&anom.kind);
                detected_anomalies.push(anom.clone());
                if is_hard {
                    if let Some(ref cdir) = config.crashes_dir {
                        let (rp, pp) = save_crash_artifacts(
                            cdir,
                            config,
                            &anom,
                            cur_tick,
                            Vec::new(),
                            &boot_precrash_bytes,
                        )?;
                        saved_replay_path = Some(rp);
                        saved_precrash_savestate_path = Some(pp);
                    }
                    hard_anomaly_hit = Some(anom);
                    break;
                }
            }

            // Stop warmup once a non-empty initial Displayable frame is ready
            if ticks_executed >= 18
                && emu.context.current_displayable.is_some()
                && non_black >= 250
            {
                break;
            }
            if !emu.is_running {
                break;
            }
        }
    }

    // ------------------------------------------------------------------------
    // Phase 2: Root Checkpoint #0 Registration
    // ------------------------------------------------------------------------
    let mut next_cell_id = 0usize;
    let root_bytes = emu.export_savestate();
    let root_cell = build_frontier_cell(
        next_cell_id,
        emu,
        root_bytes,
        Vec::new(),
        global_coverage.unique_edges().saturating_sub(init_edges),
        sentinel.consecutive_black_screen_ticks,
    );
    next_cell_id += 1;

    all_scene_hashes.insert(root_cell.key.0);
    sentinel.unique_scene_hashes.insert(root_cell.key.0);
    all_state_keys.insert(root_cell.key);

    let mut current_emu_cell_id: Option<usize> = Some(root_cell.id);
    let mut archive: Vec<FrontierCell> = vec![root_cell];

    // ------------------------------------------------------------------------
    // Phase 3: Go-Explore Coverage-Guided Branching Loop
    // ------------------------------------------------------------------------
    while hard_anomaly_hit.is_none()
        && ticks_executed < config.budget_ticks
        && wall_start.elapsed().as_secs() < 30
    {
        let remaining = config.budget_ticks - ticks_executed;
        let base_horizon = if config.strategy == ExploreStrategy::BugHunter
            && branches_explored % 6 == 5
            && remaining >= 90
        {
            (config.branch_horizon_ticks * 3).min(120)
        } else {
            config.branch_horizon_ticks
        };
        let horizon = base_horizon.max(1).min(remaining);

        let parent_idx = select_frontier_cell(&archive, config.strategy, &mut prng);
        archive[parent_idx].visits = archive[parent_idx].visits.saturating_add(1);
        let parent_snapshot = archive[parent_idx].clone();

        if current_emu_cell_id != Some(parent_snapshot.id) {
            restore_cell(emu, &parent_snapshot, &mut sentinel)?;
        }
        // Advancing `emu` will mutate it away from `parent_snapshot`
        current_emu_cell_id = None;

        let wb_before = emu.whitebox_snapshot();
        let synth = synthesize_macro_action(
            &wb_before,
            emu.context.screen_width,
            emu.context.screen_height,
            config.strategy,
            parent_snapshot.visits.saturating_sub(1),
            parent_snapshot.stagnant_visits,
            branches_explored,
            horizon,
            &mut prng,
        );
        avoided_exit_commands += synth.avoided_exits;
        prioritized_start_commands += synth.prioritized_starts;

        let mut branch_suffix_events: Vec<ReplayEvent> = Vec::with_capacity(synth.events.len());
        let mut branch_aborted = false;
        let mut new_edges_in_branch = 0usize;
        let mut scene_changed_in_branch = false;
        let mut branch_cursor = BranchTelemetryCursor::from_emu(emu);

        for step_offset in 0..horizon {
            let inject_tick = (emu.context.tick_count as usize) + 1;
            let mut injected_key_this_step = false;

            for sched in synth.events.iter().filter(|e| e.offset_tick == step_offset) {
                match sched.action {
                    FuzzAction::Key { key, pressed } => {
                        emu.key_event(key, pressed);
                        if pressed {
                            injected_key_this_step = true;
                        }
                        sentinel.note_input_delivered();
                    }
                    FuzzAction::PauseApp => emu.pause_app(),
                    FuzzAction::ResumeApp => emu.resume_app(),
                }
                branch_suffix_events.push(ReplayEvent {
                    tick: inject_tick,
                    action: sched.action.clone(),
                });
            }

            if injected_key_this_step {
                sentinel.note_input_probe(inject_tick, &emu.context.framebuffer);
            }

            emu.tick(TICK_STEP_MS);
            ticks_executed += 1;
            let cur_tick = emu.context.tick_count as usize;
            let n = emu.read_audio_samples(&mut audio_buf);

            if let Some(ref wb) = emu.context.whitebox {
                new_edges_in_branch += global_coverage.merge_from(&wb.coverage);
            }
            max_native_calls = max_native_calls.max(emu.coverage_native_count());

            let w = emu.context.screen_width as usize;
            let h = emu.context.screen_height as usize;
            let (non_black, _) = analyze_framebuffer(&emu.context.framebuffer, w, h);
            if non_black > 50 && (emu.context.screen_dirty || step_offset + 1 == horizon || step_offset.is_multiple_of(5)) {
                let sh = compute_scene_hash(&emu.context.framebuffer, w, h);
                if sh != parent_snapshot.key.0 {
                    scene_changed_in_branch = true;
                }
                all_scene_hashes.insert(sh);
                sentinel.unique_scene_hashes.insert(sh);
            }

            cross_tel.observe_tick(emu, &audio_buf[..n], non_black, &mut branch_cursor);

            if let Some(anom) = sentinel.check_tick(cur_tick, emu, &audio_buf[..n]) {
                let is_hard = is_hard_crash_anomaly(&anom.kind);
                let already_recorded = detected_anomalies
                    .iter()
                    .any(|a| std::mem::discriminant(&a.kind) == std::mem::discriminant(&anom.kind));
                if !already_recorded || is_hard {
                    detected_anomalies.push(anom.clone());
                }

                if is_hard {
                    let minimized = minimize_crash_trace(
                        emu,
                        Some(&parent_snapshot),
                        &parent_snapshot.trace_events,
                        &branch_suffix_events,
                        cur_tick,
                    );
                    if let Some(ref cdir) = config.crashes_dir {
                        let (rp, pp) = save_crash_artifacts(
                            cdir,
                            config,
                            &anom,
                            cur_tick,
                            minimized,
                            &parent_snapshot.savestate_bytes,
                        )?;
                        saved_replay_path = Some(rp);
                        saved_precrash_savestate_path = Some(pp);
                    }
                    hard_anomaly_hit = Some(anom);
                    branch_aborted = true;
                    break;
                } else {
                    // Non-hard anomaly (e.g. BlackScreen/Freeze on one branch): prune branch and explore elsewhere
                    branch_aborted = true;
                    break;
                }
            }

            if !emu.is_running {
                // Accidental MIDlet exit in guest code; discard this dead branch
                branch_aborted = true;
                break;
            }
        }

        branches_explored += 1;

        if branch_aborted {
            if let Some(parent_mut) = archive.iter_mut().find(|c| c.id == parent_snapshot.id) {
                parent_mut.stagnant_visits = parent_mut.stagnant_visits.saturating_add(1);
            }
            continue;
        }

        // Evaluate child state key without serializing J2SS unless novel/improved
        let wb_after = emu.whitebox_snapshot();
        let w = emu.context.screen_width as usize;
        let h = emu.context.screen_height as usize;
        let child_scene = compute_scene_hash(&emu.context.framebuffer, w, h);
        let child_ui_sig = compute_ui_state_sig(&wb_after.ui, &wb_after.frame_texts);
        let child_cov_bucket = emu.coverage_bucket();
        let child_key: CellKey = (child_scene, child_ui_sig, child_cov_bucket);

        let (child_non_black, _) = analyze_framebuffer(&emu.context.framebuffer, w, h);
        if child_non_black > 50 {
            all_scene_hashes.insert(child_scene);
            sentinel.unique_scene_hashes.insert(child_scene);
        }

        if !branch_suffix_events.is_empty()
            && (scene_changed_in_branch
                || child_scene != parent_snapshot.key.0
                || child_ui_sig != parent_snapshot.key.1)
        {
            causal_reactions += 1;
            sentinel.causal_input_reactions += 1;
        }

        let is_novel_key = all_state_keys.insert(child_key);
        let should_snapshot = is_novel_key || new_edges_in_branch > 0;

        if should_snapshot && emu.is_running {
            let mut full_trace =
                Vec::with_capacity(parent_snapshot.trace_events.len() + branch_suffix_events.len());
            full_trace.extend_from_slice(&parent_snapshot.trace_events);
            full_trace.extend(branch_suffix_events);

            let child_bytes = emu.export_savestate();
            let child_cell = build_frontier_cell(
                next_cell_id,
                emu,
                child_bytes,
                full_trace,
                new_edges_in_branch,
                sentinel.consecutive_black_screen_ticks,
            );

            if let Some(assigned_id) = upsert_frontier_cell(
                &mut archive,
                child_cell,
                config.max_frontier_states,
                config.strategy,
            ) {
                if assigned_id == next_cell_id {
                    next_cell_id += 1;
                }
                current_emu_cell_id = Some(assigned_id);
            }

            if let Some(parent_mut) = archive.iter_mut().find(|c| c.id == parent_snapshot.id) {
                parent_mut.stagnant_visits = 0;
            }
        } else if let Some(parent_mut) = archive.iter_mut().find(|c| c.id == parent_snapshot.id) {
            parent_mut.stagnant_visits = parent_mut.stagnant_visits.saturating_add(1);
        }
    }

    // ------------------------------------------------------------------------
    // Phase 4: Restore Best Discovered Checkpoint & Finalize Summary
    // ------------------------------------------------------------------------
    let best_id = best_cell_id(&archive);
    if let Some(bid) = best_id {
        if let Some(best_cell) = archive.iter().find(|c| c.id == bid).cloned() {
            restore_cell(emu, &best_cell, &mut sentinel)?;
        }
    }

    // Merge global coverage back into active `emu` whitebox so caller sees union of all explored edges
    if let Some(wb) = emu.context.whitebox.as_mut() {
        wb.coverage.merge_from(&global_coverage);
    }

    let mut checkpoints: Vec<ExplorerCheckpoint> =
        archive.iter().map(FrontierCell::to_checkpoint).collect();
    checkpoints.sort_by_key(|cp| cp.id);

    let unique_scenes = all_scene_hashes.len().max(1);
    let unique_states = all_state_keys.len().max(checkpoints.len()).max(1);
    let final_coverage_edges = global_coverage.unique_edges().max(init_edges);

    let verdict = if let Some(ref hard) = hard_anomaly_hit {
        match hard.kind {
            AnomalyKind::SilentExceptionLoop { .. } => SentinelVerdict::SilentExceptionFailure,
            _ => SentinelVerdict::HardAnomaly,
        }
    } else if let Some(persistent_anom) = detected_anomalies.iter().find(|a| {
        matches!(
            a.kind,
            AnomalyKind::AudioAnomaly { .. }
                | AnomalyKind::HeapLeak { .. }
                | AnomalyKind::VisualFreeze { .. }
                | AnomalyKind::DeadlockOrInfiniteLoop { .. }
                | AnomalyKind::FatalGuestException { .. }
                | AnomalyKind::SilentExceptionLoop { .. }
        )
    }) {
        match persistent_anom.kind {
            AnomalyKind::SilentExceptionLoop { .. } => SentinelVerdict::SilentExceptionFailure,
            _ => SentinelVerdict::HardAnomaly,
        }
    } else if unique_scenes >= 3 && causal_reactions > 0 {
        SentinelVerdict::FullGameplayPass
    } else if unique_scenes >= 2 || causal_reactions > 0 {
        SentinelVerdict::MenuReachedPass
    } else {
        let primary_anom = detected_anomalies.first().cloned();
        sentinel.evaluate_verdict(emu, ticks_executed, &primary_anom).0
    };

    Ok(ExploreSummary {
        game_id: config.game_id.clone(),
        strategy: config.strategy,
        ticks_executed,
        branches_explored,
        unique_scenes,
        unique_states,
        initial_coverage_edges: init_edges,
        final_coverage_edges,
        unique_native_calls: max_native_calls.max(emu.coverage_native_count()),
        causal_reactions,
        avoided_exit_commands,
        prioritized_start_commands,
        best_checkpoint_id: best_id,
        checkpoints,
        detected_anomalies,
        saved_replay_path,
        saved_precrash_savestate_path,
        verdict,
        elapsed_ms: wall_start.elapsed().as_millis() as u64,
        max_non_black_pixels: cross_tel.max_non_black_pixels,
        audio_energy: cross_tel.audio_energy,
        audio_api_invoked: cross_tel.audio_api_invoked,
        total_instructions: cross_tel
            .total_instructions
            .max(emu.scheduler.total_instructions()),
        unhandled_apis: cross_tel.unhandled_apis.into_iter().collect(),
        swallowed_critical_exceptions: cross_tel
            .swallowed_critical_exceptions
            .max(sentinel.critical_swallowed_exceptions),
        swallowed_classes: cross_tel.swallowed_classes.into_iter().collect(),
        vm_errors: cross_tel.vm_errors,
        last_vm_error: cross_tel.last_vm_error,
        uncaught_exceptions: cross_tel.uncaught_exceptions,
    })
}

pub fn run_explorer(
    jar_path: &str,
    budget_ticks: usize,
    seed: u64,
    strategy: ExploreStrategy,
    crashes_dir: &str,
) -> Result<ExploreSummary, String> {
    let jar_bytes =
        fs::read(jar_path).map_err(|e| format!("Failed to read JAR {}: {}", jar_path, e))?;
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.set_whitebox_enabled(true);

    let jad_candidate = Path::new(jar_path).with_extension("jad");
    if jad_candidate.exists() {
        if let Ok(jad_content) = fs::read_to_string(&jad_candidate) {
            emu.load_jad_str(&jad_content);
        }
    }

    let fname = Path::new(jar_path).file_name().and_then(|s| s.to_str());
    emu.load_jar_with_filename(&jar_bytes, fname)?;
    let game_id = Path::new(jar_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("game")
        .to_string();
    let cfg = ExplorerConfig {
        budget_ticks,
        seed,
        strategy,
        crashes_dir: if crashes_dir.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(crashes_dir))
        },
        game_id,
        jar_path: jar_path.to_string(),
        ..ExplorerConfig::default()
    };
    explore_emulator(&mut emu, &cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use j2me_core::heap::value::JavaValue;
    use j2me_core::threads::green_thread::ThreadState;
    use j2me_core::vm::frame::Frame;
    use j2me_core::vm::instruction::Instruction;
    use j2me_stdlib::bridge::context::{DisplayableCommands, ListElement, ListState};
    use std::collections::HashMap;
    use std::sync::Arc;

    fn make_cmd_info(id: u32, label: &str, cmd_type: i32, softkey: Option<&str>) -> CommandInfo {
        CommandInfo {
            object_id: id,
            label: label.to_string(),
            long_label: None,
            command_type: cmd_type,
            command_type_name: CommandInfo::type_name_for(cmd_type).to_string(),
            priority: 1,
            bound_softkey: softkey.map(str::to_string),
        }
    }

    #[test]
    fn test_exit_command_avoidance_and_start_prioritization() {
        // 1. Softkey policy: SOFT1 = "Play" (SCREEN=1), SOFT2 = "Выход" (EXIT=7)
        let s1_play = make_cmd_info(1, "Play", 1, Some("SOFT1"));
        let s2_exit = make_cmd_info(2, "Выход", 7, Some("SOFT2"));
        let wb_softkeys = WhiteBoxSnapshot {
            enabled: true,
            tick_count: 30,
            ui: UiSnapshot {
                displayable_id: Some(10),
                displayable_kind: "Canvas".to_string(),
                soft1: Some(s1_play.clone()),
                soft2: Some(s2_exit.clone()),
                commands: vec![s1_play, s2_exit],
                ..UiSnapshot::default()
            },
            ..WhiteBoxSnapshot::default()
        };

        let mut prng = DeterministicPrng::new(777);
        let mut total_avoided = 0usize;
        let mut total_prioritized = 0usize;
        for visit in 0..32 {
            let synth = synthesize_macro_action(
                &wb_softkeys,
                240,
                320,
                ExploreStrategy::MenuBreakthrough,
                visit,
                visit / 2,
                visit as usize,
                20,
                &mut prng,
            );
            total_avoided += synth.avoided_exits;
            total_prioritized += synth.prioritized_starts;
            for ev in &synth.events {
                if let FuzzAction::Key { key, .. } = ev.action {
                    assert_ne!(key, KEY_SOFT2, "EXIT bound to SOFT2 must never be pressed");
                    assert_ne!(
                        key, KEY_VENDOR_SOFT2,
                        "Vendor SOFT2 must also be blocked when EXIT is bound"
                    );
                }
            }
        }
        assert!(total_avoided > 0, "Expected avoided_exit_commands > 0");
        assert!(total_prioritized > 0, "Expected prioritized_start_commands > 0");

        // 2. List policy: selected_index = 0 ("Exit") with "Start Game" at index 2 and "More Games" at index 1
        assert!(is_dangerous_exit_label("More Games"));
        assert!(!is_positive_start_label("More Games"));
        assert!(is_positive_start_label("Start Game"));

        let wb_list_on_exit = WhiteBoxSnapshot {
            enabled: true,
            tick_count: 45,
            ui: UiSnapshot {
                displayable_id: Some(11),
                displayable_kind: "List".to_string(),
                list_type: Some(3),
                list_items: vec![
                    "Exit".to_string(),
                    "More Games".to_string(),
                    "Start Game".to_string(),
                ],
                selected_index: Some(0),
                ..UiSnapshot::default()
            },
            ..WhiteBoxSnapshot::default()
        };

        let synth_list = synthesize_macro_action(
            &wb_list_on_exit,
            240,
            320,
            ExploreStrategy::Balanced,
            1, // odd visit -> navigate only without immediate fire while starting on Exit
            0,
            0,
            15,
            &mut prng,
        );
        assert!(synth_list.avoided_exits > 0);
        assert!(synth_list.prioritized_starts > 0);
        assert!(
            synth_list
                .events
                .iter()
                .all(|e| !matches!(e.action, FuzzAction::Key { key: KEY_FIRE, .. })),
            "FIRE must not be pressed when 'Exit' item is currently selected"
        );
        assert!(
            synth_list
                .events
                .iter()
                .any(|e| matches!(e.action, FuzzAction::Key { key: KEY_DOWN, pressed: true })),
            "Expected DOWN navigation toward 'Start Game'"
        );

        // 3. Live J2meEmulator run with MIDP List + EXIT Command on SOFT2
        let mut emu = J2meEmulator::new(240, 320, 44100);
        emu.is_running = true;
        emu.context.tick_count = 10;
        emu.context.framebuffer.fill(0xFF10_3050);

        let disp_id = emu.heap.alloc_instance("javax/microedition/lcdui/List");
        let play_str = emu.heap.intern_string("Play");
        let exit_str = emu.heap.intern_string("Exit");

        let cmd_play = emu.heap.alloc_instance("javax/microedition/lcdui/Command");
        emu.heap
            .set_field(cmd_play, "label", JavaValue::Object(Some(play_str)));
        emu.heap
            .set_field(cmd_play, "commandType", JavaValue::Int(4)); // OK
        emu.heap.set_field(cmd_play, "priority", JavaValue::Int(1));

        let cmd_exit = emu.heap.alloc_instance("javax/microedition/lcdui/Command");
        emu.heap
            .set_field(cmd_exit, "label", JavaValue::Object(Some(exit_str)));
        emu.heap
            .set_field(cmd_exit, "commandType", JavaValue::Int(7)); // EXIT
        emu.heap.set_field(cmd_exit, "priority", JavaValue::Int(2));

        emu.context.lists.insert(
            disp_id,
            ListState {
                title: "Main Menu".to_string(),
                list_type: 3,
                elements: vec![
                    ListElement {
                        string_part: "Выход".to_string(),
                        image_part: None,
                        selected: true,
                    },
                    ListElement {
                        string_part: "New Game".to_string(),
                        image_part: None,
                        selected: false,
                    },
                ],
                selected_index: 0,
                fit_policy: 0,
                select_command: Some(cmd_play),
            },
        );
        emu.context.displayable_commands.insert(
            disp_id,
            DisplayableCommands {
                commands: vec![cmd_play, cmd_exit],
                listener: None,
                is_full_screen: false,
            },
        );
        emu.context.current_displayable = Some(disp_id);

        let cfg = ExplorerConfig {
            budget_ticks: 40,
            seed: 99,
            strategy: ExploreStrategy::MenuBreakthrough,
            max_frontier_states: 8,
            branch_horizon_ticks: 10,
            crashes_dir: None,
            game_id: "menu_guard_unit".to_string(),
            jar_path: String::new(),
        };
        let summary = explore_emulator(&mut emu, &cfg).expect("explore_emulator should succeed");
        assert!(summary.avoided_exit_commands > 0);
        assert!(summary.prioritized_start_commands > 0);
        for cp in &summary.checkpoints {
            for ev in &cp.trace_events {
                if let FuzzAction::Key { key, .. } = ev.action {
                    assert_ne!(key, KEY_SOFT2, "Trace must never contain EXIT softkey -7");
                }
            }
        }
    }

    #[test]
    fn test_live_go_explore_on_bounce_tales_and_j2ss_roundtrip() {
        let jar_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/bounce_tales.jar");
        assert!(
            jar_path.exists(),
            "Expected real test ROM at {:?}",
            jar_path
        );

        let tmp_dir = std::env::temp_dir().join(format!(
            "j2me_explore_bt_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);

        let jar_str = jar_path.to_string_lossy().to_string();
        let crashes_str = tmp_dir.join("crashes").to_string_lossy().to_string();
        let summary = run_explorer(
            &jar_str,
            300,
            42,
            ExploreStrategy::MenuBreakthrough,
            &crashes_str,
        )
        .expect("run_explorer on bounce_tales.jar should succeed");

        assert!(
            summary.unique_scenes >= 2,
            "Expected >= 2 unique visual scenes on bounce_tales.jar, got {}",
            summary.unique_scenes
        );
        assert!(
            summary.branches_explored >= 1,
            "Expected >= 1 explored branch, got {}",
            summary.branches_explored
        );
        assert!(!summary.checkpoints.is_empty(), "Checkpoints must not be empty");
        assert!(
            summary.best_checkpoint_id.is_some(),
            "best_checkpoint_id must be populated"
        );
        assert!(
            summary.final_coverage_edges > 0,
            "Expected positive bytecode edge coverage, got {}",
            summary.final_coverage_edges
        );

        let best_id = summary.best_checkpoint_id.unwrap();
        let best_cp = summary
            .checkpoints
            .iter()
            .find(|c| c.id == best_id)
            .expect("best_checkpoint_id must exist in summary.checkpoints");
        assert!(best_cp.savestate_bytes.starts_with(b"J2SS"));

        // Verify J2SS checkpoint imports cleanly into a fresh emulator loaded with bounce_tales.jar
        let jar_bytes = fs::read(&jar_path).expect("read bounce_tales.jar");
        let mut fresh_emu = J2meEmulator::new(240, 320, 44100);
        fresh_emu
            .load_jar_with_filename(&jar_bytes, Some("bounce_tales.jar"))
            .expect("load bounce_tales.jar");
        fresh_emu
            .import_savestate(&best_cp.savestate_bytes)
            .expect("import_savestate of best Go-Explore checkpoint must succeed");
        fresh_emu.tick(TICK_STEP_MS);
        assert!(fresh_emu.is_running);

        // Verify G-07 DifferentialScenario export
        let scen_path = tmp_dir.join("bounce_tales_best.json");
        export_checkpoint_g07_scenario(
            best_cp,
            &summary.game_id,
            &jar_str,
            fresh_emu.get_screen_resolution(),
            &scen_path,
        )
        .expect("export_checkpoint_g07_scenario should succeed");
        let scen_raw = fs::read_to_string(&scen_path).expect("scenario JSON must exist");
        let parsed_scen: DifferentialScenario =
            serde_json::from_str(&scen_raw).expect("scenario JSON must deserialize cleanly");
        assert_eq!(parsed_scen.game_id, "bounce_tales");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_precrash_j2ss_and_replay_saved_on_hard_anomaly() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "j2me_explore_precrash_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);

        let mut emu = J2meEmulator::new(240, 320, 44100);
        emu.is_running = true;
        // Start at tick 5 so Root Checkpoint #0 captures the healthy pre-crash VM state!
        emu.context.tick_count = 5;
        emu.context.framebuffer.fill(0xFF20_6030);

        // Spawn a main thread that sleeps for ~4 ticks (until 70 ms) and then throws an uncaught NPE
        let crash_frame = Frame::new(
            "CrashMidlet".to_string(),
            "run".to_string(),
            "()V".to_string(),
            Arc::new(vec![Instruction::AConstNull, Instruction::AThrow]),
            1,
            2,
            Vec::new(),
            Arc::new(HashMap::new()),
        );
        let tid = emu.scheduler.spawn("main", crash_frame, None);
        if let Some(t) = emu.scheduler.threads.iter_mut().find(|th| th.id == tid) {
            t.state = ThreadState::Sleeping { wake_time_ms: 70 };
        }

        let cfg = ExplorerConfig {
            budget_ticks: 60,
            seed: 1234,
            strategy: ExploreStrategy::BugHunter,
            max_frontier_states: 8,
            branch_horizon_ticks: 20,
            crashes_dir: Some(tmp_dir.clone()),
            game_id: "synthetic_crash".to_string(),
            jar_path: "synthetic_crash.jar".to_string(),
        };

        let summary =
            explore_emulator(&mut emu, &cfg).expect("explore_emulator should handle hard crash");
        assert_eq!(summary.verdict, SentinelVerdict::HardAnomaly);
        assert!(
            summary
                .detected_anomalies
                .iter()
                .any(|a| matches!(a.kind, AnomalyKind::FatalGuestException { .. })),
            "Expected FatalGuestException in detected_anomalies, got {:?}",
            summary.detected_anomalies
        );

        let replay_path = summary
            .saved_replay_path
            .as_ref()
            .expect("saved_replay_path must be populated");
        let precrash_path = summary
            .saved_precrash_savestate_path
            .as_ref()
            .expect("saved_precrash_savestate_path must be populated");

        assert!(
            replay_path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n == "synthetic_crash_explore_crash.json"),
            "Unexpected replay filename: {:?}",
            replay_path
        );
        assert!(
            precrash_path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n == "synthetic_crash_precrash.j2ss"),
            "Unexpected precrash filename: {:?}",
            precrash_path
        );
        assert!(replay_path.exists());
        assert!(precrash_path.exists());

        // Verify deterministic ReplayLog deserializes via ReplayRecorder and has no post-crash events
        let loaded_log =
            ReplayRecorder::load_from_file(replay_path).expect("ReplayLog must load cleanly");
        assert_eq!(loaded_log.game_id, "synthetic_crash");
        assert!(loaded_log.anomaly.is_some());
        assert!(loaded_log
            .events
            .iter()
            .all(|ev| ev.tick <= loaded_log.total_ticks));

        // Verify pre-crash J2SS snapshot imports cleanly and is healthy prior to the crash tick
        let precrash_bytes = fs::read(precrash_path).expect("read precrash.j2ss");
        assert!(precrash_bytes.starts_with(b"J2SS"));
        emu.context.exception_telemetry = ExceptionTelemetry::default();
        emu.import_savestate(&precrash_bytes)
            .expect("precrash.j2ss must import cleanly");
        assert!(
            emu.context
                .exception_telemetry
                .fatal_guest_exception
                .is_none(),
            "Restored pre-crash state must be prior to the fatal exception"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
