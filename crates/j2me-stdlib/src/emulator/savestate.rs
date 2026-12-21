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

/// 10-second `J2SS` keyframe ring buffer (default disabled for zero CLI/fuzzer overhead).
pub struct RewindBuffer {
    pub enabled: bool,
    pub keyframe_interval_ticks: u64,
    pub max_keyframes: usize,
    pub keyframes: std::collections::VecDeque<(u64, Vec<u8>)>,
}

impl Default for RewindBuffer {
    fn default() -> Self {
        Self {
            enabled: false,
            keyframe_interval_ticks: 15, // 0.5s at 30 FPS
            max_keyframes: 22,           // >= 10 seconds of history
            keyframes: std::collections::VecDeque::new(),
        }
    }
}

fn default_strict_mode() -> bool {
    true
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
            let bytes = self.export_savestate();
            if self.rewind.keyframes.len() >= self.rewind.max_keyframes {
                self.rewind.keyframes.pop_front();
            }
            self.rewind.keyframes.push_back((tc, bytes));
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

        let state = EmulatorSaveState {
            version: 1,
            heap: self.heap.clone(),
            static_fields: self.class_loader.static_fields_snapshot(),
            initialized_classes: self.class_loader.initialized_classes.clone(),
            class_objects: self.class_loader.class_objects.clone(),
            threads: saved_threads,
            scheduler_current_index: self.scheduler.current_index,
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
        };

        let json_bytes = serde_json::to_vec(&state).unwrap_or_default();
        let compressed = miniz_oxide::deflate::compress_to_vec(&json_bytes, 6);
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
        if uncompressed_len > 128 * 1024 * 1024 {
            return Err("SaveState uncompressed size exceeds 128 MB limit".to_string());
        }
        let decompressed = miniz_oxide::inflate::decompress_to_vec(&data[8..])
            .map_err(|_| "Failed to decompress SaveState payload".to_string())?;
        let state: EmulatorSaveState = serde_json::from_slice(&decompressed)
            .map_err(|e| format!("Failed to deserialize SaveState: {}", e))?;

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
        self.context.m3g_camera_projections = state.m3g_camera_projections;
        self.context.displayable_commands = state.displayable_commands;
        self.context.rms = state.rms;
        self.context.is_destroyed = state.is_destroyed;
        self.context.timers = state.timers;
        if state.tick_count > 0 {
            self.context.tick_count = state.tick_count;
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
