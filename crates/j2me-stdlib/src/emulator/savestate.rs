//! `J2SS` Save-State serialization, `DeviceProfile`, and 10s `RewindBuffer`.

use super::J2meEmulator;
use crate::input::KeyInput;
use j2me_core::heap::object::{Heap, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::green_thread::{GreenThread, ThreadState};
use j2me_core::vm::frame::Frame;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedFrame {
    pub class_name: String,
    pub method_name: String,
    pub descriptor: String,
    pub pc: usize,
    pub locals: Vec<JavaValue>,
    pub stack: Vec<JavaValue>,
    pub sync_monitor: Option<ObjectId>,
    pub last_loop_target: usize,
    pub loop_iteration_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedThread {
    pub id: j2me_core::threads::green_thread::ThreadId,
    pub name: String,
    pub java_thread_obj: Option<ObjectId>,
    pub call_stack: Vec<SavedFrame>,
    pub state: ThreadState,
    pub priority: i32,
    pub instructions_executed: u64,
    pub pending_monitor_releases: Vec<ObjectId>,
    pub wait_start_instructions: u64,
    pub yield_count_in_frame: usize,
    pub consecutive_yields: usize,
    pub strict_mode: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedMediaSource {
    JarEntry(String),
    SessionBlob { hash: u64, len: usize },
    InlineBase64(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPlayer {
    pub id: i32,
    pub state: i32,
    pub content_type: String,
    pub volume: i32,
    pub loop_count: i32,
    pub media_time_ms: i64,
    pub media_hash: u64,
    pub source: SavedMediaSource,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorSaveState {
    pub version: u32,
    pub heap: Heap,
    pub static_fields: std::collections::HashMap<String, std::collections::HashMap<String, JavaValue>>,
    pub initialized_classes: std::collections::HashSet<String>,
    pub class_objects: std::collections::HashMap<String, ObjectId>,
    pub threads: Vec<SavedThread>,
    pub scheduler_current_index: usize,
    pub scheduler_current_time_ms: u64,
    pub scheduler_sub_ms_remainder: f64,
    pub scheduler_rational_remainder_numer: u64,
    pub monitors: std::collections::HashMap<ObjectId, j2me_core::threads::scheduler::MonitorState>,
    pub midlet_obj: Option<ObjectId>,
    pub is_running: bool,
    pub screen_width: u32,
    pub screen_height: u32,
    pub framebuffer: Vec<u32>,
    pub current_displayable: Option<ObjectId>,
    pub is_app_paused: bool,
    pub suppress_key_events: bool,
    pub rng_seed: u64,
    pub graphics: crate::midp::lcdui::graphics::Graphics,
    pub graphics_contexts: std::collections::HashMap<ObjectId, crate::bridge::context::GraphicsContext>,
    pub dg_to_graphics: std::collections::HashMap<ObjectId, ObjectId>,
    pub images: std::collections::HashMap<ObjectId, crate::midp::lcdui::image::Image>,
    pub game_canvas_buffers: std::collections::HashMap<ObjectId, Vec<u32>>,
    pub game_canvas_suppress_keys: std::collections::HashMap<ObjectId, bool>,
    pub lists: std::collections::HashMap<ObjectId, crate::bridge::context::ListState>,
    pub text_boxes: std::collections::HashMap<ObjectId, crate::bridge::context::TextBoxState>,
    pub forms: std::collections::HashMap<ObjectId, crate::bridge::context::FormState>,
    pub string_items: std::collections::HashMap<ObjectId, crate::bridge::context::StringItemState>,
    pub sprites: std::collections::HashMap<ObjectId, crate::bridge::context::SpriteState>,
    pub tiled_layers: std::collections::HashMap<ObjectId, crate::bridge::context::TiledLayerState>,
    pub layer_managers: std::collections::HashMap<ObjectId, crate::bridge::context::LayerManagerState>,
    pub dates: std::collections::HashMap<ObjectId, i64>,
    pub volume_controls: std::collections::HashMap<ObjectId, crate::bridge::context::VolumeControlState>,
    pub player_volume_controls: std::collections::HashMap<ObjectId, ObjectId>,
    pub m3g_children: std::collections::HashMap<ObjectId, Vec<ObjectId>>,
    pub m3g_transforms: std::collections::HashMap<ObjectId, crate::m3d::Mat4>,
    #[serde(default)]
    pub m3g_camera_projections: std::collections::HashMap<ObjectId, crate::m3d::Mat4>,
    pub displayable_commands: std::collections::HashMap<ObjectId, crate::bridge::context::DisplayableCommands>,
    pub rms: crate::midp::rms::record_store::RmsManager,
    #[serde(default = "default_strict_mode")]
    pub strict_mode: bool,
    #[serde(default)]
    pub erroneous_classes: std::collections::HashSet<String>,
    #[serde(default)]
    pub scheduler_total_completed_instructions: u64,
    #[serde(default)]
    pub scheduler_total_completed_critical_exceptions_caught: u64,
    #[serde(default)]
    pub is_destroyed: bool,
    #[serde(default)]
    pub timers: crate::timer::TimerManager,
    #[serde(default)]
    pub tick_count: u64,
    #[serde(default)]
    pub players: Option<std::collections::BTreeMap<ObjectId, SavedPlayer>>,
    #[serde(default = "default_next_player_id")]
    pub next_player_id: i32,
    #[serde(default)]
    pub device_profile: Option<DeviceProfile>,
    #[serde(default)]
    pub m3g_transform_components:
        std::collections::HashMap<ObjectId, crate::bridge::context::M3gTransformComponents>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[allow(non_camel_case_types)]
pub enum DeviceProfile {
    #[default]
    Generic240x320,
    NokiaS40_128x160,
    NokiaS60_176x208,
    NokiaN95_240x320,
    SonyEricssonJP8_240x320,
    MotorolaV3_176x220,
}

impl DeviceProfile {
    pub fn from_id(id: u32) -> Self {
        match id {
            1 => Self::NokiaS40_128x160,
            2 => Self::NokiaS60_176x208,
            3 => Self::NokiaN95_240x320,
            4 => Self::SonyEricssonJP8_240x320,
            5 => Self::MotorolaV3_176x220,
            _ => Self::Generic240x320,
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Generic240x320 | Self::NokiaN95_240x320 | Self::SonyEricssonJP8_240x320 => {
                (240, 320)
            }
            Self::NokiaS40_128x160 => (128, 160),
            Self::NokiaS60_176x208 => (176, 208),
            Self::MotorolaV3_176x220 => (176, 220),
        }
    }

    pub fn platform_name(&self) -> &'static str {
        match self {
            Self::Generic240x320 => "j2me-midp20",
            Self::NokiaS40_128x160 => "Nokia6230i/03.80",
            Self::NokiaS60_176x208 => "NokiaN70/5.0638.3.0.1",
            Self::NokiaN95_240x320 => "NokiaN95/35.0.002",
            Self::SonyEricssonJP8_240x320 => "SonyEricssonK800i/R1CB",
            Self::MotorolaV3_176x220 => "MotorolaV3/08.B4.85R",
        }
    }

    pub fn target_fps(&self) -> u32 {
        match self {
            Self::NokiaS40_128x160 => 20,
            Self::MotorolaV3_176x220 => 25,
            _ => 30,
        }
    }
}

/// Default memory cap (12 MiB) for the rewind keyframe ring buffer.
pub const DEFAULT_REWIND_MAX_TOTAL_BYTES: usize = 12 * 1024 * 1024;

/// Maximum raw media size (256 KiB) inlined as Base64 in non-rewind save-states.
const MAX_INLINE_MEDIA_BYTES: usize = 256 * 1024;

/// Maximum inflated SaveState payload size (128 MiB).
const MAX_SAVESTATE_UNCOMPRESSED_BYTES: usize = 128 * 1024 * 1024;

/// 10-second `J2SS` keyframe ring buffer (default disabled for zero CLI/fuzzer overhead).
pub struct RewindBuffer {
    pub enabled: bool,
    pub keyframe_interval_ticks: u64,
    pub max_keyframes: usize,
    pub max_total_bytes: usize,
    pub keyframes: std::collections::VecDeque<(u64, Vec<u8>)>,
}

impl Default for RewindBuffer {
    fn default() -> Self {
        Self {
            enabled: false,
            keyframe_interval_ticks: 15, // 0.5s at 30 FPS
            max_keyframes: 22,           // >= 10 seconds of history
            max_total_bytes: DEFAULT_REWIND_MAX_TOTAL_BYTES,
            keyframes: std::collections::VecDeque::new(),
        }
    }
}

impl RewindBuffer {
    pub fn total_bytes(&self) -> usize {
        self.keyframes.iter().map(|(_, b)| b.len()).sum()
    }
}

fn default_strict_mode() -> bool {
    true
}

fn default_next_player_id() -> i32 {
    1
}

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(input.len().div_ceil(3).saturating_mul(4));
    let mut i = 0;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(B64_TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(B64_TABLE[(n & 0x3F) as usize] as char);
        i += 3;
    }
    match input.len() - i {
        1 => {
            let n = (input[i] as u32) << 16;
            out.push(B64_TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(B64_TABLE[((n >> 12) & 0x3F) as usize] as char);
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
            out.push(B64_TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(B64_TABLE[((n >> 12) & 0x3F) as usize] as char);
            out.push(B64_TABLE[((n >> 6) & 0x3F) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

#[inline]
fn base64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err("Invalid Base64 length".to_string());
    }
    let mut out = Vec::with_capacity((bytes.len() / 4).saturating_mul(3));
    let (chunks, _) = bytes.as_chunks::<4>();
    let total_chunks = chunks.len();
    for (chunk_idx, chunk) in chunks.iter().enumerate() {
        let is_last = chunk_idx + 1 == total_chunks;
        let pad = if chunk[3] == b'=' {
            if chunk[2] == b'=' {
                2
            } else {
                1
            }
        } else {
            0
        };
        if pad > 0 && !is_last {
            return Err("Unexpected Base64 padding before end".to_string());
        }
        let v0 = base64_val(chunk[0]).ok_or_else(|| "Invalid Base64 character".to_string())?;
        let v1 = base64_val(chunk[1]).ok_or_else(|| "Invalid Base64 character".to_string())?;
        out.push((v0 << 2) | (v1 >> 4));
        if pad < 2 {
            let v2 = base64_val(chunk[2]).ok_or_else(|| "Invalid Base64 character".to_string())?;
            out.push((v1 << 4) | (v2 >> 2));
            if pad == 0 {
                let v3 =
                    base64_val(chunk[3]).ok_or_else(|| "Invalid Base64 character".to_string())?;
                out.push((v2 << 6) | v3);
            }
        }
    }
    Ok(out)
}

impl J2meEmulator {
    pub fn set_device_profile(&mut self, profile: DeviceProfile) {
        self.device_profile = profile;
        self.target_fps = profile.target_fps();
        self.context.target_fps = profile.target_fps();
        self.context.platform_name = profile.platform_name().to_string();
    }

    pub fn enable_rewind(&mut self, enabled: bool) {
        self.rewind.enabled = enabled;
        if !enabled {
            self.rewind.keyframes.clear();
        }
    }

    pub fn rewind_available_ticks(&self) -> u64 {
        if let Some((oldest_tick, _)) = self.rewind.keyframes.front() {
            self.context.tick_count.saturating_sub(*oldest_tick)
        } else {
            0
        }
    }

    pub(super) fn maybe_capture_rewind_keyframe(&mut self) {
        if !self.rewind.enabled || !self.is_running || self.rewind.keyframe_interval_ticks == 0 {
            return;
        }
        let tc = self.context.tick_count;
        if tc > 0 && tc.is_multiple_of(self.rewind.keyframe_interval_ticks) {
            self.context.cache_active_player_blobs();
            let bytes = self.export_savestate_internal(true);
            if self.rewind.max_keyframes == 0 || bytes.len() > self.rewind.max_total_bytes {
                return;
            }
            while self.rewind.keyframes.len() >= self.rewind.max_keyframes
                || self.rewind.total_bytes().saturating_add(bytes.len())
                    > self.rewind.max_total_bytes
            {
                if self.rewind.keyframes.pop_front().is_none() {
                    break;
                }
            }
            if self.rewind.total_bytes().saturating_add(bytes.len()) <= self.rewind.max_total_bytes
            {
                self.rewind.keyframes.push_back((tc, bytes));
            }
        }
    }

    /// Rewinds emulator state by up to `ticks_back` ticks using the `J2SS` keyframe ring buffer.
    /// Returns the restored `tick_count`.
    pub fn rewind_ticks(&mut self, ticks_back: u64) -> Result<u64, String> {
        if self.rewind.keyframes.is_empty() {
            return Err("Rewind buffer is empty".to_string());
        }
        let target_tick = self.context.tick_count.saturating_sub(ticks_back);
        let idx = self
            .rewind
            .keyframes
            .iter()
            .rposition(|(tc, _)| *tc <= target_tick)
            .unwrap_or(0);
        let (restored_tick, bytes) = self
            .rewind
            .keyframes
            .get(idx)
            .cloned()
            .ok_or_else(|| "Rewind keyframe index out of bounds".to_string())?;
        self.import_savestate(&bytes)?;
        self.context.tick_count = restored_tick;
        self.rewind.keyframes.truncate(idx + 1);
        Ok(restored_tick)
    }

    /// Exports a full compressed VM Save-State (`J2SS` header + deflate-compressed JSON snapshot).
    pub fn export_savestate(&self) -> Vec<u8> {
        self.export_savestate_internal(false)
    }

    pub(super) fn export_savestate_internal(&self, for_rewind: bool) -> Vec<u8> {
        let saved_threads: Vec<SavedThread> = self
            .scheduler
            .threads
            .iter()
            .map(|t| SavedThread {
                id: t.id,
                name: t.name.clone(),
                java_thread_obj: t.java_thread_obj,
                call_stack: t
                    .call_stack
                    .iter()
                    .map(|f| SavedFrame {
                        class_name: f.class_name.clone(),
                        method_name: f.method_name.clone(),
                        descriptor: f.descriptor.clone(),
                        pc: f.pc,
                        locals: f.locals.clone(),
                        stack: f.stack.clone(),
                        sync_monitor: f.sync_monitor,
                        last_loop_target: f.last_loop_target,
                        loop_iteration_count: f.loop_iteration_count,
                    })
                    .collect(),
                state: t.state.clone(),
                priority: t.priority,
                instructions_executed: t.instructions_executed,
                pending_monitor_releases: t.pending_monitor_releases.clone(),
                wait_start_instructions: t.wait_start_instructions,
                yield_count_in_frame: t.yield_count_in_frame,
                consecutive_yields: t.consecutive_yields,
                strict_mode: t.strict_mode,
            })
            .collect();

        let erroneous_classes: std::collections::HashSet<String> = self
            .class_loader
            .class_init_states
            .borrow()
            .iter()
            .filter_map(|(cls, state)| {
                if *state == j2me_core::vm::class_loader::ClassInitState::Erroneous {
                    Some(cls.clone())
                } else {
                    None
                }
            })
            .collect();

        let mut saved_players = std::collections::BTreeMap::new();
        for (&obj_id, player) in &self.context.players {
            let media_bytes = player.media_data.as_slice();
            let media_hash = if player.media_hash != 0 || media_bytes.is_empty() {
                player.media_hash
            } else {
                crate::media::manager::Player::compute_media_hash(media_bytes)
            };
            let source = if let Some(ref jar_path) = player.media_source_jar_path {
                SavedMediaSource::JarEntry(jar_path.clone())
            } else if for_rewind {
                SavedMediaSource::SessionBlob {
                    hash: media_hash,
                    len: media_bytes.len(),
                }
            } else if media_bytes.len() <= MAX_INLINE_MEDIA_BYTES {
                SavedMediaSource::InlineBase64(base64_encode(media_bytes))
            } else {
                SavedMediaSource::SessionBlob {
                    hash: media_hash,
                    len: media_bytes.len(),
                }
            };
            saved_players.insert(
                obj_id,
                SavedPlayer {
                    id: player.id,
                    state: player.state,
                    content_type: player.content_type.clone(),
                    volume: player.volume,
                    loop_count: player.loop_count,
                    media_time_ms: player.media_time(),
                    media_hash,
                    source,
                },
            );
        }

        let scheduler_current_index = if saved_threads.is_empty() {
            0
        } else {
            self.scheduler.current_index % saved_threads.len()
        };

        let state = EmulatorSaveState {
            version: 1,
            heap: self.heap.clone(),
            static_fields: self.class_loader.static_fields_snapshot(),
            initialized_classes: self.class_loader.initialized_classes.clone(),
            class_objects: self.class_loader.class_objects.clone(),
            threads: saved_threads,
            scheduler_current_index,
            scheduler_current_time_ms: self.scheduler.current_time_ms,
            scheduler_sub_ms_remainder: self.scheduler.sub_ms_remainder,
            scheduler_rational_remainder_numer: self.scheduler.rational_remainder_numer,
            monitors: self.scheduler.monitors.clone(),
            midlet_obj: self.midlet_obj,
            is_running: self.is_running,
            screen_width: self.context.screen_width,
            screen_height: self.context.screen_height,
            framebuffer: self.context.framebuffer.clone(),
            current_displayable: self.context.current_displayable,
            is_app_paused: self.context.is_app_paused,
            suppress_key_events: self.context.suppress_key_events,
            rng_seed: self.context.rng_seed,
            graphics: self.context.graphics.clone(),
            graphics_contexts: self.context.graphics_contexts.clone(),
            dg_to_graphics: self.context.dg_to_graphics.clone(),
            images: self.context.images.clone(),
            game_canvas_buffers: self.context.game_canvas_buffers.clone(),
            game_canvas_suppress_keys: self.context.game_canvas_suppress_keys.clone(),
            lists: self.context.lists.clone(),
            text_boxes: self.context.text_boxes.clone(),
            forms: self.context.forms.clone(),
            string_items: self.context.string_items.clone(),
            sprites: self.context.sprites.clone(),
            tiled_layers: self.context.tiled_layers.clone(),
            layer_managers: self.context.layer_managers.clone(),
            dates: self.context.dates.clone(),
            volume_controls: self.context.volume_controls.clone(),
            player_volume_controls: self.context.player_volume_controls.clone(),
            m3g_children: self.context.m3g_children.clone(),
            m3g_transforms: self.context.m3g_transforms.clone(),
            m3g_camera_projections: self.context.m3g_camera_projections.clone(),
            displayable_commands: self.context.displayable_commands.clone(),
            rms: self.context.rms.clone(),
            strict_mode: self.context.strict_mode,
            erroneous_classes,
            scheduler_total_completed_instructions: self.scheduler.total_completed_instructions,
            scheduler_total_completed_critical_exceptions_caught: self
                .scheduler
                .total_completed_critical_exceptions_caught,
            is_destroyed: self.context.is_destroyed,
            timers: self.context.timers.clone(),
            tick_count: self.context.tick_count,
            players: Some(saved_players),
            next_player_id: self.context.next_player_id,
            device_profile: Some(self.device_profile),
            m3g_transform_components: self.context.m3g_transform_components.clone(),
        };

        let json_bytes = serde_json::to_vec(&state).unwrap_or_default();
        let deflate_level = if for_rewind { 1 } else { 6 };
        let compressed = miniz_oxide::deflate::compress_to_vec(&json_bytes, deflate_level);
        let mut out = Vec::with_capacity(8 + compressed.len());
        out.extend_from_slice(b"J2SS");
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&compressed);
        out
    }

    /// Restores a full compressed VM Save-State created by `export_savestate`.
    pub fn import_savestate(&mut self, data: &[u8]) -> Result<(), String> {
        if data.len() < 8 || &data[..4] != b"J2SS" {
            return Err("Invalid SaveState magic header".to_string());
        }
        let uncompressed_len =
            u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
        if uncompressed_len > MAX_SAVESTATE_UNCOMPRESSED_BYTES {
            return Err("SaveState uncompressed size exceeds 128 MB limit".to_string());
        }
        let decompressed = miniz_oxide::inflate::decompress_to_vec_with_limit(
            &data[8..],
            MAX_SAVESTATE_UNCOMPRESSED_BYTES,
        )
        .map_err(|_| "Failed to decompress SaveState payload".to_string())?;
        if decompressed.len() != uncompressed_len {
            return Err(format!(
                "SaveState length mismatch: header declares {} bytes, inflated {}",
                uncompressed_len,
                decompressed.len()
            ));
        }
        let state: EmulatorSaveState = serde_json::from_slice(&decompressed)
            .map_err(|e| format!("Failed to deserialize SaveState: {}", e))?;

        if state.version != 1 {
            return Err(format!("Unsupported SaveState version: {}", state.version));
        }
        if state.screen_width == 0
            || state.screen_height == 0
            || state.screen_width > 2048
            || state.screen_height > 2048
        {
            return Err(format!(
                "Invalid SaveState screen dimensions: {}x{}",
                state.screen_width, state.screen_height
            ));
        }
        let expected_pixels =
            (state.screen_width as usize).saturating_mul(state.screen_height as usize);
        if state.framebuffer.len() != expected_pixels {
            return Err(format!(
                "SaveState framebuffer length mismatch: expected {} pixels for {}x{}, got {}",
                expected_pixels,
                state.screen_width,
                state.screen_height,
                state.framebuffer.len()
            ));
        }
        if state.threads.is_empty() {
            if state.scheduler_current_index != 0 {
                return Err(format!(
                    "Invalid SaveState scheduler_current_index {} for empty thread list",
                    state.scheduler_current_index
                ));
            }
        } else if state.scheduler_current_index >= state.threads.len() {
            return Err(format!(
                "Invalid SaveState scheduler_current_index {} for {} threads",
                state.scheduler_current_index,
                state.threads.len()
            ));
        }

        // Validate and decode any inline Base64 media payloads before mutating emulator state.
        let mut decoded_inline_media: std::collections::HashMap<ObjectId, Vec<u8>> =
            std::collections::HashMap::new();
        if let Some(ref saved_players) = state.players {
            for (&obj_id, sp) in saved_players {
                if let SavedMediaSource::InlineBase64(ref b64) = sp.source {
                    let bytes = base64_decode(b64).map_err(|e| {
                        format!(
                            "Invalid inline Base64 media for player {:?}: {}",
                            obj_id, e
                        )
                    })?;
                    decoded_inline_media.insert(obj_id, bytes);
                }
            }
        }

        let mut restored_threads = Vec::with_capacity(state.threads.len());
        for st in state.threads {
            let mut call_stack = Vec::with_capacity(st.call_stack.len());
            for sf in st.call_stack {
                let (instructions, exception_table, pc_map, method_id) = if let Some(m) = self
                    .class_loader
                    .find_method(&sf.class_name, &sf.method_name, &sf.descriptor)
                {
                    (
                        Arc::clone(&m.instructions),
                        m.exception_table.clone(),
                        Arc::clone(&m.pc_map),
                        m.method_id,
                    )
                } else {
                    (
                        Arc::new(vec![j2me_core::vm::instruction::Instruction::Return]),
                        Vec::new(),
                        Arc::new(std::collections::HashMap::new()),
                        0,
                    )
                };
                call_stack.push(Frame {
                    class_name: sf.class_name,
                    method_name: sf.method_name,
                    descriptor: sf.descriptor,
                    instructions,
                    pc: sf.pc,
                    locals: sf.locals,
                    stack: sf.stack,
                    exception_table,
                    pc_map,
                    sync_monitor: sf.sync_monitor,
                    last_loop_target: sf.last_loop_target,
                    loop_iteration_count: sf.loop_iteration_count,
                    method_id,
                    prev_pc: u32::MAX,
                });
            }
            restored_threads.push(GreenThread {
                id: st.id,
                name: st.name,
                java_thread_obj: st.java_thread_obj,
                call_stack,
                state: st.state,
                priority: st.priority,
                instructions_executed: st.instructions_executed,
                exceptions_thrown: 0,
                exceptions_caught: 0,
                critical_exceptions_caught: 0,
                caught_exception_classes: std::collections::HashSet::new(),
                exceptions_uncaught: 0,
                auto_healing_count: 0,
                last_auto_healing_signature: None,
                last_exception_event: None,
                auto_healing_events: Vec::new(),
                pending_monitor_releases: st.pending_monitor_releases,
                wait_start_instructions: st.wait_start_instructions,
                yield_count_in_frame: st.yield_count_in_frame,
                consecutive_yields: st.consecutive_yields,
                strict_mode: st.strict_mode,
                frame_pool: Vec::with_capacity(16),
            });
        }

        self.heap = state.heap;
        self.class_loader.static_fields = state.static_fields;
        self.class_loader.sync_static_fields_to_slots();
        self.class_loader.static_version = self.class_loader.static_version.wrapping_add(1).max(1);
        self.class_loader.initialized_classes = state.initialized_classes;
        for err_cls in &state.erroneous_classes {
            self.class_loader.initialized_classes.remove(err_cls);
        }
        {
            let mut states = self.class_loader.class_init_states.borrow_mut();
            states.clear();
            for cls in &self.class_loader.initialized_classes {
                states.insert(
                    cls.clone(),
                    j2me_core::vm::class_loader::ClassInitState::Initialized,
                );
            }
            for cls in &state.erroneous_classes {
                states.insert(
                    cls.clone(),
                    j2me_core::vm::class_loader::ClassInitState::Erroneous,
                );
            }
        }
        self.class_loader.class_objects = state.class_objects;
        self.scheduler.threads = restored_threads;
        self.scheduler.current_index = state.scheduler_current_index;
        self.scheduler.current_time_ms = state.scheduler_current_time_ms;
        self.scheduler.sub_ms_remainder = state.scheduler_sub_ms_remainder;
        self.scheduler.rational_remainder_numer = state.scheduler_rational_remainder_numer;
        self.scheduler.total_completed_instructions = state.scheduler_total_completed_instructions;
        self.scheduler.total_completed_critical_exceptions_caught =
            state.scheduler_total_completed_critical_exceptions_caught;
        self.scheduler.monitors = state.monitors;
        self.context.strict_mode = state.strict_mode;
        self.scheduler.strict_mode = state.strict_mode;
        self.midlet_obj = state.midlet_obj;
        self.is_running = state.is_running;
        self.context.screen_width = state.screen_width;
        self.context.screen_height = state.screen_height;
        self.context.framebuffer = state.framebuffer;
        self.context.current_displayable = state.current_displayable;
        self.last_displayable = None;
        self.quiescent_wait_ms = 0.0;
        self.last_periodic_gc_ms = self.scheduler.current_time_ms;
        self.context.fb_published_this_tick = false;
        self.context.command_menu_open = false;
        self.context.command_menu_index = 0;
        self.context.is_app_paused = state.is_app_paused;
        self.context.suppress_key_events = state.suppress_key_events;
        self.context.rng_seed = state.rng_seed;
        self.context.graphics = state.graphics;
        self.context.graphics_contexts = state.graphics_contexts;
        self.context.dg_to_graphics = state.dg_to_graphics;
        self.context.images = state.images;
        self.context.game_canvas_buffers = state.game_canvas_buffers;
        self.context.game_canvas_suppress_keys = state.game_canvas_suppress_keys;
        self.context.lists = state.lists;
        self.context.text_boxes = state.text_boxes;
        self.context.forms = state.forms;
        self.context.string_items = state.string_items;
        self.context.sprites = state.sprites;
        self.context.tiled_layers = state.tiled_layers;
        self.context.layer_managers = state.layer_managers;
        self.context.dates = state.dates;
        self.context.volume_controls = state.volume_controls;
        self.context.player_volume_controls = state.player_volume_controls;
        self.context.m3g_children = state.m3g_children;
        self.context.m3g_transforms = state.m3g_transforms;
        self.context.m3g_transform_components = state.m3g_transform_components;
        self.context.m3g_camera_projections = state.m3g_camera_projections;
        self.context.m3g_bound_target = None;
        self.context.displayable_commands = state.displayable_commands;
        self.context.rms = state.rms;
        self.context.is_destroyed = state.is_destroyed;
        self.context.timers = state.timers;
        if let Some(profile) = state.device_profile {
            self.device_profile = profile;
            self.context.platform_name = profile.platform_name().to_string();
        }
        if state.tick_count > 0 {
            self.context.tick_count = state.tick_count;
        }
        self.clear_audio();

        // Restore MMAPI players
        if let Some(saved_players) = state.players {
            let mut existing_players = std::mem::take(&mut self.context.players);
            for p in existing_players.values() {
                if !p.media_data.is_empty() {
                    self.context
                        .cache_media_blob(p.media_hash, Arc::clone(&p.media_data));
                }
            }
            let target_sr = self.context.audio.sample_rate;
            let mut restored_players = std::collections::BTreeMap::new();
            let mut max_player_id = 0i32;

            for (obj_id, sp) in saved_players {
                if self.heap.get(obj_id).is_none() {
                    continue;
                }
                max_player_id = max_player_id.max(sp.id);

                let reused = match existing_players.get(&obj_id) {
                    Some(existing)
                        if existing.id == sp.id
                            && existing.media_hash == sp.media_hash
                            && existing.content_type == sp.content_type
                            && existing.sample_rate == target_sr =>
                    {
                        existing_players.remove(&obj_id)
                    }
                    _ => None,
                };

                let mut player = if let Some(mut p) = reused {
                    if let SavedMediaSource::JarEntry(ref path) = sp.source {
                        if p.media_source_jar_path.is_none() {
                            p.media_source_jar_path = Some(path.clone());
                        }
                    }
                    p
                } else {
                    let (bytes, jar_path) = match &sp.source {
                        SavedMediaSource::JarEntry(path) => {
                            let b = self
                                .context
                                .jar
                                .as_ref()
                                .and_then(|j| j.get_entry(path))
                                .map(|s| s.to_vec())
                                .or_else(|| {
                                    self.context
                                        .media_blob_cache
                                        .get(&sp.media_hash)
                                        .map(|arc| (**arc).clone())
                                })
                                .unwrap_or_default();
                            (b, Some(path.clone()))
                        }
                        SavedMediaSource::SessionBlob { hash, .. } => {
                            let b = self
                                .context
                                .media_blob_cache
                                .get(hash)
                                .or_else(|| self.context.media_blob_cache.get(&sp.media_hash))
                                .map(|arc| (**arc).clone())
                                .unwrap_or_default();
                            (b, None)
                        }
                        SavedMediaSource::InlineBase64(_) => {
                            let b = decoded_inline_media.remove(&obj_id).unwrap_or_default();
                            (b, None)
                        }
                    };
                    let mut p = crate::media::manager::Player::new(
                        sp.id,
                        &sp.content_type,
                        bytes,
                        target_sr,
                    );
                    p.media_source_jar_path = jar_path;
                    if !p.media_data.is_empty() && p.media_source_jar_path.is_none() {
                        self.context
                            .cache_media_blob(p.media_hash, Arc::clone(&p.media_data));
                    }
                    p
                };

                player.restore_playback(sp.state, sp.volume, sp.loop_count, sp.media_time_ms);
                restored_players.insert(obj_id, player);
            }

            self.context.players = restored_players;
            self.context.next_player_id = state
                .next_player_id
                .max(max_player_id.saturating_add(1))
                .max(1);
        } else {
            // Legacy v1 SaveState without serialized `players`: retain only live player peers
            self.context
                .players
                .retain(|id, _| self.heap.get(*id).is_some());
            let max_existing = self
                .context
                .players
                .values()
                .map(|p| p.id)
                .max()
                .unwrap_or(0);
            self.context.next_player_id = self
                .context
                .next_player_id
                .max(state.next_player_id)
                .max(max_existing.saturating_add(1))
                .max(1);
        }

        self.context.key_states = 0;
        self.context.latched_key_states = 0;
        self.context.held_keys.clear();
        self.context.ui_queue.clear();
        self.context.call_serially_executed_this_tick.clear();
        self.context.deferred_call_serially.clear();
        self.input = KeyInput::new();
        self.context.screen_dirty = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip_and_validation() {
        let vectors: &[(&[u8], &str)] = &[
            (b"", ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
        ];
        for &(raw, expected) in vectors {
            let encoded = base64_encode(raw);
            assert_eq!(encoded, expected);
            let decoded = base64_decode(&encoded).expect("valid base64");
            assert_eq!(decoded, raw);
        }
        let binary: Vec<u8> = (0..=255).collect();
        let enc = base64_encode(&binary);
        assert_eq!(base64_decode(&enc).expect("binary roundtrip"), binary);
        assert!(base64_decode("abc").is_err());
        assert!(base64_decode("ab=c").is_err());
        assert!(base64_decode("@@@@").is_err());
    }

    #[test]
    fn import_savestate_rejects_corrupted_length_version_framebuffer_and_index() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        let valid = emu.export_savestate();

        // 1. Corrupt uncompressed length header
        let mut bad_len = valid.clone();
        let fake_len = (u32::from_le_bytes([bad_len[4], bad_len[5], bad_len[6], bad_len[7]]) + 1)
            .to_le_bytes();
        bad_len[4..8].copy_from_slice(&fake_len);
        assert!(emu.import_savestate(&bad_len).is_err());

        // 2. Corrupt JSON fields (version != 1, bad framebuffer len, bad scheduler_current_index)
        let inflated = miniz_oxide::inflate::decompress_to_vec_with_limit(
            &valid[8..],
            MAX_SAVESTATE_UNCOMPRESSED_BYTES,
        )
        .expect("inflate valid");
        let base_state: EmulatorSaveState =
            serde_json::from_slice(&inflated).expect("deserialize valid");

        let pack = |s: &EmulatorSaveState| -> Vec<u8> {
            let json = serde_json::to_vec(s).expect("serialize");
            let comp = miniz_oxide::deflate::compress_to_vec(&json, 1);
            let mut out = Vec::with_capacity(8 + comp.len());
            out.extend_from_slice(b"J2SS");
            out.extend_from_slice(&(json.len() as u32).to_le_bytes());
            out.extend_from_slice(&comp);
            out
        };

        let mut bad_ver = base_state.clone();
        bad_ver.version = 2;
        assert!(emu.import_savestate(&pack(&bad_ver)).is_err());

        let mut bad_fb = base_state.clone();
        bad_fb.framebuffer.pop();
        assert!(emu.import_savestate(&pack(&bad_fb)).is_err());

        let mut bad_idx = base_state.clone();
        bad_idx.scheduler_current_index = 5;
        assert!(emu.import_savestate(&pack(&bad_idx)).is_err());
    }

    fn test_wav_bytes(rate: u32, frames: usize) -> Vec<u8> {
        let mut pcm = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = ((i as f32 * 0.05).sin() * 12000.0) as i16;
            pcm.extend_from_slice(&v.to_le_bytes());
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(&pcm);
        out
    }

    #[test]
    fn savestate_roundtrips_players_profile_and_m3g_components_and_rewind_zero_audio_bytes() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        emu.set_device_profile(DeviceProfile::MotorolaV3_176x220);
        assert_eq!(emu.get_target_fps(), 25);

        let p_obj = emu.heap.alloc_instance("javax/microedition/media/Player");
        let wav = test_wav_bytes(8000, 800);
        let (_, mut player) = emu.context.alloc_player("audio/x-wav", wav.clone());
        player.set_volume(75);
        player.set_loop_count(3);
        player.start(&mut emu.context.audio);
        player.set_media_time(40);
        emu.context.players.insert(p_obj, player);

        let node_obj = emu.heap.alloc_instance("javax/microedition/m3g/Node");
        let comp = crate::bridge::context::M3gTransformComponents {
            translation: [3.0, 4.0, 5.0],
            ..Default::default()
        };
        emu.context.m3g_transform_components.insert(node_obj, comp.clone());

        // 1. Rewind export uses SessionBlob (0 inline audio bytes) and deflate level 1
        let rewind_snap = emu.export_savestate_internal(true);
        let inflated_rw = miniz_oxide::inflate::decompress_to_vec_with_limit(
            &rewind_snap[8..],
            MAX_SAVESTATE_UNCOMPRESSED_BYTES,
        )
        .expect("inflate rewind");
        let rw_state: EmulatorSaveState =
            serde_json::from_slice(&inflated_rw).expect("deserialize rewind");
        let saved_p_rw = rw_state
            .players
            .as_ref()
            .and_then(|m| m.get(&p_obj))
            .expect("saved player in rewind");
        assert!(matches!(
            saved_p_rw.source,
            SavedMediaSource::SessionBlob { .. }
        ));

        // 2. Full export uses InlineBase64 for <= 256 KiB non-JAR media
        let full_snap = emu.export_savestate();
        let inflated_full = miniz_oxide::inflate::decompress_to_vec_with_limit(
            &full_snap[8..],
            MAX_SAVESTATE_UNCOMPRESSED_BYTES,
        )
        .expect("inflate full");
        let full_state: EmulatorSaveState =
            serde_json::from_slice(&inflated_full).expect("deserialize full");
        let saved_p_full = full_state
            .players
            .as_ref()
            .and_then(|m| m.get(&p_obj))
            .expect("saved player in full");
        assert!(matches!(
            saved_p_full.source,
            SavedMediaSource::InlineBase64(_)
        ));

        // 3. Import into fresh emulator restores Player, DeviceProfile, platform_name, and M3gTransformComponents
        let mut emu2 = J2meEmulator::new(240, 320, 44100);
        emu2.context.audio.write_sample(0.5);
        emu2.import_savestate(&full_snap).expect("import full");
        assert!(emu2.context.audio.is_empty(), "clear_audio must run on import");
        assert_eq!(emu2.device_profile, DeviceProfile::MotorolaV3_176x220);
        assert_eq!(
            emu2.context.platform_name,
            DeviceProfile::MotorolaV3_176x220.platform_name()
        );
        assert_eq!(
            emu2.context.m3g_transform_components.get(&node_obj),
            Some(&comp)
        );
        let restored_p = emu2.context.players.get(&p_obj).expect("player restored");
        assert_eq!(restored_p.state, crate::media::manager::STATE_STARTED);
        assert_eq!(restored_p.volume, 75);
        assert_eq!(restored_p.loop_count, 3);
        assert!((restored_p.media_time() - 40).abs() <= 2);

        // 4. Legacy v1 SaveState (players: None) retains live players and sweeps dead ones
        let mut legacy = full_state;
        legacy.players = None;
        let legacy_json = serde_json::to_vec(&legacy).expect("serialize legacy");
        let legacy_comp = miniz_oxide::deflate::compress_to_vec(&legacy_json, 1);
        let mut legacy_bytes = Vec::with_capacity(8 + legacy_comp.len());
        legacy_bytes.extend_from_slice(b"J2SS");
        legacy_bytes.extend_from_slice(&(legacy_json.len() as u32).to_le_bytes());
        legacy_bytes.extend_from_slice(&legacy_comp);
        emu2.import_savestate(&legacy_bytes).expect("import legacy v1");
        assert!(emu2.context.players.contains_key(&p_obj));
    }

    #[test]
    fn rewind_buffer_enforces_max_total_bytes_cap() {
        let mut emu = J2meEmulator::new(128, 128, 44100);
        emu.is_running = true;
        emu.enable_rewind(true);
        emu.rewind.keyframe_interval_ticks = 1;
        let single_size = emu.export_savestate_internal(true).len();
        emu.rewind.max_total_bytes = single_size.saturating_mul(2) + 512;

        for tc in 1..=5u64 {
            emu.context.tick_count = tc;
            emu.maybe_capture_rewind_keyframe();
            assert!(emu.rewind.total_bytes() <= emu.rewind.max_total_bytes);
        }
        assert!(emu.rewind.keyframes.len() <= 2);
        assert_eq!(emu.rewind.keyframes.back().map(|(t, _)| *t), Some(5));
    }
}
