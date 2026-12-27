use crate::media::manager::{AudioRingBuffer, Player};
use crate::midp::lcdui::graphics::Graphics;
use crate::midp::lcdui::image::Image;
use crate::midp::rms::record_store::RmsManager;
use j2me_core::heap::object::ObjectId;
use j2me_core::jar::jar_loader::JarArchive;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VirtualFsEntry {
    File(Vec<u8>),
    Dir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphicsTarget {
    Display,
    Image(ObjectId),
    GameCanvas(ObjectId),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphicsContext {
    pub graphics: Graphics,
    pub target: GraphicsTarget,
}

/// Hard cap (16 MiB) for session-level deduplicated audio media blobs referenced by `SavedMediaSource::SessionBlob`.
pub const MEDIA_BLOB_CACHE_MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct M3gTransformComponents {
    pub translation: [f32; 3],
    pub orientation: [f32; 4], // quaternion (x, y, z, w), default [0.0, 0.0, 0.0, 1.0]
    pub scale: [f32; 3],       // default [1.0, 1.0, 1.0]
    pub generic: crate::m3d::Mat4,
}

impl Default for M3gTransformComponents {
    fn default() -> Self {
        Self {
            translation: [0.0, 0.0, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            generic: crate::m3d::Mat4::identity(),
        }
    }
}

impl M3gTransformComponents {
    /// Computes the JSR-184 M3G composite transform matrix `T * R * S * generic`.
    pub fn composite_mat4(&self) -> crate::m3d::Mat4 {
        let mut m = crate::m3d::Mat4::identity();
        m.post_translate(
            self.translation[0],
            self.translation[1],
            self.translation[2],
        );
        m.post_rotate_quat(
            self.orientation[0],
            self.orientation[1],
            self.orientation[2],
            self.orientation[3],
        );
        m.post_scale(self.scale[0], self.scale[1], self.scale[2]);
        m.mul(&self.generic)
    }
}

pub struct VmContext {
    pub screen_width: u32,
    pub screen_height: u32,
    pub framebuffer: Vec<u32>, // RGBA8888 flat buffer
    pub screen_dirty: bool,
    pub repaint_requested: bool,
    pub graphics: Graphics,
    pub graphics_contexts: HashMap<ObjectId, GraphicsContext>,
    pub dg_to_graphics: HashMap<ObjectId, ObjectId>,
    pub images: HashMap<ObjectId, Image>,
    pub game_canvas_buffers: HashMap<ObjectId, Vec<u32>>,
    pub game_canvas_suppress_keys: HashMap<ObjectId, bool>,
    pub lists: HashMap<ObjectId, ListState>,
    pub text_boxes: HashMap<ObjectId, TextBoxState>,
    pub forms: HashMap<ObjectId, FormState>,
    pub string_items: HashMap<ObjectId, StringItemState>,
    pub sprites: HashMap<ObjectId, SpriteState>,
    pub tiled_layers: HashMap<ObjectId, TiledLayerState>,
    pub dates: HashMap<ObjectId, i64>,
    pub volume_controls: HashMap<ObjectId, VolumeControlState>,
    pub player_volume_controls: HashMap<ObjectId, ObjectId>,
    pub m3g_children: HashMap<ObjectId, Vec<ObjectId>>,
    pub renderer_3d: crate::m3d::SoftwareRenderer3D,
    pub m3g_bound_target: Option<GraphicsTarget>,
    pub m3g_transforms: HashMap<ObjectId, crate::m3d::Mat4>,
    pub m3g_transform_components: HashMap<ObjectId, M3gTransformComponents>,
    pub m3g_camera_projections: HashMap<ObjectId, crate::m3d::Mat4>,
    pub message_digests: HashMap<ObjectId, MessageDigestState>,
    pub layer_managers: HashMap<ObjectId, LayerManagerState>,
    pub rms: RmsManager,
    pub virtual_fs: HashMap<String, VirtualFsEntry>,
    pub audio: AudioRingBuffer,
    pub audio_api_invoked: bool,
    pub players: std::collections::BTreeMap<ObjectId, Player>,
    pub media_blob_cache: HashMap<u64, std::sync::Arc<Vec<u8>>>,
    media_blob_cache_order: std::collections::VecDeque<u64>,
    pub current_displayable: Option<ObjectId>,
    pub is_app_paused: bool,
    pub is_destroyed: bool,
    pub key_states: i32,
    pub latched_key_states: i32,
    pub held_keys: std::collections::HashSet<i32>,
    pub audio_sample_remainder: f64,
    pub suppress_key_events: bool,
    pub paint_calls_count: u64,
    pub tick_count: u64,
    pub fb_publishes_count: u64,
    pub fb_published_this_tick: bool,
    pub last_framebuffer_hash: u64,
    pub framebuffer_changes_count: u64,
    pub viewport_autofit_pending: bool,
    pub viewport_autofit_max_x: u32,
    pub viewport_autofit_max_y: u32,
    pub viewport_autofit_frames: u32,
    pub input_delivered_count: u64,
    pub input_affected_game_state: bool,
    pub rms_accessed_ok: bool,
    pub rms_round_trip_verified: bool,
    pub rms_writes_count: u64,
    pub rms_reads_count: u64,
    pub rms_errors_count: u64,
    pub last_input_event: Option<String>,
    pub last_native_call: Option<String>,
    pub strict_mode: bool,
    pub repaints_this_tick: u32,
    pub max_repaints_per_tick: u32,
    pub tick_budget_exhausted: bool,
    pub time_polls_this_tick: u32,
    pub target_fps: u32,
    pub platform_name: String,
    pub ui_queue: crate::ui::UiEventQueue,
    pub call_serially_executed_this_tick: std::collections::HashSet<ObjectId>,
    pub deferred_call_serially: Vec<ObjectId>,
    pub timers: crate::timer::TimerManager,
    pub vibration_active: bool,
    pub lights_level: i32,
    pub jar: Option<JarArchive>,
    pub jad: Option<j2me_core::jar::Jad>,
    pub jar_filename: Option<String>,
    pub rng_seed: u64,
    pub displayable_commands: HashMap<ObjectId, DisplayableCommands>,
    pub command_menu_open: bool,
    pub command_menu_index: usize,
    pub native_calls_count: u64,
    pub exceptions_count: u64,
    pub exception_telemetry: ExceptionTelemetry,
    pub unhandled_native_calls: u64,
    pub stdout_lines_printed: u64,
    pub vm_time_us: u64,
    pub scheduler_time_us: u64,
    pub rasterizer_time_us: u64,
    pub audio_time_us: u64,
    pub apis_invoked: std::collections::HashSet<String>,
    pub platform_apis_invoked: std::collections::HashSet<String>,
    pub guest_methods_invoked: std::collections::HashSet<String>,
    pub recent_native_calls: std::collections::VecDeque<String>,
    pub unhandled_natives: std::collections::HashSet<String>,
    pub draw_image_count: u32,
    pub draw_region_count: u32,
    pub fill_rect_count: u32,
    pub draw_string_count: u32,
    pub draw_pixels_count: u32,
    pub next_player_id: i32,
    pub sound_enabled: bool,
    pub track_native_telemetry: bool,
    pub bottom_left_softkey: Option<String>,
    pub bottom_right_softkey: Option<String>,
    bottom_softkey_capture_displayable: Option<ObjectId>,
    bottom_softkey_dirty_since_flush: bool,
    bottom_softkey_committed: bool,
    bottom_softkey_last_paint_count: u64,
    pub whitebox: Option<Box<crate::bridge::whitebox::WhiteBoxState>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestExceptionRecord {
    pub exception_class: String,
    pub message: Option<String>,
    pub thread_name: String,
    pub class_name: String,
    pub method_name: String,
    pub descriptor: String,
    pub pc: usize,
    pub caught: bool,
    pub stack_trace: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoHealingEvent {
    pub exception_class: String,
    pub message: Option<String>,
    pub thread_name: String,
    pub class_name: String,
    pub method_name: String,
    pub descriptor: String,
    pub pc: usize,
    pub stack_trace: Vec<String>,
    pub recent_native_calls: Vec<String>,
    pub timestamp_ms: u64,
    pub can_continue: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExceptionTelemetry {
    pub guest_exceptions_thrown: u64,
    pub guest_exceptions_caught: u64,
    pub critical_exceptions_caught: u64,
    pub caught_exception_classes: Vec<String>,
    pub guest_exceptions_uncaught: u64,
    pub auto_healing_count: u32,
    pub last_auto_healing_signature: Option<String>,
    pub auto_healing_events: Vec<AutoHealingEvent>,
    pub uncaught_exception_threads: Vec<String>,
    pub fatal_guest_exception: Option<GuestExceptionRecord>,
    pub host_panics: u64,
    pub native_errors: u64,
    pub last_uncaught: Option<GuestExceptionRecord>,
    #[serde(default)]
    pub vm_errors_count: u64,
    #[serde(default)]
    pub last_vm_error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestVerdict {
    Pass,
    Partial,
    Degraded,
    Fail,
    Timeout,
    NotTested,
}

impl std::fmt::Display for TestVerdict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TestVerdict::Pass => write!(f, "PASS"),
            TestVerdict::Partial => write!(f, "PARTIAL"),
            TestVerdict::Degraded => write!(f, "DEGRADED"),
            TestVerdict::Fail => write!(f, "FAIL"),
            TestVerdict::Timeout => write!(f, "TIMEOUT"),
            TestVerdict::NotTested => write!(f, "NOT_TESTED"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityDimensionsReport {
    pub load_success: bool,
    pub lifecycle_success: bool,
    pub render_success: bool,
    pub input_delivery: bool,
    pub input_consumption: bool,
    pub input_success: bool,
    pub gameplay_progress: bool,
    pub audio_success: bool,
    pub rms_success: bool,
    pub stability_success: bool,
    pub compatibility_success: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeObservabilityCriteria {
    pub jar_parsed: bool,
    pub midlet_initialized: bool,
    pub thread_running: bool,
    pub thread_sleeping: bool,
    pub thread_terminated: bool,
    pub framebuffer_published: bool,
    pub framebuffer_changed: bool,
    pub input_delivered: bool,
    pub input_affected_game_state: bool,
    pub audio_generated: bool,
    pub rms_write_read_ok: bool,
    #[serde(default)]
    pub rms_accessed: bool,
    #[serde(default)]
    pub rms_records_present: bool,
    #[serde(default)]
    pub rms_round_trip_verified: bool,
    pub guest_exception: bool,
    pub host_crash: bool,
    pub auto_heal_occurred: bool,
    pub wall_timeout: bool,
    pub deadlock_suspected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeObservabilityReport {
    pub verdict: TestVerdict,
    pub strict_mode: bool,
    pub criteria: RuntimeObservabilityCriteria,
    #[serde(default)]
    pub dimensions: CompatibilityDimensionsReport,
    pub instructions_executed: u64,
    pub fb_publishes_count: u64,
    pub fb_changes_count: u64,
    pub input_events_count: u64,
    pub swallowed_exceptions_count: usize,
    pub unique_swallowed_classes: Vec<String>,
    pub auto_healing_events: Vec<AutoHealingEvent>,
    pub last_uncaught_exception: Option<GuestExceptionRecord>,
    pub host_crash_error: Option<String>,
    pub blocker_summary: Vec<String>,
    #[serde(default)]
    pub last_input_event: Option<String>,
    #[serde(default)]
    pub last_native_call: Option<String>,
    #[serde(default)]
    pub active_displayable_class: Option<String>,
    #[serde(default)]
    pub guest_call_stack: Vec<String>,
    #[serde(default)]
    pub unhandled_native_calls: u64,
    #[serde(default)]
    pub unhandled_natives: Vec<String>,
    #[serde(default)]
    pub rms_errors_count: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DisplayableCommands {
    pub commands: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub is_full_screen: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListElement {
    pub string_part: String,
    pub image_part: Option<ObjectId>,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListState {
    pub title: String,
    pub list_type: i32, // 1: EXCLUSIVE, 2: MULTIPLE, 3: IMPLICIT
    pub elements: Vec<ListElement>,
    pub selected_index: i32,
    pub fit_policy: i32,
    pub select_command: Option<ObjectId>,
}

impl Default for ListState {
    fn default() -> Self {
        Self {
            title: String::new(),
            list_type: 3,
            elements: Vec::new(),
            selected_index: 0,
            fit_policy: 0,
            select_command: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TextBoxState {
    pub title: String,
    pub text: String,
    pub max_size: i32,
    pub constraints: i32,
    pub caret_position: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FormState {
    pub title: String,
    pub items: Vec<ObjectId>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StringItemState {
    pub label: Option<String>,
    pub text: Option<String>,
    pub appearance_mode: i32,
    pub font: Option<ObjectId>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpriteState {
    pub ref_x: i32,
    pub ref_y: i32,
    pub frame_sequence: Option<Vec<i32>>,
    pub sequence_index: usize,
    pub col_x: i32,
    pub col_y: i32,
    pub col_w: Option<i32>,
    pub col_h: Option<i32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TiledLayerState {
    pub columns: i32,
    pub rows: i32,
    pub tile_width: i32,
    pub tile_height: i32,
    pub image_id: Option<ObjectId>,
    pub cells: Vec<i32>,
    pub animated_tiles: Vec<i32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LayerManagerState {
    pub layers: Vec<ObjectId>,
    pub view_x: i32,
    pub view_y: i32,
    pub view_w: i32,
    pub view_h: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeControlState {
    pub level: i32,
    pub muted: bool,
    pub player_obj: Option<ObjectId>,
}

impl Default for VolumeControlState {
    fn default() -> Self {
        Self {
            level: 100,
            muted: false,
            player_obj: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MessageDigestState {
    pub algorithm: String,
    pub buffer: Vec<u8>,
}

impl VmContext {
    pub fn new(width: u32, height: u32, sample_rate: u32) -> Self {
        let width = if width == 0 { 240 } else { width.min(2048) };
        let height = if height == 0 { 320 } else { height.min(2048) };
        let sample_rate = if sample_rate == 0 {
            44100
        } else {
            sample_rate.clamp(8000, 192000)
        };
        let size = (width as usize) * (height as usize);
        let mut ctx = Self {
            screen_width: width,
            screen_height: height,
            framebuffer: vec![0xFFFFFFFF; size], // Default white background
            screen_dirty: true,
            repaint_requested: true,
            graphics: Graphics::new(width as i32, height as i32),
            graphics_contexts: HashMap::new(),
            dg_to_graphics: HashMap::new(),
            images: HashMap::new(),
            game_canvas_buffers: HashMap::new(),
            game_canvas_suppress_keys: HashMap::new(),
            lists: HashMap::new(),
            text_boxes: HashMap::new(),
            forms: HashMap::new(),
            string_items: HashMap::new(),
            sprites: HashMap::new(),
            tiled_layers: HashMap::new(),
            dates: HashMap::new(),
            volume_controls: HashMap::new(),
            player_volume_controls: HashMap::new(),
            m3g_children: HashMap::new(),
            renderer_3d: crate::m3d::SoftwareRenderer3D::new(width as i32, height as i32),
            m3g_bound_target: None,
            m3g_transforms: HashMap::new(),
            m3g_transform_components: HashMap::new(),
            m3g_camera_projections: HashMap::new(),
            message_digests: HashMap::new(),
            layer_managers: HashMap::new(),
            rms: RmsManager::new(),
            virtual_fs: {
                let mut fs = HashMap::new();
                fs.insert("root1/".to_string(), VirtualFsEntry::Dir);
                fs
            },
            audio: AudioRingBuffer::new(sample_rate),
            audio_api_invoked: false,
            players: std::collections::BTreeMap::new(),
            media_blob_cache: HashMap::new(),
            media_blob_cache_order: std::collections::VecDeque::new(),
            current_displayable: None,
            is_app_paused: false,
            is_destroyed: false,
            key_states: 0,
            latched_key_states: 0,
            held_keys: std::collections::HashSet::new(),
            audio_sample_remainder: 0.0,
            suppress_key_events: false,
            paint_calls_count: 0,
            tick_count: 0,
            fb_publishes_count: 0,
            fb_published_this_tick: false,
            last_framebuffer_hash: 0,
            framebuffer_changes_count: 0,
            viewport_autofit_pending: false,
            viewport_autofit_max_x: 0,
            viewport_autofit_max_y: 0,
            viewport_autofit_frames: 0,
            input_delivered_count: 0,
            input_affected_game_state: false,
            rms_accessed_ok: false,
            rms_round_trip_verified: false,
            rms_writes_count: 0,
            rms_reads_count: 0,
            rms_errors_count: 0,
            last_input_event: None,
            last_native_call: None,
            strict_mode: true,
            repaints_this_tick: 0,
            max_repaints_per_tick: 1,
            tick_budget_exhausted: false,
            time_polls_this_tick: 0,
            target_fps: 30,
            platform_name: crate::emulator::DeviceProfile::default()
                .platform_name()
                .to_string(),
            ui_queue: crate::ui::UiEventQueue::new(),
            call_serially_executed_this_tick: std::collections::HashSet::new(),
            deferred_call_serially: Vec::new(),
            timers: crate::timer::TimerManager::new(),
            vibration_active: false,
            lights_level: 100,
            jar: None,
            jad: None,
            jar_filename: None,
            rng_seed: 0x123456789ABCDEF0,
            displayable_commands: HashMap::new(),
            command_menu_open: false,
            command_menu_index: 0,
            native_calls_count: 0,
            exceptions_count: 0,
            exception_telemetry: ExceptionTelemetry::default(),
            unhandled_native_calls: 0,
            stdout_lines_printed: 0,
            vm_time_us: 0,
            scheduler_time_us: 0,
            rasterizer_time_us: 0,
            audio_time_us: 0,
            apis_invoked: std::collections::HashSet::new(),
            platform_apis_invoked: std::collections::HashSet::new(),
            guest_methods_invoked: std::collections::HashSet::new(),
            recent_native_calls: std::collections::VecDeque::with_capacity(8),
            unhandled_natives: std::collections::HashSet::new(),
            draw_image_count: 0,
            draw_region_count: 0,
            fill_rect_count: 0,
            draw_string_count: 0,
            draw_pixels_count: 0,
            next_player_id: 1,
            sound_enabled: true,
            track_native_telemetry: !cfg!(target_arch = "wasm32"),
            bottom_left_softkey: None,
            bottom_right_softkey: None,
            bottom_softkey_capture_displayable: None,
            bottom_softkey_dirty_since_flush: false,
            bottom_softkey_committed: false,
            bottom_softkey_last_paint_count: 0,
            whitebox: None,
        };
        ctx.render_standby();
        ctx
    }

    /// Total unique native pixel buffer memory (in bytes) across offscreen `Image`s and `GameCanvas` backing stores.
    pub fn native_pixel_bytes(&self) -> usize {
        let mut seen_arcs = std::collections::HashSet::with_capacity(self.images.len());
        let mut total = 0usize;
        for img in self.images.values() {
            let ptr = std::sync::Arc::as_ptr(&img.pixels.0) as usize;
            if seen_arcs.insert(ptr) {
                total = total.saturating_add(img.pixels.len().saturating_mul(4));
            }
        }
        for buf in self.game_canvas_buffers.values() {
            total = total.saturating_add(buf.len().saturating_mul(4));
        }
        total
    }

    /// Canonical softkey bar height (in pixels) for non-fullscreen `Displayable`s.
    /// Single source of truth across `Canvas.getHeight`, `render_softkey_bar`, `render_list`,
    /// `System.getProperty("com.nokia.mid.ui.softkey.height")`, and WASM parity state.
    #[inline]
    pub fn softkey_bar_height(&self) -> u32 {
        if self.screen_height >= 176 {
            24
        } else {
            16
        }
    }

    pub fn add_command(
        &mut self,
        disp_id: ObjectId,
        cmd_id: ObjectId,
        heap: &j2me_core::heap::Heap,
    ) {
        let entry = self.displayable_commands.entry(disp_id).or_default();
        if !entry.commands.contains(&cmd_id) {
            entry.commands.push(cmd_id);
            // Sort by priority following MIDP 2.0 contract
            entry
                .commands
                .sort_by_key(|&c| heap.get_field(c, "priority").as_int().unwrap_or(0));
            self.screen_dirty = true;
        }
    }

    pub fn remove_command(&mut self, disp_id: ObjectId, cmd_id: ObjectId) {
        if let Some(entry) = self.displayable_commands.get_mut(&disp_id) {
            entry.commands.retain(|&c| c != cmd_id);
            self.screen_dirty = true;
        }
    }

    pub fn set_command_listener(&mut self, disp_id: ObjectId, listener: Option<ObjectId>) {
        let entry = self.displayable_commands.entry(disp_id).or_default();
        entry.listener = listener;
    }

    /// Evaluates left and right softkey mapping for given Displayable following MIDP 2.0 rules:
    /// Soft1: OK (4), ITEM (8), SCREEN (1), HELP (5)
    /// Soft2: BACK (7), CANCEL (3), EXIT (6), STOP (2)
    pub fn get_soft_commands(
        &self,
        disp_id: ObjectId,
        heap: &j2me_core::heap::Heap,
    ) -> (Option<ObjectId>, Option<ObjectId>) {
        if let Some(entry) = self.displayable_commands.get(&disp_id) {
            if entry.commands.is_empty() {
                return (None, None);
            }
            if entry.commands.len() == 1 {
                let cmd = entry.commands[0];
                let cmd_type = heap.get_field(cmd, "commandType").as_int().unwrap_or(1);
                // Back/Cancel/Exit/Stop belong to right softkey (Soft2)
                if matches!(cmd_type, 2 | 3 | 6 | 7) {
                    return (None, Some(cmd));
                } else {
                    return (Some(cmd), None);
                }
            }
            let mut soft1 = None;
            let mut soft2 = None;
            for &cmd in &entry.commands {
                let cmd_type = heap.get_field(cmd, "commandType").as_int().unwrap_or(1);
                if matches!(cmd_type, 2 | 3 | 6 | 7) {
                    if soft2.is_none() {
                        soft2 = Some(cmd);
                    } else if soft1.is_none() {
                        soft1 = Some(cmd);
                    }
                } else if soft1.is_none() {
                    soft1 = Some(cmd);
                } else if soft2.is_none() {
                    soft2 = Some(cmd);
                }
            }
            (soft1, soft2)
        } else {
            (None, None)
        }
    }

    /// Returns true when a Displayable has more than 2 commands and requires a system "Menu" popup.
    pub fn has_command_menu(&self, disp_id: ObjectId) -> bool {
        self.displayable_commands
            .get(&disp_id)
            .map(|e| e.commands.len() > 2)
            .unwrap_or(false)
    }

    /// Returns the soft2 command when `has_command_menu` is true (only negative commands: BACK/CANCEL/EXIT/STOP).
    pub fn get_menu_soft2_command(
        &self,
        disp_id: ObjectId,
        heap: &j2me_core::heap::Heap,
    ) -> Option<ObjectId> {
        let (_, soft2) = self.get_soft_commands(disp_id, heap);
        soft2.filter(|&cmd| {
            let t = heap.get_field(cmd, "commandType").as_int().unwrap_or(1);
            matches!(t, 2 | 3 | 6 | 7)
        })
    }

    /// Resolves an application property following MIDP specification:
    /// JAD descriptor properties take precedence over JAR MANIFEST.MF properties.
    pub fn get_app_property(&self, key: &str) -> Option<&str> {
        j2me_core::jar::Jad::resolve_property(
            self.jad.as_ref(),
            self.jar.as_ref().and_then(|j| j.manifest.as_ref()),
            key,
        )
    }

    pub fn post_call_serially(&mut self, runnable_id: ObjectId) {
        self.ui_queue.post_call_serially(runnable_id);
    }

    pub fn request_repaint(&mut self, disp_id: ObjectId) {
        self.repaint_requested = true;
        self.ui_queue.request_repaint(disp_id);
    }

    pub fn get_or_create_game_canvas_buffer(&mut self, canvas_id: ObjectId) -> &mut Vec<u32> {
        let size = (self.screen_width * self.screen_height) as usize;
        self.game_canvas_buffers
            .entry(canvas_id)
            .or_insert_with(|| vec![0xFFFFFFFF; size])
    }

    pub fn get_or_create_graphics(
        &mut self,
        g_id: ObjectId,
        target: GraphicsTarget,
    ) -> &mut GraphicsContext {
        let (w, h) = match target {
            GraphicsTarget::Display => (self.screen_width as i32, self.screen_height as i32),
            GraphicsTarget::Image(img_id) => {
                if let Some(i) = self.images.get(&img_id) {
                    (i.width, i.height)
                } else {
                    (self.screen_width as i32, self.screen_height as i32)
                }
            }
            GraphicsTarget::GameCanvas(_) => (self.screen_width as i32, self.screen_height as i32),
        };
        self.graphics_contexts
            .entry(g_id)
            .or_insert_with(|| GraphicsContext {
                graphics: Graphics::new(w, h),
                target,
            })
    }

    /// Resets lightweight bottom-strip softkey captures at the start of a new paint/screen cycle.
    #[inline]
    pub fn reset_bottom_softkeys(&mut self) {
        self.bottom_left_softkey = None;
        self.bottom_right_softkey = None;
        self.bottom_softkey_capture_displayable = self.current_displayable;
        self.bottom_softkey_dirty_since_flush = false;
        self.bottom_softkey_committed = false;
    }

    /// Synchronizes bottom-strip softkey capture state across flushed frames (including `GameCanvas.flushGraphics`)
    /// and displayable switches without `WhiteBoxObserver` overhead.
    #[inline]
    pub fn commit_bottom_softkeys_on_frame_end(&mut self) {
        if self.bottom_softkey_capture_displayable.is_some()
            && self.bottom_softkey_capture_displayable != self.current_displayable
        {
            self.reset_bottom_softkeys();
            self.bottom_softkey_last_paint_count = self.paint_calls_count;
            return;
        }
        if self.paint_calls_count != self.bottom_softkey_last_paint_count {
            if !self.bottom_softkey_dirty_since_flush {
                self.bottom_left_softkey = None;
                self.bottom_right_softkey = None;
                self.bottom_softkey_committed = false;
            } else {
                self.bottom_softkey_dirty_since_flush = false;
                self.bottom_softkey_committed = true;
            }
            self.bottom_softkey_last_paint_count = self.paint_calls_count;
        }
    }

    /// Returns captured `(left, right)` bottom-strip softkey labels if they belong to the active displayable.
    #[inline]
    pub fn live_captured_softkeys(&self) -> (Option<&str>, Option<&str>) {
        if self.bottom_softkey_capture_displayable.is_some()
            && self.bottom_softkey_capture_displayable != self.current_displayable
        {
            return (None, None);
        }
        (
            self.bottom_left_softkey.as_deref(),
            self.bottom_right_softkey.as_deref(),
        )
    }

    /// Lightweight bottom-strip softkey label capture invoked from `Graphics.drawString`/`drawSubstring`/`drawChars`.
    /// Zero allocations on non-bottom-strip or filtered text.
    #[inline]
    pub fn capture_bottom_softkey(
        &mut self,
        text: &str,
        abs_x: i32,
        abs_y: i32,
        anchor: i32,
        target: GraphicsTarget,
    ) {
        let sw = self.screen_width as i32;
        let sh = self.screen_height as i32;
        if sw <= 0 || sh <= 0 {
            return;
        }
        let strip_h = 28u32.max(self.screen_height / 8);
        let min_y = self.screen_height.saturating_sub(strip_h) as i32;
        if abs_y < min_y || abs_y > sh + 4 {
            return;
        }
        match target {
            GraphicsTarget::Display | GraphicsTarget::GameCanvas(_) => {}
            GraphicsTarget::Image(img_id) => {
                let is_backbuffer = self.images.get(&img_id).is_some_and(|img| {
                    img.width as u32 >= self.screen_width.saturating_sub(8)
                        && img.height as u32 >= self.screen_height.saturating_sub(strip_h)
                });
                if !is_backbuffer {
                    return;
                }
            }
        }
        let is_right_anchor = (anchor & crate::midp::lcdui::graphics::RIGHT) != 0;
        let is_left_slot = if is_right_anchor && abs_x >= sw / 3 && abs_x <= sw + 4 {
            false
        } else if !is_right_anchor && abs_x >= -4 && abs_x < sw / 3 {
            true
        } else if abs_x > (sw * 2) / 3 && abs_x <= sw + 4 {
            false
        } else {
            return;
        };

        let trimmed = text.trim();
        let char_len = trimmed.chars().count();
        if !(1..=12).contains(&char_len) || trimmed.chars().any(|c| c.is_control()) {
            return;
        }
        if trimmed.chars().all(|c| {
            c.is_ascii_digit() || matches!(c, ':' | '.' | '/' | '-' | '+' | '%' | ' ')
        }) {
            return;
        }

        let disp_changed = self.bottom_softkey_capture_displayable.is_some()
            && self.bottom_softkey_capture_displayable != self.current_displayable;
        if disp_changed || self.bottom_softkey_committed {
            self.bottom_left_softkey = None;
            self.bottom_right_softkey = None;
            self.bottom_softkey_committed = false;
        }
        self.bottom_softkey_capture_displayable = self.current_displayable;
        self.bottom_softkey_dirty_since_flush = true;
        let slot = if is_left_slot {
            &mut self.bottom_left_softkey
        } else {
            &mut self.bottom_right_softkey
        };
        if slot.as_deref() != Some(trimmed) {
            *slot = Some(trimmed.to_string());
        }
    }

    pub fn render_standby(&mut self) {
        let w = self.screen_width as i32;
        let h = self.screen_height as i32;
        // Background: deep retro blue
        for y in 0..h {
            for x in 0..w {
                let grad = ((y * 40) / h) as u8;
                self.framebuffer[(y * w + x) as usize] =
                    crate::midp::lcdui::image::make_rgba(15, 23 + grad / 2, 42 + grad, 255);
            }
        }

        // Top bar
        self.graphics.set_color_rgb(0x1e293b);
        self.graphics.fill_rect(&mut self.framebuffer, 0, 0, w, 22);

        // Signal icon (green bars)
        self.graphics.set_color_rgb(0x10b981);
        self.graphics.fill_rect(&mut self.framebuffer, 6, 12, 2, 6);
        self.graphics.fill_rect(&mut self.framebuffer, 10, 10, 2, 8);
        self.graphics.fill_rect(&mut self.framebuffer, 14, 8, 2, 10);
        self.graphics.fill_rect(&mut self.framebuffer, 18, 6, 2, 12);

        // Operator
        self.graphics.set_color_rgb(0xffffff);
        self.graphics
            .draw_string(&mut self.framebuffer, "NOKIA", 26, 4, 0);

        // Battery icon
        self.graphics.set_color_rgb(0x64748b);
        self.graphics
            .draw_rect(&mut self.framebuffer, w - 24, 6, 16, 9);
        self.graphics.set_color_rgb(0x10b981);
        self.graphics
            .fill_rect(&mut self.framebuffer, w - 22, 8, 12, 5);

        // Center Clock & Info
        self.graphics.set_color_rgb(0x38bdf8);
        self.graphics
            .draw_string(&mut self.framebuffer, "12:00", w / 2 - 20, 70, 0);

        self.graphics.set_color_rgb(0x94a3b8);
        self.graphics
            .draw_string(&mut self.framebuffer, "23.10.2026", w / 2 - 38, 90, 0);

        self.graphics.set_color_rgb(0xf8fafc);
        self.graphics
            .draw_string(&mut self.framebuffer, "J2ME VM READY", w / 2 - 50, 160, 0);

        self.graphics.set_color_rgb(0x38bdf8);
        self.graphics.draw_string(
            &mut self.framebuffer,
            "DROP .JAR TO PLAY",
            w / 2 - 64,
            185,
            0,
        );

        // Bottom Softkeys
        let sb_h = self.softkey_bar_height() as i32;
        self.graphics.set_color_rgb(0x1e293b);
        self.graphics
            .fill_rect(&mut self.framebuffer, 0, h - sb_h, w, sb_h);

        self.graphics.set_color_rgb(0xffffff);
        self.graphics
            .draw_string(&mut self.framebuffer, "Menu", 8, h - sb_h + 4, 0);
        self.graphics
            .draw_string(&mut self.framebuffer, "Names", w - 48, h - 18, 0);

        self.screen_dirty = true;
    }

    pub fn key_to_bit(key_code: i32) -> i32 {
        match key_code {
            -1 | 50 | 1 => 1 << 1,           // UP (or KEY_NUM2 or Canvas.UP)
            -3 | 52 | 2 => 1 << 2,           // LEFT (or KEY_NUM4 or Canvas.LEFT)
            -4 | 54 | 5 => 1 << 5,           // RIGHT (or KEY_NUM6 or Canvas.RIGHT)
            -2 | 56 | 6 => 1 << 6,           // DOWN (or KEY_NUM8 or Canvas.DOWN)
            -5 | 53 | 8 | 13 | 32 => 1 << 8, // FIRE (or KEY_NUM5, Enter(13), Space(32) or Canvas.FIRE)
            49 | -6 | -21 | 9 => 1 << 9,     // GAME_A / SOFT1 / Canvas.GAME_A / Motorola -21
            51 | -7 | -22 | 10 => 1 << 10,   // GAME_B / SOFT2 / Canvas.GAME_B / Motorola -22
            55 | 11 => 1 << 11,              // GAME_C / KEY_NUM7 / Canvas.GAME_C
            57 | 12 => 1 << 12,              // GAME_D / KEY_NUM9 / Canvas.GAME_D
            _ => 0,
        }
    }

    pub fn set_key(&mut self, key_code: i32, pressed: bool) {
        let bit = Self::key_to_bit(key_code);
        if pressed {
            self.held_keys.insert(key_code);
            if bit != 0 {
                self.key_states |= bit;
                self.latched_key_states |= bit;
            }
        } else {
            self.held_keys.remove(&key_code);
            if bit != 0 {
                let still_held = self
                    .held_keys
                    .iter()
                    .any(|&k| Self::key_to_bit(k) == bit);
                if !still_held {
                    self.key_states &= !bit;
                }
            }
        }
    }

    pub fn get_and_clear_key_states(&mut self) -> i32 {
        let res = self.key_states | self.latched_key_states;
        self.latched_key_states = 0;
        res
    }

    /// Caches a deduplicated audio media blob in the session cache, enforcing a strict 16 MiB cap via FIFO eviction.
    pub fn cache_media_blob(&mut self, hash: u64, data: std::sync::Arc<Vec<u8>>) {
        let len = data.len();
        if len == 0 || len > MEDIA_BLOB_CACHE_MAX_BYTES {
            return;
        }
        if self.media_blob_cache.contains_key(&hash) {
            return;
        }
        let mut total_bytes: usize = self.media_blob_cache.values().map(|b| b.len()).sum();
        while total_bytes.saturating_add(len) > MEDIA_BLOB_CACHE_MAX_BYTES {
            let evict_hash = loop {
                if let Some(oldest) = self.media_blob_cache_order.pop_front() {
                    if self.media_blob_cache.contains_key(&oldest) {
                        break Some(oldest);
                    }
                } else {
                    break self.media_blob_cache.keys().next().copied();
                }
            };
            match evict_hash {
                Some(h) => {
                    if let Some(removed) = self.media_blob_cache.remove(&h) {
                        total_bytes = total_bytes.saturating_sub(removed.len());
                    }
                }
                None => break,
            }
        }
        self.media_blob_cache.insert(hash, data);
        self.media_blob_cache_order.push_back(hash);
    }

    pub fn clear_media_blob_cache(&mut self) {
        self.media_blob_cache.clear();
        self.media_blob_cache_order.clear();
    }

    /// Ensures all non-JAR active player blobs are stored in `media_blob_cache` prior to rewind capture.
    pub fn cache_active_player_blobs(&mut self) {
        let pending: Vec<(u64, std::sync::Arc<Vec<u8>>)> = self
            .players
            .values()
            .filter(|p| p.media_source_jar_path.is_none() && !p.media_data.is_empty())
            .filter(|p| !self.media_blob_cache.contains_key(&p.media_hash))
            .map(|p| (p.media_hash, std::sync::Arc::clone(&p.media_data)))
            .collect();
        for (hash, data) in pending {
            self.cache_media_blob(hash, data);
        }
    }

    pub fn alloc_player(&mut self, content_type: &str, media_data: Vec<u8>) -> (i32, Player) {
        let id = self.next_player_id;
        self.next_player_id = self.next_player_id.saturating_add(1);
        let player = Player::new(id, content_type, media_data, self.audio.sample_rate);
        if !player.media_data.is_empty() {
            self.cache_media_blob(player.media_hash, std::sync::Arc::clone(&player.media_data));
        }
        (id, player)
    }
}

/// Compute a fast 64-bit FNV-1a hash of a framebuffer to detect actual visual mutations.
pub fn hash_framebuffer(fb: &[u32]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut i = 0;
    while i + 1 < fb.len() {
        let p = (fb[i] as u64) | ((fb[i + 1] as u64) << 32);
        h ^= p;
        h = h.wrapping_mul(0x100000001b3);
        i += 2;
    }
    if i < fb.len() {
        h ^= fb[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRE_BIT: i32 = 1 << 8;
    const UP_BIT: i32 = 1 << 1;

    #[test]
    fn key_states_do_not_stick_after_release() {
        let mut ctx = VmContext::new(240, 320, 44100);
        assert_eq!(ctx.get_and_clear_key_states(), 0);

        ctx.set_key(-5, true); // FIRE
        assert_ne!(
            ctx.get_and_clear_key_states() & FIRE_BIT,
            0,
            "latched press"
        );
        // Still physically held: the level bit must remain set.
        assert_ne!(ctx.get_and_clear_key_states() & FIRE_BIT, 0, "held key");

        ctx.set_key(-5, false);
        assert_eq!(ctx.get_and_clear_key_states() & FIRE_BIT, 0, "released");
        assert_eq!(ctx.get_and_clear_key_states(), 0, "no lingering state");
    }

    #[test]
    fn multiple_keys_latch_independently() {
        let mut ctx = VmContext::new(240, 320, 44100);
        ctx.set_key(-1, true); // UP
        ctx.set_key(53, true); // KEY_NUM5 -> FIRE bit

        let states = ctx.get_and_clear_key_states();
        assert_ne!(states & UP_BIT, 0);
        assert_ne!(states & FIRE_BIT, 0);

        ctx.set_key(-1, false);
        let states = ctx.get_and_clear_key_states();
        assert_eq!(states & UP_BIT, 0, "UP released");
        assert_ne!(states & FIRE_BIT, 0, "FIRE still held");
    }

    #[test]
    fn short_press_between_polls_is_latched_and_cleared() {
        let mut ctx = VmContext::new(240, 320, 44100);
        // Key is pressed and released between polls
        ctx.set_key(-5, true);
        ctx.set_key(-5, false);

        // Current physical state is released, but latched bit must capture the transient press
        let states = ctx.get_and_clear_key_states();
        assert_ne!(states & FIRE_BIT, 0, "Pulse was captured");

        // Subsequent poll without new input must return 0
        let next_states = ctx.get_and_clear_key_states();
        assert_eq!(next_states & FIRE_BIT, 0, "Pulse was cleared after poll");
    }

    #[test]
    fn suppress_key_events_flag() {
        let mut ctx = VmContext::new(240, 320, 44100);
        assert!(!ctx.suppress_key_events);
        ctx.suppress_key_events = true;
        assert!(ctx.suppress_key_events);
    }

    #[test]
    fn m3g_transform_components_composite_matches_trs_generic() {
        let mut comp = M3gTransformComponents::default();
        assert_eq!(comp.composite_mat4(), crate::m3d::Mat4::identity());

        comp.translation = [10.0, 20.0, 30.0];
        comp.scale = [2.0, 3.0, 4.0];
        // 90 deg rotation around Z: q = (0, 0, sin(45), cos(45))
        let s45 = std::f32::consts::FRAC_1_SQRT_2;
        comp.orientation = [0.0, 0.0, s45, s45];
        let mut generic = crate::m3d::Mat4::identity();
        generic.post_translate(1.0, 0.0, 0.0);
        comp.generic = generic;

        let mat = comp.composite_mat4();
        // v = (0, 0, 0, 1) -> generic -> (1, 0, 0) -> S -> (2, 0, 0) -> Rz(90) -> (0, 2, 0) -> T -> (10, 22, 30)
        let p = mat.transform_vec4([0.0, 0.0, 0.0, 1.0]);
        assert!((p[0] - 10.0).abs() < 1e-4, "x={}", p[0]);
        assert!((p[1] - 22.0).abs() < 1e-4, "y={}", p[1]);
        assert!((p[2] - 30.0).abs() < 1e-4, "z={}", p[2]);
    }

    #[test]
    fn media_blob_cache_enforces_16_mib_fifo_cap() {
        let mut ctx = VmContext::new(240, 320, 44100);
        let chunk_5mb = std::sync::Arc::new(vec![0xAAu8; 5 * 1024 * 1024]);
        ctx.cache_media_blob(1, std::sync::Arc::clone(&chunk_5mb));
        ctx.cache_media_blob(2, std::sync::Arc::clone(&chunk_5mb));
        ctx.cache_media_blob(3, std::sync::Arc::clone(&chunk_5mb));
        assert_eq!(ctx.media_blob_cache.len(), 3); // 15 MiB

        // Adding a 4th 5 MiB blob must evict oldest (1) to stay <= 16 MiB
        ctx.cache_media_blob(4, std::sync::Arc::clone(&chunk_5mb));
        assert!(!ctx.media_blob_cache.contains_key(&1));
        assert!(ctx.media_blob_cache.contains_key(&2));
        assert!(ctx.media_blob_cache.contains_key(&3));
        assert!(ctx.media_blob_cache.contains_key(&4));
        let total: usize = ctx.media_blob_cache.values().map(|v| v.len()).sum();
        assert!(total <= MEDIA_BLOB_CACHE_MAX_BYTES);

        // Oversized blob (> 16 MiB) is rejected cleanly
        let huge = std::sync::Arc::new(vec![0u8; MEDIA_BLOB_CACHE_MAX_BYTES + 1]);
        ctx.cache_media_blob(99, huge);
        assert!(!ctx.media_blob_cache.contains_key(&99));
    }
}
