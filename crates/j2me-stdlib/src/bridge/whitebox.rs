//! Opt-in White-Box Perception & Bytecode Edge Coverage State.
//!
//! Disabled (`None`) by default so production WASM builds incur **zero CPU and zero RAM overhead**.
//! When enabled via `J2meEmulator::set_whitebox_enabled(true)`, collects:
//! - Frame Text Log (`Graphics.drawString` / `drawSubstring` / `drawChar` / `drawChars`)
//! - Active UI & Softkey Map (`Displayable`, `Command` bindings, `List` items/selection, `Form`, `Alert`, `TextBox`)
//! - Compact 64K-bit Bytecode Edge Coverage bitmap + rolling hash & unique native call count
//! - Ring buffers of recent caught/uncaught exceptions and unhandled native API calls

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

pub const WHITEBOX_RING_CAPACITY: usize = 64;
pub const MAX_FRAME_TEXTS_PER_RENDER: usize = 256;
pub const MAX_CANVAS_EVENTS_PER_RENDER: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CanvasObsKind {
    DrawImage,
    DrawRegion,
    SpritePosition,
    SpriteFrame,
    TiledCell,
    LayerPosition,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CanvasObsEvent {
    pub tick: u64,
    pub kind: CanvasObsKind,
    pub object_id: u32,
    pub x: i32,
    pub y: i32,
    pub value: i32,
}

/// Single text draw call captured during the latest rendered frame ("zero-ms OCR").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameTextEntry {
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub anchor: i32,
    /// Render target: `"Display"`, `"GameCanvas"`, `"Image"`, or `"HostUI"`.
    pub target: String,
}

/// MIDP `javax.microedition.lcdui.Command` metadata with softkey binding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandInfo {
    pub object_id: u32,
    pub label: String,
    pub long_label: Option<String>,
    pub command_type: i32,
    /// `"SCREEN" | "BACK" | "CANCEL" | "OK" | "HELP" | "STOP" | "EXIT" | "ITEM" | "UNKNOWN"`
    pub command_type_name: String,
    pub priority: i32,
    /// `"SOFT1"` (left `-6`), `"SOFT2"` (right `-7`), or `None`.
    pub bound_softkey: Option<String>,
}

impl CommandInfo {
    #[inline]
    pub fn type_name_for(cmd_type: i32) -> &'static str {
        match cmd_type {
            1 => "SCREEN",
            2 => "BACK",
            3 => "CANCEL",
            4 => "OK",
            5 => "HELP",
            6 => "STOP",
            7 => "EXIT",
            8 => "ITEM",
            _ => "UNKNOWN",
        }
    }
}

/// Snapshot of the currently active MIDP `Displayable` and its attached `Command`s / items.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSnapshot {
    pub displayable_id: Option<u32>,
    /// `"None" | "Canvas" | "GameCanvas" | "FullCanvas" | "List" | "Form" | "Alert" | "TextBox" | "Displayable"`
    pub displayable_kind: String,
    pub displayable_class: Option<String>,
    pub title: Option<String>,
    pub is_full_screen: bool,
    pub has_command_listener: bool,
    pub soft1: Option<CommandInfo>,
    pub soft2: Option<CommandInfo>,
    pub commands: Vec<CommandInfo>,
    /// `1 = EXCLUSIVE`, `2 = MULTIPLE`, `3 = IMPLICIT`
    pub list_type: Option<i32>,
    pub list_items: Vec<String>,
    pub selected_index: Option<i32>,
    pub alert_text: Option<String>,
    pub textbox_text: Option<String>,
    pub form_items: Vec<String>,
    #[serde(default)]
    pub command_menu_open: bool,
    #[serde(default)]
    pub command_menu_index: usize,
}

/// Caught or uncaught guest exception entry in the white-box ring buffer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExceptionRecord {
    pub tick: u64,
    pub caught: bool,
    pub exception_class: String,
    pub message: Option<String>,
    pub throw_location: String,
    pub catch_location: Option<String>,
}

/// Unhandled native method entry in the white-box ring buffer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnhandledApiRecord {
    pub first_tick: u64,
    pub last_tick: u64,
    pub signature: String,
    pub count: u64,
}

/// Summary of a single green thread for white-box inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSnapshot {
    pub id: u32,
    pub name: String,
    pub state: String,
    pub priority: i32,
    pub instructions_executed: u64,
    pub stack_depth: usize,
    pub top_frame: Option<String>,
}

/// Complete white-box telemetry & perception snapshot at the current tick.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WhiteBoxSnapshot {
    pub enabled: bool,
    pub tick_count: u64,
    pub total_instructions: u64,
    pub ui: UiSnapshot,
    pub frame_texts: Vec<FrameTextEntry>,
    pub coverage_edges: usize,
    pub coverage_hash: u64,
    pub unique_native_calls: usize,
    pub unhandled_native_calls: u64,
    pub recent_exceptions: Vec<ExceptionRecord>,
    pub recent_unhandled_apis: Vec<UnhandledApiRecord>,
    pub threads: Vec<ThreadSnapshot>,
    pub live_heap_objects: usize,
    pub heap_bytes: usize,
}

/// Compact 65,536-bit (8 KB) bytecode edge coverage bitmap with O(1) incremental hash.
#[derive(Debug, Clone)]
pub struct EdgeCoverageBitmap {
    words: Box<[u64; 1024]>,
    unique_edges: usize,
    rolling_hash: u64,
}

impl Default for EdgeCoverageBitmap {
    fn default() -> Self {
        Self::new()
    }
}

impl EdgeCoverageBitmap {
    pub fn new() -> Self {
        Self {
            words: Box::new([0u64; 1024]),
            unique_edges: 0,
            rolling_hash: 0xcbf29ce484222325,
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.words.fill(0);
        self.unique_edges = 0;
        self.rolling_hash = 0xcbf29ce484222325;
    }

    /// Records directed control-flow edge `(method_id, prev_pc -> cur_pc)`.
    /// Returns `true` iff this edge bucket was newly discovered.
    #[inline]
    pub fn record_edge(&mut self, method_id: u32, prev_pc: u32, cur_pc: u32) -> bool {
        let mut h = (method_id as u64).wrapping_mul(0x9E3779B97F4A7C15);
        h ^= (prev_pc as u64).wrapping_mul(0xBF58476D1CE4E5B9);
        h = h.rotate_left(27) ^ (cur_pc as u64).wrapping_mul(0x94D049BB133111EB);
        h ^= h >> 31;
        let bit_idx = (h as u16) as usize;
        let word_idx = bit_idx >> 6;
        let mask = 1u64 << (bit_idx & 63);
        let prev = self.words[word_idx];
        if (prev & mask) == 0 {
            self.words[word_idx] = prev | mask;
            self.unique_edges += 1;
            self.rolling_hash ^= h.wrapping_mul(0x100000001b3);
            self.rolling_hash = self.rolling_hash.rotate_left(13);
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn unique_edges(&self) -> usize {
        self.unique_edges
    }

    #[inline]
    pub fn coverage_hash(&self) -> u64 {
        self.rolling_hash
    }

    /// Quantized coverage bucket for Go-Explore state keys (log2-scaled + coarse hash).
    #[inline]
    pub fn coverage_bucket(&self) -> u64 {
        let scale = (self.unique_edges / 16) as u64;
        (scale << 32) | (self.rolling_hash & 0xFFFF_FFFF)
    }

    /// Merges any newly discovered bits from `other` into `self`, returning the number of newly added edges.
    pub fn merge_from(&mut self, other: &EdgeCoverageBitmap) -> usize {
        let mut added = 0usize;
        for (i, &other_w) in other.words.iter().enumerate() {
            let diff = other_w & !self.words[i];
            if diff != 0 {
                let n = diff.count_ones() as usize;
                added += n;
                self.words[i] |= other_w;
                self.rolling_hash ^= diff.wrapping_mul((i as u64).wrapping_add(0x9E3779B9));
                self.rolling_hash = self.rolling_hash.rotate_left(11);
            }
        }
        self.unique_edges += added;
        added
    }

    pub fn raw_words(&self) -> &[u64; 1024] {
        &self.words
    }
}

/// Mutable opt-in White-Box state stored on `VmContext` (`None` when disabled).
#[derive(Debug, Clone, Default)]
pub struct WhiteBoxState {
    /// Texts drawn since the beginning of the active frame render pass.
    pub staging_frame_texts: Vec<FrameTextEntry>,
    /// Texts belonging to the most recently published (`screen_dirty`) frame.
    pub last_frame_texts: Vec<FrameTextEntry>,
    pub staging_canvas_events: Vec<CanvasObsEvent>,
    pub last_frame_canvas_events: Vec<CanvasObsEvent>,
    pub coverage: EdgeCoverageBitmap,
    pub recent_exceptions: VecDeque<ExceptionRecord>,
    pub unhandled_api_counts: HashMap<String, UnhandledApiRecord>,
    pub unhandled_api_order: VecDeque<String>,
}

impl WhiteBoxState {
    pub fn new() -> Self {
        Self {
            staging_frame_texts: Vec::with_capacity(32),
            last_frame_texts: Vec::with_capacity(32),
            staging_canvas_events: Vec::with_capacity(32),
            last_frame_canvas_events: Vec::with_capacity(32),
            coverage: EdgeCoverageBitmap::new(),
            recent_exceptions: VecDeque::with_capacity(WHITEBOX_RING_CAPACITY),
            unhandled_api_counts: HashMap::new(),
            unhandled_api_order: VecDeque::with_capacity(WHITEBOX_RING_CAPACITY),
        }
    }

    #[inline]
    pub fn record_text(&mut self, text: String, x: i32, y: i32, anchor: i32, target: &str) {
        if text.is_empty() || self.staging_frame_texts.len() >= MAX_FRAME_TEXTS_PER_RENDER {
            return;
        }
        self.staging_frame_texts.push(FrameTextEntry {
            text,
            x,
            y,
            anchor,
            target: target.to_string(),
        });
    }

    /// Commits `staging_frame_texts` into `last_frame_texts` when a frame is published.
    #[inline]
    pub fn commit_frame_texts(&mut self) {
        if !self.staging_frame_texts.is_empty() {
            self.last_frame_texts.clear();
            self.last_frame_texts.append(&mut self.staging_frame_texts);
        }
    }

    #[inline]
    pub fn record_canvas_event(
        &mut self,
        kind: CanvasObsKind,
        object_id: u32,
        x: i32,
        y: i32,
        value: i32,
    ) {
        if self.staging_canvas_events.len() >= MAX_CANVAS_EVENTS_PER_RENDER {
            return;
        }
        self.staging_canvas_events.push(CanvasObsEvent {
            tick: 0,
            kind,
            object_id,
            x,
            y,
            value,
        });
    }

    #[inline]
    pub fn commit_frame_canvas_events(&mut self, tick: u64) {
        if !self.staging_canvas_events.is_empty() {
            self.last_frame_canvas_events.clear();
            for mut ev in self.staging_canvas_events.drain(..) {
                ev.tick = tick;
                self.last_frame_canvas_events.push(ev);
            }
        }
    }

    #[inline]
    pub fn clear_frame_texts(&mut self) {
        self.staging_frame_texts.clear();
        self.last_frame_texts.clear();
    }

    pub fn current_frame_texts(&self) -> &[FrameTextEntry] {
        if !self.last_frame_texts.is_empty() {
            &self.last_frame_texts
        } else {
            &self.staging_frame_texts
        }
    }

    pub fn record_exception(&mut self, rec: ExceptionRecord) {
        if self.recent_exceptions.len() >= WHITEBOX_RING_CAPACITY {
            self.recent_exceptions.pop_front();
        }
        self.recent_exceptions.push_back(rec);
    }

    pub fn record_unhandled_api(&mut self, tick: u64, signature: String) {
        if let Some(existing) = self.unhandled_api_counts.get_mut(&signature) {
            existing.last_tick = tick;
            existing.count = existing.count.saturating_add(1);
            return;
        }
        if self.unhandled_api_order.len() >= WHITEBOX_RING_CAPACITY {
            if let Some(evicted) = self.unhandled_api_order.pop_front() {
                self.unhandled_api_counts.remove(&evicted);
            }
        }
        self.unhandled_api_order.push_back(signature.clone());
        self.unhandled_api_counts.insert(
            signature.clone(),
            UnhandledApiRecord {
                first_tick: tick,
                last_tick: tick,
                signature,
                count: 1,
            },
        );
    }

    pub fn recent_unhandled_apis(&self) -> Vec<UnhandledApiRecord> {
        self.unhandled_api_order
            .iter()
            .filter_map(|k| self.unhandled_api_counts.get(k).cloned())
            .collect()
    }
}
