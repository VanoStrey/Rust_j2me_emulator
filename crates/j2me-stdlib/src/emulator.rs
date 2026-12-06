use crate::bridge::context::VmContext;
use crate::bridge::native_bridge::NativeBridge;
use crate::input::KeyInput;
use j2me_core::classfile::class_file::ClassFile;
use j2me_core::heap::object::{Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::jar::jar_loader::JarArchive;
use j2me_core::threads::green_thread::{GreenThread, ThreadState};
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;
use j2me_core::vm::frame::Frame;
use j2me_core::vm::interpreter::{Interpreter, StepResult};
use std::sync::Arc;

use crate::ui::{UiEvent, UI_DISPATCHER_THREAD};
use serde::{Deserialize, Serialize};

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
            Self::Generic240x320 => "j2me",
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

struct WhiteBoxObserver<'a> {
    tick: u64,
    wb: &'a mut crate::bridge::whitebox::WhiteBoxState,
}

impl<'a> j2me_core::vm::interpreter::ExecutionObserver for WhiteBoxObserver<'a> {
    const ENABLED: bool = true;

    #[inline]
    fn on_edge(&mut self, method_id: u32, prev_pc: u32, cur_pc: u32) {
        self.wb.coverage.record_edge(method_id, prev_pc, cur_pc);
    }

    #[inline]
    fn on_exception(
        &mut self,
        caught: bool,
        exception_class: &str,
        message: Option<&str>,
        throw_location: &str,
        catch_location: Option<&str>,
    ) {
        self.wb
            .record_exception(crate::bridge::whitebox::ExceptionRecord {
                tick: self.tick,
                caught,
                exception_class: exception_class.to_string(),
                message: message.map(str::to_string),
                throw_location: throw_location.to_string(),
                catch_location: catch_location.map(str::to_string),
            });
    }
}

pub const DEFAULT_GC_BYTE_WATERMARK: usize = 4 * 1024 * 1024;

pub struct J2meEmulator {
    pub heap: Heap,
    pub class_loader: ClassLoader,
    pub scheduler: Scheduler,
    pub context: VmContext,
    pub midlet_obj: Option<ObjectId>,
    pub is_running: bool,
    /// Ordered host key queue. Only one handler green thread runs at a time so
    /// press/release ordering is preserved and events are never dropped.
    pub input: KeyInput,
    /// Last displayable the input queue was bound to; a change flushes it.
    last_displayable: Option<ObjectId>,
    pub gc_count: usize,
    pub next_gc_bytes: usize,
    pub target_fps: u32,
    pub max_repaints_per_tick: u32,
    pub device_profile: DeviceProfile,
    pub rewind: RewindBuffer,
    audio_mix_buf: Vec<f32>,
    audio_player_buf: Vec<f32>,
}

#[derive(Clone, Copy)]
pub struct Timer {
    #[cfg(not(target_arch = "wasm32"))]
    start: std::time::Instant,
}

impl Timer {
    #[inline]
    pub fn start() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self {
                start: std::time::Instant::now(),
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self {}
        }
    }

    #[inline]
    pub fn elapsed_micros(&self) -> u64 {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.start.elapsed().as_micros() as u64
        }
        #[cfg(target_arch = "wasm32")]
        {
            0
        }
    }
}

impl J2meEmulator {
    pub fn new(width: u32, height: u32, sample_rate: u32) -> Self {
        let mut heap = Heap::new();
        let mut class_loader = ClassLoader::new();
        let out_id = heap.alloc_instance("java/io/PrintStream");
        class_loader.set_static(
            "java/lang/System",
            "out",
            "Ljava/io/PrintStream;",
            JavaValue::Object(Some(out_id)),
        );
        class_loader.set_static(
            "java/lang/System",
            "err",
            "Ljava/io/PrintStream;",
            JavaValue::Object(Some(out_id)),
        );
        // Standard CLDC 1.1 / MIDP 2.0 static singleton instances
        let bool_true = heap.alloc_instance("java/lang/Boolean");
        heap.set_field(bool_true, "value", JavaValue::Int(1));
        class_loader.set_static(
            "java/lang/Boolean",
            "TRUE",
            "Ljava/lang/Boolean;",
            JavaValue::Object(Some(bool_true)),
        );
        let bool_false = heap.alloc_instance("java/lang/Boolean");
        heap.set_field(bool_false, "value", JavaValue::Int(0));
        class_loader.set_static(
            "java/lang/Boolean",
            "FALSE",
            "Ljava/lang/Boolean;",
            JavaValue::Object(Some(bool_false)),
        );
        for name in ["INFO", "WARNING", "ERROR", "ALARM", "CONFIRMATION"] {
            let at_id = heap.alloc_instance("javax/microedition/lcdui/AlertType");
            class_loader.set_static(
                "javax/microedition/lcdui/AlertType",
                name,
                "Ljavax/microedition/lcdui/AlertType;",
                JavaValue::Object(Some(at_id)),
            );
        }
        let dismiss_cmd = heap.alloc_instance("javax/microedition/lcdui/Command");
        let dismiss_label = heap.alloc_string("OK");
        heap.set_field(dismiss_cmd, "label", JavaValue::Object(Some(dismiss_label)));
        heap.set_field(dismiss_cmd, "commandType", JavaValue::Int(4)); // Command.OK
        heap.set_field(dismiss_cmd, "priority", JavaValue::Int(0));
        class_loader.set_static(
            "javax/microedition/lcdui/Alert",
            "DISMISS_COMMAND",
            "Ljavax/microedition/lcdui/Command;",
            JavaValue::Object(Some(dismiss_cmd)),
        );
        Self::init_standard_statics(&mut class_loader);
        Self {
            heap,
            class_loader,
            scheduler: Scheduler::new(5000),
            context: VmContext::new(width, height, sample_rate),
            midlet_obj: None,
            is_running: false,
            input: KeyInput::new(),
            last_displayable: None,
            gc_count: 0,
            next_gc_bytes: DEFAULT_GC_BYTE_WATERMARK,
            target_fps: 30,
            max_repaints_per_tick: 1,
            device_profile: DeviceProfile::default(),
            rewind: RewindBuffer::default(),
            audio_mix_buf: Vec::new(),
            audio_player_buf: Vec::new(),
        }
    }

    /// Event-driven sleep hint (in ms) until the next required VM wake-up:
    /// - `0` if any thread is `Ready`, UI events are queued, or audio players are `STATE_STARTED`;
    /// - `> 0` for the earliest sleeping thread or scheduled `TimerTask`;
    /// - `-1` if completely idle (waiting for external user input).
    pub fn next_wake_ms(&self) -> i32 {
        if !self.context.ui_queue.is_empty()
            || self
                .context
                .players
                .values()
                .any(|p| p.state == crate::media::manager::STATE_STARTED)
        {
            return 0;
        }
        let thread_wait = self.scheduler.next_wake_time_ms();
        let timer_wait = self
            .context
            .timers
            .next_fire_delay_ms(self.scheduler.current_time_ms);
        match (thread_wait, timer_wait) {
            (Some(a), Some(b)) => a.min(b).min(i32::MAX as u64) as i32,
            (Some(a), None) | (None, Some(a)) => a.min(i32::MAX as u64) as i32,
            (None, None) => -1,
        }
    }

    /// Total estimated guest heap + native offscreen pixel memory in bytes.
    pub fn total_managed_bytes(&self) -> usize {
        self.heap
            .estimated_bytes()
            .saturating_add(self.context.native_pixel_bytes())
    }

    pub fn set_sound_enabled(&mut self, enabled: bool) {
        self.context.sound_enabled = enabled;
        if !enabled {
            self.context.audio.clear();
        }
    }

    pub fn set_target_fps(&mut self, fps: u32) {
        let valid_fps = match fps {
            15 => 15,
            20 => 20,
            60 => 60,
            _ => 30,
        };
        self.target_fps = valid_fps;
        self.context.target_fps = valid_fps;
    }

    pub fn get_target_fps(&self) -> u32 {
        self.target_fps
    }

    pub fn init_standard_statics(cl: &mut ClassLoader) {
        // Canvas key & action constants
        let c = "javax/microedition/lcdui/Canvas";
        cl.set_static(c, "UP", "I", JavaValue::Int(1));
        cl.set_static(c, "LEFT", "I", JavaValue::Int(2));
        cl.set_static(c, "RIGHT", "I", JavaValue::Int(5));
        cl.set_static(c, "DOWN", "I", JavaValue::Int(6));
        cl.set_static(c, "FIRE", "I", JavaValue::Int(8));
        cl.set_static(c, "GAME_A", "I", JavaValue::Int(9));
        cl.set_static(c, "GAME_B", "I", JavaValue::Int(10));
        cl.set_static(c, "GAME_C", "I", JavaValue::Int(11));
        cl.set_static(c, "GAME_D", "I", JavaValue::Int(12));
        cl.set_static(c, "KEY_NUM0", "I", JavaValue::Int(48));
        cl.set_static(c, "KEY_NUM1", "I", JavaValue::Int(49));
        cl.set_static(c, "KEY_NUM2", "I", JavaValue::Int(50));
        cl.set_static(c, "KEY_NUM3", "I", JavaValue::Int(51));
        cl.set_static(c, "KEY_NUM4", "I", JavaValue::Int(52));
        cl.set_static(c, "KEY_NUM5", "I", JavaValue::Int(53));
        cl.set_static(c, "KEY_NUM6", "I", JavaValue::Int(54));
        cl.set_static(c, "KEY_NUM7", "I", JavaValue::Int(55));
        cl.set_static(c, "KEY_NUM8", "I", JavaValue::Int(56));
        cl.set_static(c, "KEY_NUM9", "I", JavaValue::Int(57));
        cl.set_static(c, "KEY_STAR", "I", JavaValue::Int(42));
        cl.set_static(c, "KEY_POUND", "I", JavaValue::Int(35));

        // GameCanvas
        let gc = "javax/microedition/lcdui/game/GameCanvas";
        cl.set_static(gc, "UP_PRESSED", "I", JavaValue::Int(1 << 1));
        cl.set_static(gc, "LEFT_PRESSED", "I", JavaValue::Int(1 << 2));
        cl.set_static(gc, "RIGHT_PRESSED", "I", JavaValue::Int(1 << 5));
        cl.set_static(gc, "DOWN_PRESSED", "I", JavaValue::Int(1 << 6));
        cl.set_static(gc, "FIRE_PRESSED", "I", JavaValue::Int(1 << 8));
        cl.set_static(gc, "GAME_A_PRESSED", "I", JavaValue::Int(1 << 9));
        cl.set_static(gc, "GAME_B_PRESSED", "I", JavaValue::Int(1 << 10));
        cl.set_static(gc, "GAME_C_PRESSED", "I", JavaValue::Int(1 << 11));
        cl.set_static(gc, "GAME_D_PRESSED", "I", JavaValue::Int(1 << 12));

        // FullCanvas (Nokia)
        let fc = "com/nokia/mid/ui/FullCanvas";
        cl.set_static(fc, "KEY_SOFTKEY1", "I", JavaValue::Int(-6));
        cl.set_static(fc, "KEY_SOFTKEY2", "I", JavaValue::Int(-7));
        cl.set_static(fc, "KEY_SOFTKEY3", "I", JavaValue::Int(-5));
        cl.set_static(fc, "KEY_UP_ARROW", "I", JavaValue::Int(-1));
        cl.set_static(fc, "KEY_DOWN_ARROW", "I", JavaValue::Int(-2));
        cl.set_static(fc, "KEY_LEFT_ARROW", "I", JavaValue::Int(-3));
        cl.set_static(fc, "KEY_RIGHT_ARROW", "I", JavaValue::Int(-4));
        cl.set_static(fc, "KEY_SEND", "I", JavaValue::Int(-10));
        cl.set_static(fc, "KEY_END", "I", JavaValue::Int(-11));
        cl.set_static(fc, "KEY_CLEAR", "I", JavaValue::Int(-8));

        // Graphics
        let gr = "javax/microedition/lcdui/Graphics";
        cl.set_static(gr, "HCENTER", "I", JavaValue::Int(1));
        cl.set_static(gr, "VCENTER", "I", JavaValue::Int(2));
        cl.set_static(gr, "LEFT", "I", JavaValue::Int(4));
        cl.set_static(gr, "RIGHT", "I", JavaValue::Int(8));
        cl.set_static(gr, "TOP", "I", JavaValue::Int(16));
        cl.set_static(gr, "BOTTOM", "I", JavaValue::Int(32));
        cl.set_static(gr, "BASELINE", "I", JavaValue::Int(64));
        cl.set_static(gr, "SOLID", "I", JavaValue::Int(0));
        cl.set_static(gr, "DOTTED", "I", JavaValue::Int(1));

        // Font
        let font = "javax/microedition/lcdui/Font";
        cl.set_static(font, "STYLE_PLAIN", "I", JavaValue::Int(0));
        cl.set_static(font, "STYLE_BOLD", "I", JavaValue::Int(1));
        cl.set_static(font, "STYLE_ITALIC", "I", JavaValue::Int(2));
        cl.set_static(font, "STYLE_UNDERLINED", "I", JavaValue::Int(4));
        cl.set_static(font, "SIZE_SMALL", "I", JavaValue::Int(8));
        cl.set_static(font, "SIZE_MEDIUM", "I", JavaValue::Int(0));
        cl.set_static(font, "SIZE_LARGE", "I", JavaValue::Int(16));
        cl.set_static(font, "FACE_SYSTEM", "I", JavaValue::Int(0));
        cl.set_static(font, "FACE_MONOSPACE", "I", JavaValue::Int(32));
        cl.set_static(font, "FACE_PROPORTIONAL", "I", JavaValue::Int(64));

        // Sprite
        let spr = "javax/microedition/lcdui/game/Sprite";
        cl.set_static(spr, "TRANS_NONE", "I", JavaValue::Int(0));
        cl.set_static(spr, "TRANS_ROT90", "I", JavaValue::Int(5));
        cl.set_static(spr, "TRANS_ROT180", "I", JavaValue::Int(3));
        cl.set_static(spr, "TRANS_ROT270", "I", JavaValue::Int(6));
        cl.set_static(spr, "TRANS_MIRROR", "I", JavaValue::Int(2));
        cl.set_static(spr, "TRANS_MIRROR_ROT90", "I", JavaValue::Int(7));
        cl.set_static(spr, "TRANS_MIRROR_ROT180", "I", JavaValue::Int(1));
        cl.set_static(spr, "TRANS_MIRROR_ROT270", "I", JavaValue::Int(4));

        // DirectGraphics
        let dg = "com/nokia/mid/ui/DirectGraphics";
        cl.set_static(dg, "TYPE_BYTE_1_GRAY", "I", JavaValue::Int(1));
        cl.set_static(dg, "TYPE_BYTE_1_GRAY_VERTICAL", "I", JavaValue::Int(-1));
        cl.set_static(dg, "TYPE_BYTE_2_GRAY", "I", JavaValue::Int(2));
        cl.set_static(dg, "TYPE_BYTE_4_GRAY", "I", JavaValue::Int(4));
        cl.set_static(dg, "TYPE_BYTE_8_GRAY", "I", JavaValue::Int(8));
        cl.set_static(dg, "TYPE_BYTE_332_RGB", "I", JavaValue::Int(332));
        cl.set_static(dg, "TYPE_USHORT_4444_ARGB", "I", JavaValue::Int(4444));
        cl.set_static(dg, "TYPE_USHORT_444_RGB", "I", JavaValue::Int(444));
        cl.set_static(dg, "TYPE_USHORT_555_RGB", "I", JavaValue::Int(555));
        cl.set_static(dg, "TYPE_USHORT_565_RGB", "I", JavaValue::Int(565));
        cl.set_static(dg, "TYPE_USHORT_1555_ARGB", "I", JavaValue::Int(1555));
        cl.set_static(dg, "TYPE_INT_888_RGB", "I", JavaValue::Int(888));
        cl.set_static(dg, "TYPE_INT_8888_ARGB", "I", JavaValue::Int(8888));
        cl.set_static(dg, "FLIP_HORIZONTAL", "I", JavaValue::Int(8192));
        cl.set_static(dg, "FLIP_VERTICAL", "I", JavaValue::Int(16384));
        cl.set_static(dg, "ROTATE_90", "I", JavaValue::Int(90));
        cl.set_static(dg, "ROTATE_180", "I", JavaValue::Int(180));
        cl.set_static(dg, "ROTATE_270", "I", JavaValue::Int(270));

        // Player
        let pl = "javax/microedition/media/Player";
        cl.set_static(pl, "TIME_UNKNOWN", "J", JavaValue::Long(-1));
        cl.set_static(pl, "UNREALIZED", "I", JavaValue::Int(100));
        cl.set_static(pl, "REALIZED", "I", JavaValue::Int(200));
        cl.set_static(pl, "PREFETCHED", "I", JavaValue::Int(300));
        cl.set_static(pl, "STARTED", "I", JavaValue::Int(400));
        cl.set_static(pl, "CLOSED", "I", JavaValue::Int(0));
    }

    pub fn load_jar(&mut self, jar_bytes: &[u8]) -> Result<String, String> {
        self.load_jar_with_filename(jar_bytes, None)
    }

    pub fn load_jar_with_filename(
        &mut self,
        jar_bytes: &[u8],
        filename: Option<&str>,
    ) -> Result<String, String> {
        let jar = JarArchive::parse(jar_bytes)?;
        let manifest = jar.manifest.clone().unwrap_or_default();

        // If a previous JAR was already loaded, reset all guest state (threads, heap, audio, players, RMS)
        if self.context.jar.is_some() {
            let strict_mode = self.context.strict_mode;
            let whitebox_enabled = self.context.whitebox.is_some();
            let target_fps = self.target_fps;
            let sample_rate = self.context.audio.sample_rate;
            let w = self.context.screen_width;
            let h = self.context.screen_height;
            let jad = self.context.jad.take();
            let prev_filename = self.context.jar_filename.take();
            *self = Self::new(w, h, sample_rate);
            self.set_strict_mode(strict_mode);
            self.set_whitebox_enabled(whitebox_enabled);
            self.set_target_fps(target_fps);
            self.context.jad = jad;
            self.context.jar_filename = prev_filename;
        }

        if let Some(f) = filename {
            self.context.jar_filename = Some(f.to_string());
        }
        let effective_filename = filename.or(self.context.jar_filename.as_deref());

        // 0. Resolution-Agnostic Engine: Auto-detect native resolution from Manifest, JAD, Filename, and Assets
        let detected = j2me_core::jar::ResolutionDetector::detect(
            Some(&manifest),
            self.context.jad.as_ref(),
            effective_filename,
            Some(&jar),
        );
        self.set_screen_size(detected.width, detected.height);
        println!(
            " [RESOLUTION] Auto-detected native display: {}x{} (source: {})",
            detected.width, detected.height, detected.source
        );

        // Load all .class files from JAR into ClassLoader
        let mut _loaded = 0;
        let mut _failed = 0;
        let mut class_names = Vec::new();
        for (path, data) in &jar.entries {
            if path.ends_with(".class") {
                match ClassFile::parse(data) {
                    Ok(class_file) => {
                        class_names.push(class_file.this_class.clone());
                        self.class_loader.define_class(class_file);
                        _loaded += 1;
                    }
                    Err(e) => {
                        eprintln!("[CLASS PARSE FAIL] {}: {}", path, e);
                        _failed += 1;
                    }
                }
            }
        }

        let primary_class = manifest
            .get_primary_midlet_class()
            .or_else(|| {
                class_names
                    .iter()
                    .find(|name| {
                        self.class_loader.find_method(name, "startApp", "()V").is_some()
                    })
                    .cloned()
                    .or_else(|| {
                        class_names
                            .iter()
                            .find(|name| {
                                let l = name.to_lowercase();
                                l.contains("midlet") || l.ends_with("main") || l.ends_with("game")
                            })
                            .cloned()
                    })
                    .or_else(|| class_names.first().cloned())
            })
            .ok_or_else(|| "No runnable class found in JAR archive".to_string())?;

        let app_name = manifest.midlet_name().unwrap_or("J2ME Game").to_string();
        self.context.jar = Some(jar);
        let normalized_cls = primary_class.replace('.', "/");

        // Auto-inject game compatibility properties
        let is_heroes_lore = app_name.to_lowercase().contains("heroes lore")
            || normalized_cls.contains("rpg/GameMIDlet");
        if is_heroes_lore && self.get_app_property("HO-Demo").is_none() {
            self.set_app_property("HO-Demo", "PAID");
        }

        // Instantiate MIDlet class
        let midlet_id = self.heap.alloc_instance(&normalized_cls);
        self.midlet_obj = Some(midlet_id);

        let mut main_thread_frames = Vec::new();

        // 1. startApp frame (pushed first, at bottom of call_stack)
        if let Some(start_method) =
            self.class_loader
                .find_method(&normalized_cls, "startApp", "()V")
        {
            let mut start_frame = Frame::new(
                normalized_cls.clone(),
                "startApp".to_string(),
                "()V".to_string(),
                Arc::clone(&start_method.instructions),
                start_method.max_locals,
                start_method.max_stack,
                start_method.exception_table.clone(),
                Arc::clone(&start_method.pc_map),
            )
            .with_method_id(start_method.method_id);
            if start_method.is_synchronized() {
                start_frame.sync_monitor = Some(midlet_id);
            }
            start_frame.set_local(0, JavaValue::Object(Some(midlet_id)));
            main_thread_frames.push(start_frame);
        } else {
            eprintln!("[WARN] startApp ()V not found in {}", normalized_cls);
        }

        // 2. <init> frame (pushed second, on top of startApp in call_stack)
        if let Some(init_method) = self
            .class_loader
            .find_method(&normalized_cls, "<init>", "()V")
        {
            println!(
                "[INIT] Found <init> with {} instructions",
                init_method.instructions.len()
            );
            let mut init_frame = Frame::new(
                normalized_cls.clone(),
                "<init>".to_string(),
                "()V".to_string(),
                Arc::clone(&init_method.instructions),
                init_method.max_locals,
                init_method.max_stack,
                init_method.exception_table.clone(),
                Arc::clone(&init_method.pc_map),
            )
            .with_method_id(init_method.method_id);
            if init_method.is_synchronized() {
                init_frame.sync_monitor = Some(midlet_id);
            }
            init_frame.set_local(0, JavaValue::Object(Some(midlet_id)));
            main_thread_frames.push(init_frame);
        } else {
            eprintln!("[WARN] <init> ()V not found in {}", normalized_cls);
        }

        if !main_thread_frames.is_empty() {
            let initial = main_thread_frames.remove(0);
            let tid = self.scheduler.allocate_thread_id();
            let mut thread = GreenThread::new(tid, "main".to_string(), initial, Some(midlet_id));
            while !main_thread_frames.is_empty() {
                thread.call_stack.push(main_thread_frames.remove(0));
            }
            for f in &thread.call_stack {
                if let Some(m) = f.sync_monitor {
                    if !self.scheduler.try_acquire_monitor(tid, m) {
                        self.scheduler.block_on_monitor(tid, m, 1);
                    }
                }
            }
            thread.strict_mode = self.context.strict_mode;
            self.scheduler.threads.push(thread);
        }

        self.context.is_destroyed = false;
        self.context.call_serially_executed_this_tick.clear();
        self.context.deferred_call_serially.clear();
        self.is_running = true;
        Ok(app_name)
    }

    /// Loads and parses an Application Descriptor (JAD) file.
    pub fn load_jad(&mut self, jad_bytes: &[u8]) {
        if let Ok(text) = std::str::from_utf8(jad_bytes) {
            self.load_jad_str(text);
        }
    }

    /// Loads and parses an Application Descriptor (JAD) string.
    pub fn load_jad_str(&mut self, jad_str: &str) {
        self.context.jad = Some(j2me_core::jar::Jad::parse(jad_str));
    }

    /// Sets or overrides an application property directly in the JAD descriptor.
    pub fn set_app_property(&mut self, key: &str, value: &str) {
        if self.context.jad.is_none() {
            self.context.jad = Some(j2me_core::jar::Jad::default());
        }
        if let Some(ref mut jad) = self.context.jad {
            jad.properties.insert(key.to_string(), value.to_string());
        }
    }

    /// Dynamically adjust screen resolution (e.g., 128x128, 176x208, 240x320, 320x240).
    pub fn set_screen_size(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || width > 2048 || height > 2048 {
            return;
        }
        let total_pixels = (width as usize) * (height as usize);
        self.context.screen_width = width;
        self.context.screen_height = height;
        self.context.framebuffer = vec![0xFF000000; total_pixels];
        self.context.game_canvas_buffers.clear();
        self.context.graphics.width = width as i32;
        self.context.graphics.height = height as i32;
        self.context.graphics.clip_x = 0;
        self.context.graphics.clip_y = 0;
        self.context.graphics.clip_w = width as i32;
        self.context.graphics.clip_h = height as i32;
        for ctx in self.context.graphics_contexts.values_mut() {
            if matches!(
                ctx.target,
                crate::bridge::context::GraphicsTarget::Display
                    | crate::bridge::context::GraphicsTarget::GameCanvas(_)
            ) {
                ctx.graphics.width = width as i32;
                ctx.graphics.height = height as i32;
                ctx.graphics.clip_x = ctx.graphics.clip_x.clamp(0, width as i32);
                ctx.graphics.clip_y = ctx.graphics.clip_y.clamp(0, height as i32);
                ctx.graphics.clip_w = ctx
                    .graphics
                    .clip_w
                    .clamp(0, (width as i32) - ctx.graphics.clip_x);
                ctx.graphics.clip_h = ctx
                    .graphics
                    .clip_h
                    .clamp(0, (height as i32) - ctx.graphics.clip_y);
            }
        }
        self.context.screen_dirty = true;
    }

    pub fn get_screen_resolution(&self) -> (u32, u32) {
        (self.context.screen_width, self.context.screen_height)
    }

    pub fn set_jar_filename(&mut self, filename: &str) {
        self.context.jar_filename = Some(filename.to_string());
    }

    /// Retrieves an application property following MIDP precedence (JAD overrides Manifest).
    pub fn get_app_property(&self, key: &str) -> Option<&str> {
        self.context.get_app_property(key)
    }

    pub fn record_uncaught_exception(&mut self, thread_idx: usize, eid: ObjectId) {
        let th_name = self.scheduler.threads[thread_idx].name.clone();
        let exc_name = if let Some(ObjectData::Instance(inst)) = self.heap.get(eid) {
            inst.class_name.clone()
        } else {
            "UnknownException".to_string()
        };
        eprintln!(
            "[VM ERROR] Thread '{}' unhandled exception: {} (ObjectId {:?})",
            th_name, exc_name, eid
        );
        let rec = self.scheduler.threads[thread_idx]
            .last_exception_event
            .as_ref()
            .map(|ev| crate::bridge::context::GuestExceptionRecord {
                exception_class: ev.exception_class.clone(),
                message: ev.message.clone(),
                thread_name: ev.thread_name.clone(),
                class_name: ev.class_name.clone(),
                method_name: ev.method_name.clone(),
                descriptor: ev.descriptor.clone(),
                pc: ev.pc,
                caught: false,
                stack_trace: ev.stack_trace.clone(),
            });
        self.context.exception_telemetry.last_uncaught = rec.clone();
        self.context
            .exception_telemetry
            .uncaught_exception_threads
            .push(th_name.clone());
        let other_alive = self
            .scheduler
            .threads
            .iter()
            .enumerate()
            .filter(|(i, t)| *i != thread_idx && t.is_alive())
            .count();
        if th_name == "main" || other_alive == 0 {
            self.context.exception_telemetry.fatal_guest_exception = rec;
        }
        self.scheduler.threads[thread_idx].state = ThreadState::Terminated;
    }

    /// Advance emulator by delta_ms
    pub fn tick(&mut self, delta_ms: f64) -> bool {
        if !self.is_running || self.context.is_destroyed {
            self.is_running = false;
            return false;
        }
        self.context.tick_count = self.context.tick_count.saturating_add(1);

        let actual_delta = if delta_ms > 0.0 {
            delta_ms.min(1000.0)
        } else {
            1000.0 / (self.target_fps as f64)
        };

        let t_sched_start = Timer::start();
        self.scheduler.tick_time_rational(actual_delta);
        self.context.scheduler_time_us += t_sched_start.elapsed_micros();

        self.context.repaints_this_tick = 0;
        self.context.tick_budget_exhausted = false;
        self.context.call_serially_executed_this_tick.clear();
        if !self.context.deferred_call_serially.is_empty() {
            let deferred = std::mem::take(&mut self.context.deferred_call_serially);
            for r_id in deferred {
                self.context.ui_queue.post_call_serially(r_id);
            }
        }

        // Drain pending input before executing VM instruction slice and render
        if self.last_displayable != self.context.current_displayable {
            if self.last_displayable.is_some() {
                self.input.canvas_changed();
                if let Some(wb) = self.context.whitebox.as_mut() {
                    if wb.staging_frame_texts.is_empty() {
                        wb.clear_frame_texts();
                    }
                }
            }
            self.last_displayable = self.context.current_displayable;
        }
        self.input.advance(self.scheduler.current_time_ms);
        self.dispatch_ui();

        // Reset per-frame yield count for all active threads
        for t in &mut self.scheduler.threads {
            t.yield_count_in_frame = 0;
        }

        let max_frame_instructions = if self.context.repaints_this_tick > 0 {
            300_000
        } else {
            500_000
        };
        let mut total_executed = 0;

        while total_executed < max_frame_instructions {
            let t_sched = Timer::start();
            let ready_idx = match self.scheduler.next_ready_thread_index() {
                Some(idx) => idx,
                None => {
                    if !self.context.ui_queue.is_empty() {
                        self.dispatch_ui();
                        if let Some(idx) = self.scheduler.next_ready_thread_index() {
                            idx
                        } else {
                            break;
                        }
                    } else if self.scheduler.threads.iter().filter(|t| t.is_alive()).all(|t| matches!(t.state, ThreadState::Blocked { .. })) && self.scheduler.active_thread_count() > 0 {
                        if self.scheduler.break_deadlocks() {
                            if let Some(idx) = self.scheduler.next_ready_thread_index() {
                                idx
                            } else {
                                break;
                            }
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }
            };
            self.context.scheduler_time_us += t_sched.elapsed_micros();

            let t_vm = Timer::start();
            let prev_inst = self.scheduler.threads[ready_idx].instructions_executed;
            let step_result = if let Some(wb) = self.context.whitebox.as_mut() {
                let mut obs = WhiteBoxObserver {
                    tick: self.context.tick_count,
                    wb,
                };
                Interpreter::step_slice_observed(
                    &mut self.scheduler.threads[ready_idx],
                    &mut self.class_loader,
                    &mut self.heap,
                    5000,
                    &mut obs,
                )
            } else {
                Interpreter::step_slice(
                    &mut self.scheduler.threads[ready_idx],
                    &mut self.class_loader,
                    &mut self.heap,
                    5000,
                )
            };
            let executed = (self.scheduler.threads[ready_idx]
                .instructions_executed
                .saturating_sub(prev_inst)) as usize;
            total_executed += executed.max(1);
            let vm_elapsed = t_vm.elapsed_micros();
            #[cfg(target_arch = "wasm32")]
            let vm_elapsed = vm_elapsed.max((executed as u64).div_ceil(16));
            self.context.vm_time_us += vm_elapsed;

            let tid = self.scheduler.threads[ready_idx].id;
            while let Some(m) = self.scheduler.threads[ready_idx]
                .pending_monitor_releases
                .pop()
            {
                self.scheduler.release_monitor(tid, m);
            }

            match step_result {
                StepResult::Continue | StepResult::QuantumYield => {}
                StepResult::Sleep(ms) => {
                    self.scheduler.threads[ready_idx].state = ThreadState::Sleeping {
                        wake_time_ms: self.scheduler.current_time_ms + ms,
                    };
                    if ms <= 15 && self.context.repaints_this_tick >= self.max_repaints_per_tick {
                        self.context.tick_budget_exhausted = true;
                    }
                }
                StepResult::Yield => {
                    self.scheduler.threads[ready_idx].state = ThreadState::Ready;
                    if self.context.repaints_this_tick >= self.max_repaints_per_tick {
                        self.context.tick_budget_exhausted = true;
                    }
                }
                StepResult::Wait(monitor) => {
                    self.scheduler.threads[ready_idx].state = ThreadState::Waiting {
                        monitor,
                        timeout_wake_ms: None,
                        saved_recursion: 1,
                    };
                }
                StepResult::MonitorEnter(monitor) => {
                    let tid = self.scheduler.threads[ready_idx].id;
                    if !self.scheduler.try_acquire_monitor(tid, monitor) {
                        self.scheduler.block_on_monitor(tid, monitor, 1);
                    }
                }
                StepResult::MonitorExit(monitor) => {
                    let tid = self.scheduler.threads[ready_idx].id;
                    if !self.scheduler.release_monitor(tid, monitor) {
                        let owned_by_other = self
                            .scheduler
                            .monitors
                            .get(&monitor)
                            .and_then(|m| m.owner)
                            .map(|o| o != tid)
                            .unwrap_or(false);
                        if owned_by_other {
                            eprintln!("[EXC] IllegalMonitorStateException on monitorexit! tid={:?} m={:?} owner={:?}", tid, monitor, self.scheduler.get_monitor_owner(monitor));
                            let exc = self
                                .heap
                                .alloc_instance("java/lang/IllegalMonitorStateException");
                            let athrow_res = if let Some(wb) = self.context.whitebox.as_mut() {
                                let mut obs = WhiteBoxObserver {
                                    tick: self.context.tick_count,
                                    wb,
                                };
                                Interpreter::handle_athrow_observed(
                                    &mut self.scheduler.threads[ready_idx],
                                    &mut self.heap,
                                    &mut self.class_loader,
                                    exc,
                                    &mut obs,
                                )
                            } else {
                                Interpreter::handle_athrow(
                                    &mut self.scheduler.threads[ready_idx],
                                    &mut self.heap,
                                    &mut self.class_loader,
                                    exc,
                                )
                            };
                            if let StepResult::UnhandledException(eid) = athrow_res {
                                self.record_uncaught_exception(ready_idx, eid);
                            }
                        }
                    }
                }
                StepResult::ThreadFinished => {
                    let java_th_obj = self.scheduler.threads[ready_idx].java_thread_obj;
                    let is_ui_dispatcher = self.scheduler.threads[ready_idx].name == UI_DISPATCHER_THREAD;
                    self.scheduler.threads[ready_idx].state = ThreadState::Terminated;
                    if let Some(target_obj) = java_th_obj {
                        self.scheduler.wake_threads_waiting_for(target_obj);
                    }
                    if is_ui_dispatcher {
                        self.scheduler.clean_terminated();
                        if !self.context.ui_queue.is_empty() {
                            self.dispatch_ui();
                        }
                    }
                }
                StepResult::NativeCall {
                    class_name,
                    method_name,
                    descriptor,
                    receiver,
                    args,
                } => {
                    total_executed += 5;
                    thread_local! {
                        static METHOD_KEY_BUF: std::cell::RefCell<String> = std::cell::RefCell::new(String::with_capacity(128));
                    }
                    let already_recorded = METHOD_KEY_BUF.with(|buf| {
                        let mut b = buf.borrow_mut();
                        b.clear();
                        b.push_str(&class_name);
                        b.push('.');
                        b.push_str(&method_name);
                        self.context.apis_invoked.contains(&**b)
                    });
                    if !already_recorded {
                        let method_key = format!("{}.{}", class_name, method_name);
                        self.context.apis_invoked.insert(method_key.clone());
                        self.context.platform_apis_invoked.insert(method_key);
                    }
                    let res = NativeBridge::dispatch(
                        &class_name,
                        &method_name,
                        &descriptor,
                        receiver,
                        &args,
                        &mut self.heap,
                        &mut self.class_loader,
                        &mut self.scheduler,
                        &mut self.context,
                        ready_idx,
                    );
                    self.context.native_calls_count += 1;
                    if self.context.recent_native_calls.len() >= 8 {
                        self.context.recent_native_calls.pop_front();
                    }
                    if res.is_err() {
                        self.context.recent_native_calls.push_back(format!(
                            "{}.{}{} -> Err",
                            class_name, method_name, descriptor
                        ));
                    } else {
                        self.context.recent_native_calls.push_back(format!(
                            "{}.{}",
                            class_name, method_name
                        ));
                    }

                    if self.context.is_destroyed {
                        self.is_running = false;
                        break;
                    }
                    let is_void = descriptor.ends_with(")V");
                    match res {
                        Ok(Some(return_val)) => {
                            if !is_void {
                                if let Some(top_frame) =
                                    self.scheduler.threads[ready_idx].current_frame_mut()
                                {
                                    top_frame.push(return_val);
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(e) => {
                            if e.starts_with("EXC:") {
                                let parts: Vec<&str> = e.split(':').collect();
                                if parts.len() >= 2 {
                                    let exc_cls = parts[1].trim();
                                    let exc_id = if parts.len() >= 3 {
                                        if let Ok(raw_id) = parts[2].trim().parse::<u32>() {
                                            j2me_core::heap::object::ObjectId(raw_id)
                                        } else {
                                            let inst = self.heap.alloc_instance(exc_cls);
                                            let msg_sid = self.heap.alloc_string(parts[2].trim());
                                            self.heap.set_field(
                                                inst,
                                                "detailMessage",
                                                JavaValue::Object(Some(msg_sid)),
                                            );
                                            inst
                                        }
                                    } else {
                                        self.heap.alloc_instance(exc_cls)
                                    };
                                    let athrow_res = if let Some(wb) = self.context.whitebox.as_mut() {
                                        let mut obs = WhiteBoxObserver {
                                            tick: self.context.tick_count,
                                            wb,
                                        };
                                        Interpreter::handle_athrow_observed(
                                            &mut self.scheduler.threads[ready_idx],
                                            &mut self.heap,
                                            &mut self.class_loader,
                                            exc_id,
                                            &mut obs,
                                        )
                                    } else {
                                        Interpreter::handle_athrow(
                                            &mut self.scheduler.threads[ready_idx],
                                            &mut self.heap,
                                            &mut self.class_loader,
                                            exc_id,
                                        )
                                    };
                                    if let StepResult::UnhandledException(eid) = athrow_res {
                                        self.record_uncaught_exception(ready_idx, eid);
                                    }
                                    continue;
                                }
                            }
                            self.context.exception_telemetry.native_errors += 1;
                            self.context.unhandled_native_calls += 1;
                            if let Some(wb) = self.context.whitebox.as_mut() {
                                wb.record_unhandled_api(
                                    self.context.tick_count,
                                    format!("{}.{}{}", class_name, method_name, descriptor),
                                );
                            }
                            eprintln!(
                                "[NATIVE ERROR] {}.{}{} : {}",
                                class_name, method_name, descriptor, e
                            );
                            let ret_desc = if let Some(idx) = descriptor.rfind(')') {
                                &descriptor[idx + 1..]
                            } else {
                                &descriptor[..]
                            };
                            if ret_desc != "V" {
                                if let Some(top_frame) =
                                    self.scheduler.threads[ready_idx].current_frame_mut()
                                {
                                    let fallback_val = if method_name == "read" && ret_desc == "I" {
                                        JavaValue::Int(-1)
                                    } else {
                                        JavaValue::default_for_descriptor(ret_desc)
                                    };
                                    top_frame.push(fallback_val);
                                }
                            }
                        }
                    }
                }
                StepResult::UnhandledException(exc_id) => {
                    self.record_uncaught_exception(ready_idx, exc_id);
                }
                StepResult::Error(err) => {
                    let th = &self.scheduler.threads[ready_idx];
                    let th_name = th.name.clone();
                    let stack_trace: Vec<String> = th
                        .call_stack
                        .iter()
                        .rev()
                        .map(|f| format!("{}.{}{} (pc={})", f.class_name, f.method_name, f.descriptor, f.pc))
                        .collect();
                    let (cls_name, m_name, desc, err_pc, frame_info) = th
                        .current_frame()
                        .map(|f| {
                            let inst_info = f
                                .instructions
                                .get(f.pc.saturating_sub(1))
                                .map(|i| format!("{:?}", i))
                                .unwrap_or_else(|| "unknown".to_string());
                            (
                                f.class_name.clone(),
                                f.method_name.clone(),
                                f.descriptor.clone(),
                                f.pc,
                                format!(
                                    "{}.{}{} at pc {} (prev instr: {:?})",
                                    f.class_name, f.method_name, f.descriptor, f.pc, inst_info
                                ),
                            )
                        })
                        .unwrap_or_else(|| (String::new(), String::new(), String::new(), 0, String::new()));
                    let full_err = format!("{} in {}", err, frame_info);
                    eprintln!(
                        "[VM ERROR] Thread '{}' execution error: {}",
                        th_name, full_err
                    );
                    let rec = crate::bridge::context::GuestExceptionRecord {
                        exception_class: "VMExecutionError".to_string(),
                        message: Some(full_err.clone()),
                        thread_name: th_name.clone(),
                        class_name: cls_name.clone(),
                        method_name: m_name.clone(),
                        descriptor: desc.clone(),
                        pc: err_pc,
                        caught: false,
                        stack_trace,
                    };
                    self.context.exception_telemetry.vm_errors_count += 1;
                    self.context.exception_telemetry.last_vm_error = Some(full_err);
                    self.context.exception_telemetry.last_uncaught = Some(rec.clone());
                    self.context
                        .exception_telemetry
                        .uncaught_exception_threads
                        .push(th_name);
                    if self.context.exception_telemetry.fatal_guest_exception.is_none() {
                        self.context.exception_telemetry.fatal_guest_exception = Some(rec);
                    }
                    if let Some(wb) = self.context.whitebox.as_mut() {
                        wb.record_exception(crate::bridge::whitebox::ExceptionRecord {
                            tick: self.context.tick_count,
                            caught: false,
                            exception_class: "VMExecutionError".to_string(),
                            message: Some(err),
                            throw_location: frame_info,
                            catch_location: None,
                        });
                    }
                    self.scheduler.threads[ready_idx].state = ThreadState::Terminated;
                }
            }

            if self.context.tick_budget_exhausted {
                self.context.tick_budget_exhausted = false;
                break;
            }
        }

        if !self.context.deferred_call_serially.is_empty() && !self.context.is_destroyed {
            let deferred = std::mem::take(&mut self.context.deferred_call_serially);
            for r_id in deferred {
                self.context.ui_queue.post_call_serially(r_id);
            }
        }

        for thread in &mut self.scheduler.threads {
            if let Some(ref ev) = thread.last_exception_event {
                if !ev.caught && self.context.exception_telemetry.last_uncaught.is_none() {
                    self.context.exception_telemetry.last_uncaught = Some(crate::bridge::context::GuestExceptionRecord {
                        exception_class: ev.exception_class.clone(),
                        message: ev.message.clone(),
                        thread_name: ev.thread_name.clone(),
                        class_name: ev.class_name.clone(),
                        method_name: ev.method_name.clone(),
                        descriptor: ev.descriptor.clone(),
                        pc: ev.pc,
                        caught: false,
                        stack_trace: ev.stack_trace.clone(),
                    });
                }
            }
            while let Some(ev) = thread.auto_healing_events.pop() {
                let recent_natives: Vec<String> = self.context.recent_native_calls.iter().cloned().collect();
                self.context.exception_telemetry.auto_healing_events.push(crate::bridge::context::AutoHealingEvent {
                    exception_class: ev.exception_class,
                    message: ev.message,
                    thread_name: ev.thread_name,
                    class_name: ev.class_name,
                    method_name: ev.method_name,
                    descriptor: ev.descriptor,
                    pc: ev.pc,
                    stack_trace: ev.stack_trace,
                    recent_native_calls: recent_natives,
                    timestamp_ms: self.scheduler.current_time_ms,
                    can_continue: true,
                });
            }
        }

        self.scheduler.clean_terminated();

        self.context.exception_telemetry.guest_exceptions_thrown =
            self.scheduler.total_exceptions_thrown();
        self.context.exception_telemetry.guest_exceptions_caught =
            self.scheduler.total_exceptions_caught();
        self.context.exception_telemetry.critical_exceptions_caught =
            self.scheduler.total_critical_exceptions_caught();
        self.context.exception_telemetry.caught_exception_classes =
            self.scheduler.unique_caught_exception_classes();
        self.context.exception_telemetry.guest_exceptions_uncaught =
            self.scheduler.total_exceptions_uncaught();
        self.context.exception_telemetry.auto_healing_count =
            self.scheduler.total_auto_healings();
        self.context.exception_telemetry.last_auto_healing_signature =
            self.scheduler.last_auto_healing_signature();
        self.context.exceptions_count = self.context.exception_telemetry.guest_exceptions_thrown;

        // Advance timers and schedule tasks
        let ready_timer_tasks = self.context.timers.advance(self.scheduler.current_time_ms);
        for task_id in ready_timer_tasks {
            if let Some(ObjectData::Instance(inst)) = self.heap.get(task_id) {
                let task_cls = inst.class_name.clone();
                let th_name = format!("{}-TimerTask", task_cls);
                // In Java, Timer tasks run sequentially on the timer's background thread.
                // Do not spawn duplicate concurrent threads for an already-running timer task.
                if self.scheduler.threads.iter().any(|t| t.name == th_name && t.is_alive()) {
                    continue;
                }
                if let Some(run_m) = self.class_loader.find_method(&task_cls, "run", "()V") {
                    let mut task_frame = Frame::new(
                        task_cls.clone(),
                        "run".to_string(),
                        "()V".to_string(),
                        Arc::clone(&run_m.instructions),
                        run_m.max_locals,
                        run_m.max_stack,
                        run_m.exception_table.clone(),
                        Arc::clone(&run_m.pc_map),
                    )
                    .with_method_id(run_m.method_id);
                    if run_m.is_synchronized() {
                        task_frame.sync_monitor = Some(task_id);
                    }
                    task_frame.set_local(0, JavaValue::Object(Some(task_id)));
                    self.scheduler.spawn(
                        &th_name,
                        task_frame,
                        None,
                    );
                }
            }
        }

        // Input & UI event loop
        if self.last_displayable != self.context.current_displayable {
            if self.last_displayable.is_some() {
                self.input.canvas_changed();
            }
            self.last_displayable = self.context.current_displayable;
        }
        self.input.advance(self.scheduler.current_time_ms);
        self.dispatch_ui();

        if std::env::var_os("J2ME_DEBUG_STATE").is_some() {
            let states: Vec<String> = self
                .scheduler
                .threads
                .iter()
                .map(|t| {
                    format!(
                        "{}={:?}@{}.{}@{}",
                        t.name,
                        t.state,
                        t.call_stack.last().map(|f| f.class_name.as_str()).unwrap_or(""),
                        t.call_stack.last().map(|f| f.method_name.as_str()).unwrap_or(""),
                        t.call_stack.last().map(|f| f.pc).unwrap_or(0)
                    )
                })
                .collect();
            eprintln!("[STATE] t={} {:?}", self.scheduler.current_time_ms, states);
        }

        // Mark-and-Sweep Garbage Collection (periodic, object count, or adaptive byte watermark)
        if (self.scheduler.current_time_ms % 4000 < 20 && self.heap.live_objects() > 2000)
            || self.heap.live_objects() > 25000
            || self.total_managed_bytes() >= self.next_gc_bytes
        {
            self.force_gc();
        }

        // Render audio from active MMAPI players (e.g. ~735 samples per 60fps frame @ 44100 Hz)
        let t_audio = Timer::start();
        let exact_samples = (self.context.audio.sample_rate as f64) * (actual_delta / 1000.0)
            + self.context.audio_sample_remainder;
        let audio_samples_per_frame = exact_samples.floor().max(0.0) as usize;
        self.context.audio_sample_remainder = exact_samples - (audio_samples_per_frame as f64);

        let has_started_player = audio_samples_per_frame > 0
            && self
                .context
                .players
                .values()
                .any(|p| p.state == crate::media::manager::STATE_STARTED);

        if has_started_player {
            // Honest synchronous component-wise mixing using pre-allocated scratch buffers (0 allocs/frame)
            self.audio_mix_buf.clear();
            self.audio_mix_buf.resize(audio_samples_per_frame, 0.0f32);
            let mut any_player_rendered = false;

            for player in self.context.players.values_mut() {
                if player.state == crate::media::manager::STATE_STARTED {
                    self.audio_player_buf.clear();
                    player.render_audio_samples(audio_samples_per_frame, &mut self.audio_player_buf);
                    if !self.audio_player_buf.is_empty() {
                        any_player_rendered = true;
                        let count = self.audio_player_buf.len().min(self.audio_mix_buf.len());
                        for i in 0..count {
                            self.audio_mix_buf[i] += self.audio_player_buf[i];
                        }
                    }
                }
            }

            if any_player_rendered && self.context.sound_enabled {
                for &s in &self.audio_mix_buf {
                    self.context.audio.write_sample(s.clamp(-1.0, 1.0));
                }
            }
        }
        self.context.audio_time_us += t_audio.elapsed_micros();

        let t_rast = Timer::start();
        if let Some(disp_id) = self.context.current_displayable {
            let is_alert = self
                .heap
                .get(disp_id)
                .and_then(|o| match o {
                    ObjectData::Instance(i) => Some(
                        i.class_name == "javax/microedition/lcdui/Alert"
                            || self
                                .class_loader
                                .is_instance_of(&i.class_name, "javax/microedition/lcdui/Alert"),
                    ),
                    _ => None,
                })
                .unwrap_or(false);
            if is_alert {
                self.render_alert(disp_id);
            } else if self.context.lists.contains_key(&disp_id) {
                self.render_list(disp_id);
            } else if self.context.text_boxes.contains_key(&disp_id) {
                self.render_text_box(disp_id);
            } else if self.context.forms.contains_key(&disp_id) {
                self.render_form(disp_id);
            }
        }
        self.render_softkey_bar();
        self.context.rasterizer_time_us += t_rast.elapsed_micros();

        if self.context.screen_dirty {
            if let Some(wb) = self.context.whitebox.as_mut() {
                wb.commit_frame_texts();
            }
            self.context.fb_publishes_count += 1;
            let new_hash = crate::bridge::context::hash_framebuffer(&self.context.framebuffer);
            if new_hash != self.context.last_framebuffer_hash {
                self.context.last_framebuffer_hash = new_hash;
                self.context.framebuffer_changes_count += 1;
            }
        }
        let was_dirty = self.context.screen_dirty;
        self.context.screen_dirty = false;
        self.maybe_capture_rewind_keyframe();
        was_dirty
    }

    pub fn set_device_profile(&mut self, profile: DeviceProfile) {
        self.device_profile = profile;
        self.target_fps = profile.target_fps();
        self.context.target_fps = profile.target_fps();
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

    fn maybe_capture_rewind_keyframe(&mut self) {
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

    /// Perform explicit mark-and-sweep garbage collection, returning count of collected objects.
    pub fn force_gc(&mut self) -> usize {
        self.gc_count += 1;
        let mut roots = Vec::new();
        let mut native_edges = Vec::new();

        // 1. Strong runtime roots: active displayable, MIDlet instance, UI event queue, active timers,
        // actively playing audio Players, and contended/owned monitors.
        if let Some(id) = self.context.current_displayable {
            roots.push(id);
        }
        if let Some(id) = self.midlet_obj {
            roots.push(id);
        }
        self.context.ui_queue.gc_roots(&mut roots);
        roots.extend(self.context.deferred_call_serially.iter().copied());
        self.context.timers.gc_roots(&mut roots);

        for (&p_id, player) in &self.context.players {
            if player.state == crate::media::manager::STATE_STARTED {
                roots.push(p_id);
            }
        }
        for (&mon_id, mon) in &self.scheduler.monitors {
            if mon.owner.is_some() || !mon.wait_set.is_empty() || !mon.entry_set.is_empty() {
                roots.push(mon_id);
            }
        }
        if let Some(
            crate::bridge::context::GraphicsTarget::Image(id)
            | crate::bridge::context::GraphicsTarget::GameCanvas(id),
        ) = self.context.m3g_bound_target
        {
            roots.push(id);
        }

        // 2. Conditional native peer edges (`parent -> child` traversed iff `parent` is marked live).
        // Native peer keys themselves are NOT pinned as strong roots so unreachable objects are swept.
        for (&g_id, gc) in &self.context.graphics_contexts {
            match gc.target {
                crate::bridge::context::GraphicsTarget::Image(img_id) => {
                    native_edges.push((g_id, img_id));
                }
                crate::bridge::context::GraphicsTarget::GameCanvas(cid) => {
                    native_edges.push((g_id, cid));
                }
                _ => {}
            }
        }
        for (&dg_id, &g_id) in &self.context.dg_to_graphics {
            native_edges.push((dg_id, g_id));
        }
        for (&disp_id, cmds) in &self.context.displayable_commands {
            if let Some(listener) = cmds.listener {
                native_edges.push((disp_id, listener));
            }
            for &cmd_id in &cmds.commands {
                native_edges.push((disp_id, cmd_id));
            }
        }
        for (&l_id, list) in &self.context.lists {
            if let Some(cmd) = list.select_command {
                native_edges.push((l_id, cmd));
            }
            for elem in &list.elements {
                if let Some(img) = elem.image_part {
                    native_edges.push((l_id, img));
                }
            }
        }
        for (&f_id, form) in &self.context.forms {
            for &item_id in &form.items {
                native_edges.push((f_id, item_id));
            }
        }
        for (&si_id, si) in &self.context.string_items {
            if let Some(font_id) = si.font {
                native_edges.push((si_id, font_id));
            }
        }
        for (&tl_id, tl) in &self.context.tiled_layers {
            if let Some(iid) = tl.image_id {
                native_edges.push((tl_id, iid));
            }
        }
        for (&lm_id, lm) in &self.context.layer_managers {
            for &layer_id in &lm.layers {
                native_edges.push((lm_id, layer_id));
            }
        }
        for (&parent_id, children) in &self.context.m3g_children {
            for &c in children {
                native_edges.push((parent_id, c));
                native_edges.push((c, parent_id));
            }
        }
        for (&p_id, &vc_id) in &self.context.player_volume_controls {
            native_edges.push((p_id, vc_id));
            native_edges.push((vc_id, p_id));
        }
        for (&vc_id, vc) in &self.context.volume_controls {
            if let Some(p_id) = vc.player_obj {
                native_edges.push((vc_id, p_id));
            }
        }

        let collected = j2me_core::gc::GarbageCollector::collect_with_edges(
            &mut self.heap,
            &self.scheduler.threads,
            &self.class_loader,
            &roots,
            &native_edges,
        );

        // 3. Sweep unmarked native peers across all VmContext & Scheduler maps.
        self.context
            .images
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .graphics_contexts
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context.dg_to_graphics.retain(|dg_id, g_id| {
            self.heap.get(*dg_id).is_some() && self.heap.get(*g_id).is_some()
        });
        self.context
            .lists
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .text_boxes
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .forms
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .string_items
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .tiled_layers
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .sprites
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .dates
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .layer_managers
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .m3g_transforms
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context.m3g_children.retain(|id, children| {
            if self.heap.get(*id).is_none() {
                return false;
            }
            children.retain(|c| self.heap.get(*c).is_some());
            true
        });
        self.context
            .volume_controls
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context.player_volume_controls.retain(|p_id, vc_id| {
            self.heap.get(*p_id).is_some() && self.heap.get(*vc_id).is_some()
        });
        self.context
            .players
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .message_digests
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context.displayable_commands.retain(|id, cmds| {
            if self.heap.get(*id).is_none() {
                return false;
            }
            cmds.commands.retain(|c| self.heap.get(*c).is_some());
            if let Some(l) = cmds.listener {
                if self.heap.get(l).is_none() {
                    cmds.listener = None;
                }
            }
            true
        });
        self.context.timers.purge_dead_objects(&self.heap);
        self.scheduler.monitors.retain(|id, m| {
            self.heap.get(*id).is_some()
                && (m.owner.is_some() || !m.wait_set.is_empty() || !m.entry_set.is_empty())
        });

        let active_gc_targets: std::collections::HashSet<j2me_core::heap::object::ObjectId> = self
            .context
            .graphics_contexts
            .values()
            .filter_map(|gc| match gc.target {
                crate::bridge::context::GraphicsTarget::GameCanvas(cid) => Some(cid),
                _ => None,
            })
            .collect();
        self.context
            .game_canvas_buffers
            .retain(|id, _| self.heap.get(*id).is_some() || active_gc_targets.contains(id));
        self.context
            .game_canvas_suppress_keys
            .retain(|id, _| self.heap.get(*id).is_some());

        let live_bytes = self.total_managed_bytes();
        self.next_gc_bytes = live_bytes
            .saturating_add(live_bytes / 2)
            .max(DEFAULT_GC_BYTE_WATERMARK);

        collected
    }

    /// Renders standard LCDUI softkey bar for non-FullCanvas displayables.
    pub fn render_softkey_bar(&mut self) {
        let disp_id = match self.context.current_displayable {
            Some(id) => id,
            None => return,
        };

        // Check if FullCanvas or full screen mode
        let is_full = if let Some(ObjectData::Instance(inst)) = self.heap.get(disp_id) {
            let cls = inst.class_name.clone();
            self.class_loader
                .is_instance_of(&cls, "com/nokia/mid/ui/FullCanvas")
                || self
                    .context
                    .displayable_commands
                    .get(&disp_id)
                    .map(|e| e.is_full_screen)
                    .unwrap_or(false)
        } else {
            return;
        };

        if is_full {
            return;
        }

        let (soft1_cmd, soft2_cmd) = self.context.get_soft_commands(disp_id, &self.heap);
        if soft1_cmd.is_none() && soft2_cmd.is_none() {
            return;
        }

        let w = self.context.screen_width as usize;
        let h = self.context.screen_height as usize;
        let bar_h = self.context.softkey_bar_height() as usize;
        if h <= bar_h {
            return;
        }

        let bar_start = h - bar_h;
        // Dark bar background (0xFF1A2634)
        for y in bar_start..h {
            for x in 0..w {
                self.context.framebuffer[y * w + x] = 0xFF1A2634;
            }
        }
        // Top border line (0xFF3A4E66)
        for x in 0..w {
            self.context.framebuffer[bar_start * w + x] = 0xFF3A4E66;
        }

        let prev_color = self.context.graphics.current_color;
        self.context.graphics.current_color = 0xFFFFFFFF;

        // Render soft1 label on the left
        if let Some(cmd) = soft1_cmd {
            let label = self.heap.get_field(cmd, "label");
            if let Ok(Some(str_id)) = label.as_object() {
                if let Some(s) = self.heap.get_string_utf8(str_id) {
                    self.context.graphics.draw_string(
                        &mut self.context.framebuffer,
                        &s,
                        4,
                        (bar_start + 4) as i32,
                        0,
                    );
                }
            }
        }

        // Render soft2 label on the right
        if let Some(cmd) = soft2_cmd {
            let label = self.heap.get_field(cmd, "label");
            if let Ok(Some(str_id)) = label.as_object() {
                if let Some(s) = self.heap.get_string_utf8(str_id) {
                    let text_w = self.context.graphics.font.string_width(&s);
                    let x = (w as i32) - text_w - 4;
                    self.context.graphics.draw_string(
                        &mut self.context.framebuffer,
                        &s,
                        x.max(4),
                        (bar_start + 4) as i32,
                        0,
                    );
                }
            }
        }

        self.context.graphics.current_color = prev_color;
    }

    pub fn dispatch_command(&mut self, displayable: ObjectId, cmd_id: ObjectId) -> bool {
        if let Some(listener_id) = self
            .context
            .displayable_commands
            .get(&displayable)
            .and_then(|e| e.listener)
        {
            if let Some(ObjectData::Instance(l_inst)) = self.heap.get(listener_id) {
                let l_cls = l_inst.class_name.clone();
                if let Some(ca_m) = self.class_loader.find_method(
                    &l_cls,
                    "commandAction",
                    "(Ljavax/microedition/lcdui/Command;Ljavax/microedition/lcdui/Displayable;)V",
                ) {
                    let mut ca_frame = Frame::new(
                        l_cls,
                        "commandAction".to_string(),
                        "(Ljavax/microedition/lcdui/Command;Ljavax/microedition/lcdui/Displayable;)V"
                            .to_string(),
                        Arc::clone(&ca_m.instructions),
                        ca_m.max_locals,
                        ca_m.max_stack,
                        ca_m.exception_table.clone(),
                        Arc::clone(&ca_m.pc_map),
                    )
                    .with_method_id(ca_m.method_id);
                    if ca_m.is_synchronized() {
                        ca_frame.sync_monitor = Some(listener_id);
                    }
                    ca_frame.set_local(0, JavaValue::Object(Some(listener_id)));
                    ca_frame.set_local(1, JavaValue::Object(Some(cmd_id)));
                    ca_frame.set_local(2, JavaValue::Object(Some(displayable)));
                    self.scheduler
                        .spawn(UI_DISPATCHER_THREAD, ca_frame, None);
                    self.context.input_affected_game_state = true;
                    return true;
                }
            }
        }
        false
    }

    pub fn render_list(&mut self, disp_id: ObjectId) {
        let list = match self.context.lists.get(&disp_id) {
            Some(l) => l.clone(),
            None => return,
        };
        let w = self.context.screen_width as i32;
        let h = self.context.screen_height as i32;
        if w <= 0 || h <= 0 {
            return;
        }

        // Dark background 0xFF1E293B
        for px in self.context.framebuffer.iter_mut() {
            *px = 0xFF1E293B;
        }

        let title_h = 24i32;
        let orig_color = self.context.graphics.current_color;
        self.context.graphics.current_color = 0xFF0F172A;
        self.context
            .graphics
            .fill_rect(&mut self.context.framebuffer, 0, 0, w, title_h);

        self.context.graphics.current_color = 0xFFFFFFFF;
        let title_str = if list.title.is_empty() {
            "Select"
        } else {
            &list.title
        };
        self.context
            .graphics
            .draw_string(&mut self.context.framebuffer, title_str, 8, 4, 0);

        self.context.graphics.current_color = 0xFF334155;
        self.context.graphics.draw_line(
            &mut self.context.framebuffer,
            0,
            title_h - 1,
            w,
            title_h - 1,
        );

        let item_h = 24i32;
        let start_y = title_h + 4;
        let sb_h = self.context.softkey_bar_height() as i32;
        let visible_items = ((h - title_h - sb_h) / item_h).max(1);

        let scroll_top = if list.selected_index >= visible_items {
            list.selected_index - visible_items + 1
        } else {
            0
        };

        for i in 0..visible_items {
            let item_idx = (scroll_top + i) as usize;
            if item_idx >= list.elements.len() {
                break;
            }
            let item = &list.elements[item_idx];
            let item_y = start_y + i * item_h;
            let is_sel = item_idx as i32 == list.selected_index;

            if is_sel {
                self.context.graphics.current_color = 0xFF2563EB;
                self.context.graphics.fill_round_rect(
                    &mut self.context.framebuffer,
                    4,
                    item_y,
                    w - 8,
                    item_h - 2,
                    4,
                    4,
                );
                self.context.graphics.current_color = 0xFFFFFFFF;
            } else {
                self.context.graphics.current_color = 0xFFE2E8F0;
            }

            let prefix = match list.list_type {
                1 => {
                    if item.selected {
                        "(*) "
                    } else {
                        "( ) "
                    }
                }
                2 => {
                    if item.selected {
                        "[X] "
                    } else {
                        "[ ] "
                    }
                }
                _ => {
                    if is_sel {
                        "> "
                    } else {
                        "  "
                    }
                }
            };
            let label = format!("{}{}", prefix, item.string_part);
            self.context.graphics.draw_string(
                &mut self.context.framebuffer,
                &label,
                10,
                item_y + 4,
                0,
            );
        }

        self.context.graphics.current_color = orig_color;
        self.context.screen_dirty = true;
    }

    pub fn render_text_box(&mut self, disp_id: ObjectId) {
        let tb = match self.context.text_boxes.get(&disp_id) {
            Some(t) => t.clone(),
            None => return,
        };
        let w = self.context.screen_width as i32;
        let h = self.context.screen_height as i32;
        if w <= 0 || h <= 0 {
            return;
        }

        for px in self.context.framebuffer.iter_mut() {
            *px = 0xFF1E293B;
        }

        let title_h = 24i32;
        let orig_color = self.context.graphics.current_color;
        self.context.graphics.current_color = 0xFF0F172A;
        self.context
            .graphics
            .fill_rect(&mut self.context.framebuffer, 0, 0, w, title_h);

        self.context.graphics.current_color = 0xFFFFFFFF;
        let title_str = if tb.title.is_empty() {
            "Edit"
        } else {
            &tb.title
        };
        self.context
            .graphics
            .draw_string(&mut self.context.framebuffer, title_str, 8, 4, 0);

        self.context.graphics.current_color = 0xFF334155;
        self.context.graphics.draw_line(
            &mut self.context.framebuffer,
            0,
            title_h - 1,
            w,
            title_h - 1,
        );

        let box_y = title_h + 8;
        let box_h = (h - box_y - 28).max(40);
        self.context.graphics.current_color = 0xFF0F172A;
        self.context.graphics.fill_round_rect(
            &mut self.context.framebuffer,
            8,
            box_y,
            w - 16,
            box_h,
            6,
            6,
        );
        self.context.graphics.current_color = 0xFF475569;
        self.context.graphics.draw_round_rect(
            &mut self.context.framebuffer,
            8,
            box_y,
            w - 16,
            box_h,
            6,
            6,
        );

        self.context.graphics.current_color = 0xFFFFFFFF;
        let display_text = if tb.text.is_empty() {
            "|"
        } else {
            &tb.text
        };
        self.context.graphics.draw_string(
            &mut self.context.framebuffer,
            display_text,
            14,
            box_y + 8,
            0,
        );

        self.context.graphics.current_color = orig_color;
        self.context.screen_dirty = true;
    }

    pub fn render_form(&mut self, disp_id: ObjectId) {
        let form = match self.context.forms.get(&disp_id) {
            Some(f) => f.clone(),
            None => return,
        };
        let w = self.context.screen_width as i32;
        let h = self.context.screen_height as i32;
        if w <= 0 || h <= 0 {
            return;
        }

        // Dark background 0xFF1E293B
        for px in self.context.framebuffer.iter_mut() {
            *px = 0xFF1E293B;
        }

        let title_h = 24i32;
        self.context.graphics.current_color = 0xFF0F172A;
        self.context
            .graphics
            .fill_rect(&mut self.context.framebuffer, 0, 0, w, title_h);

        self.context.graphics.current_color = 0xFFFFFFFF;
        let title_str = if form.title.is_empty() {
            "Form"
        } else {
            &form.title
        };
        self.context
            .graphics
            .draw_string(&mut self.context.framebuffer, title_str, 8, 4, 0);

        self.context.graphics.current_color = 0xFF334155;
        self.context.graphics.draw_line(
            &mut self.context.framebuffer,
            0,
            title_h - 1,
            w,
            title_h - 1,
        );

        let mut cur_y = title_h + 8;
        for &item_id in &form.items {
            if cur_y >= h - 28 {
                break;
            }
            if let Some(si) = self.context.string_items.get(&item_id).cloned() {
                if let Some(ref label) = si.label {
                    self.context.graphics.current_color = 0xFF38BDF8; // cyan accent
                    self.context
                        .graphics
                        .draw_string(&mut self.context.framebuffer, label, 8, cur_y, 0);
                    cur_y += 16;
                }
                if let Some(ref text) = si.text {
                    self.context.graphics.current_color = 0xFFE2E8F0; // light gray
                    self.context
                        .graphics
                        .draw_string(&mut self.context.framebuffer, text, 8, cur_y, 0);
                    cur_y += 18;
                }
                cur_y += 4;
            } else if let Some(tf) = self.context.text_boxes.get(&item_id).cloned() {
                if !tf.title.is_empty() {
                    self.context.graphics.current_color = 0xFF38BDF8;
                    self.context.graphics.draw_string(
                        &mut self.context.framebuffer,
                        &tf.title,
                        8,
                        cur_y,
                        0,
                    );
                    cur_y += 14;
                }
                self.context.graphics.current_color = 0xFF0F172A;
                self.context.graphics.fill_round_rect(
                    &mut self.context.framebuffer,
                    8,
                    cur_y,
                    w - 16,
                    20,
                    4,
                    4,
                );
                self.context.graphics.current_color = 0xFF475569;
                self.context.graphics.draw_round_rect(
                    &mut self.context.framebuffer,
                    8,
                    cur_y,
                    w - 16,
                    20,
                    4,
                    4,
                );
                self.context.graphics.current_color = 0xFFFFFFFF;
                self.context.graphics.draw_string(
                    &mut self.context.framebuffer,
                    &tf.text,
                    12,
                    cur_y + 4,
                    0,
                );
                cur_y += 26;
            } else if let Some(cg) = self.context.lists.get(&item_id).cloned() {
                if !cg.title.is_empty() {
                    self.context.graphics.current_color = 0xFF38BDF8;
                    self.context.graphics.draw_string(
                        &mut self.context.framebuffer,
                        &cg.title,
                        8,
                        cur_y,
                        0,
                    );
                    cur_y += 14;
                }
                for (idx, elem) in cg.elements.iter().enumerate() {
                    if cur_y >= h - 28 {
                        break;
                    }
                    let is_sel = idx as i32 == cg.selected_index || elem.selected;
                    let prefix = if cg.list_type == 2 {
                        if elem.selected { "[X] " } else { "[ ] " }
                    } else if is_sel {
                        "(*) "
                    } else {
                        "( ) "
                    };
                    let line = format!("{}{}", prefix, elem.string_part);
                    self.context.graphics.current_color = if is_sel {
                        0xFFFFFFFF
                    } else {
                        0xFFCBD5E1
                    };
                    self.context.graphics.draw_string(
                        &mut self.context.framebuffer,
                        &line,
                        12,
                        cur_y,
                        0,
                    );
                    cur_y += 16;
                }
                cur_y += 4;
            } else if let Some(ObjectData::Instance(inst)) = self.heap.get(item_id).cloned() {
                if inst.class_name == "javax/microedition/lcdui/Gauge"
                    || self
                        .class_loader
                        .is_instance_of(&inst.class_name, "javax/microedition/lcdui/Gauge")
                {
                    let label_str = inst
                        .fields
                        .get("label")
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| self.heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let val = inst
                        .fields
                        .get("value")
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0);
                    let max_val = inst
                        .fields
                        .get("maxValue")
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(100)
                        .max(1);
                    if !label_str.is_empty() {
                        self.context.graphics.current_color = 0xFF38BDF8;
                        self.context.graphics.draw_string(
                            &mut self.context.framebuffer,
                            &label_str,
                            8,
                            cur_y,
                            0,
                        );
                        cur_y += 14;
                    }
                    let bar_w = (w - 16).max(20);
                    let fill_w = ((bar_w as i64 * val.min(max_val) as i64) / max_val as i64) as i32;
                    self.context.graphics.current_color = 0xFF0F172A;
                    self.context
                        .graphics
                        .fill_rect(&mut self.context.framebuffer, 8, cur_y, bar_w, 12);
                    if fill_w > 0 {
                        self.context.graphics.current_color = 0xFF38BDF8;
                        self.context.graphics.fill_rect(
                            &mut self.context.framebuffer,
                            8,
                            cur_y,
                            fill_w,
                            12,
                        );
                    }
                    self.context.graphics.current_color = 0xFF475569;
                    self.context
                        .graphics
                        .draw_rect(&mut self.context.framebuffer, 8, cur_y, bar_w, 12);
                    cur_y += 18;
                } else if inst.class_name == "javax/microedition/lcdui/ImageItem"
                    || self
                        .class_loader
                        .is_instance_of(&inst.class_name, "javax/microedition/lcdui/ImageItem")
                {
                    if let Some(img_id) = inst
                        .fields
                        .get("image")
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                    {
                        if let Some(img) = self.context.images.get(&img_id).cloned() {
                            self.context.graphics.draw_image(
                                &mut self.context.framebuffer,
                                &img,
                                8,
                                cur_y,
                                0,
                            );
                            cur_y += img.height + 6;
                        }
                    }
                }
            }
        }

        self.context.screen_dirty = true;
    }

    pub fn render_alert(&mut self, disp_id: ObjectId) {
        let w = self.context.screen_width as i32;
        let h = self.context.screen_height as i32;
        if w <= 0 || h <= 0 {
            return;
        }
        let title = self
            .heap
            .get_field(disp_id, "title")
            .as_object()
            .ok()
            .flatten()
            .and_then(|sid| self.heap.get_string_utf8(sid))
            .unwrap_or_else(|| "Alert".to_string());
        let text = self
            .heap
            .get_field(disp_id, "text")
            .as_object()
            .ok()
            .flatten()
            .and_then(|sid| self.heap.get_string_utf8(sid))
            .unwrap_or_default();

        for px in self.context.framebuffer.iter_mut() {
            *px = 0xFF1E293B;
        }
        let orig_color = self.context.graphics.current_color;
        self.context.graphics.current_color = 0xFF0F172A;
        self.context
            .graphics
            .fill_rect(&mut self.context.framebuffer, 0, 0, w, 24);
        self.context.graphics.current_color = 0xFFFACC15;
        self.context
            .graphics
            .draw_string(&mut self.context.framebuffer, &title, 8, 4, 0);

        let mut cur_y = 36;
        if let Some(img_id) = self
            .heap
            .get_field(disp_id, "image")
            .as_object()
            .ok()
            .flatten()
        {
            if let Some(img) = self.context.images.get(&img_id).cloned() {
                self.context.graphics.draw_image(
                    &mut self.context.framebuffer,
                    &img,
                    (w - img.width).max(8) / 2,
                    cur_y,
                    0,
                );
                cur_y += img.height + 10;
            }
        }
        self.context.graphics.current_color = 0xFFFFFFFF;
        if !text.is_empty() {
            let max_chars = ((w - 16) / 8).max(8) as usize;
            let mut line = String::new();
            for ch in text.chars() {
                if ch == '\n' || line.chars().count() >= max_chars {
                    self.context.graphics.draw_string(
                        &mut self.context.framebuffer,
                        &line,
                        8,
                        cur_y,
                        0,
                    );
                    cur_y += 14;
                    line.clear();
                    if ch != '\n' {
                        line.push(ch);
                    }
                } else {
                    line.push(ch);
                }
            }
            if !line.is_empty() {
                self.context
                    .graphics
                    .draw_string(&mut self.context.framebuffer, &line, 8, cur_y, 0);
            }
        }
        self.context.graphics.current_color = orig_color;
        self.context.screen_dirty = true;
    }

    pub fn key_event(&mut self, key_code: i32, pressed: bool) {
        self.context.input_delivered_count += 1;
        self.context.last_input_event = Some(format!(
            "key={} ({}) at t={:.1}ms",
            key_code,
            if pressed { "press" } else { "release" },
            self.scheduler.current_time_ms
        ));
        self.context.set_key(key_code, pressed);
        let now = self.scheduler.current_time_ms;
        if pressed {
            self.input.press(key_code, now);
        } else {
            self.input.release(key_code, now);
        }
        self.dispatch_ui();
    }

    pub fn pointer_event(&mut self, action_code: i32, x: i32, y: i32) {
        let action = crate::ui::PointerAction::from_code(action_code);
        let clamped_x = x.clamp(0, (self.context.screen_width as i32).saturating_sub(1));
        let clamped_y = y.clamp(0, (self.context.screen_height as i32).saturating_sub(1));
        self.context.input_delivered_count += 1;
        self.context.last_input_event = Some(format!(
            "pointer=({},{}) ({:?}) at t={:.1}ms",
            clamped_x, clamped_y, action, self.scheduler.current_time_ms
        ));
        if let Some(disp_id) = self.context.current_displayable {
            self.context
                .ui_queue
                .post_pointer(action, clamped_x, clamped_y, disp_id);
        }
        self.dispatch_ui();
    }

    pub fn clear_audio(&mut self) {
        self.context.audio.clear();
        self.context.audio_sample_remainder = 0.0;
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sr = if sample_rate == 0 {
            44100
        } else {
            sample_rate.clamp(8000, 192000)
        };
        self.context.audio.set_sample_rate(sr);
        for player in self.context.players.values_mut() {
            player.sample_rate = sr;
            if let Some(ref mut synth) = player.midi_synth {
                synth.sample_rate = sr;
            }
        }
    }

    /// Strictly serialized UI event dispatcher according to MIDP specification.
    /// Only one UI event thread executes at a time; all paint(), callSerially(),
    /// keyPressed(), keyReleased(), showNotify(), and hideNotify() handlers run
    /// sequentially on this dispatch loop.
    pub fn dispatch_ui(&mut self) {
        // Enqueue newly arrived key events if a Displayable is active
        while let Some(event) = self.input.next_event() {
            self.context
                .set_key(event.key, event.action != crate::input::KeyAction::Released);
            if let Some(disp_id) = self.context.current_displayable {
                self.context
                    .ui_queue
                    .post_key(event.key, event.action, disp_id);
            }
        }

        // If a UI event handler is currently active, wait for it to finish
        if self
            .scheduler
            .threads
            .iter()
            .any(|t| t.name == UI_DISPATCHER_THREAD && !matches!(t.state, ThreadState::Terminated))
        {
            return;
        }

        // Pop next event from FIFO queue
        while let Some(event) = self.context.ui_queue.pop_next() {
            match event {
                UiEvent::CallSerially(r_id) => {
                    if self.context.call_serially_executed_this_tick.contains(&r_id) {
                        self.context.deferred_call_serially.push(r_id);
                        continue;
                    }
                    if let Some(ObjectData::Instance(inst)) = self.heap.get(r_id) {
                        let r_cls = inst.class_name.clone();
                        if let Some(run_m) = self.class_loader.find_method(&r_cls, "run", "()V") {
                            self.context.call_serially_executed_this_tick.insert(r_id);
                            let mut run_frame = Frame::new(
                                r_cls,
                                "run".to_string(),
                                "()V".to_string(),
                                Arc::clone(&run_m.instructions),
                                run_m.max_locals,
                                run_m.max_stack,
                                run_m.exception_table.clone(),
                                Arc::clone(&run_m.pc_map),
                            )
                            .with_method_id(run_m.method_id);
                            if run_m.is_synchronized() {
                                run_frame.sync_monitor = Some(r_id);
                            }
                            run_frame.set_local(0, JavaValue::Object(Some(r_id)));
                            self.scheduler
                                .spawn(UI_DISPATCHER_THREAD, run_frame, None);
                            return;
                        }
                    }
                }
                UiEvent::Paint(disp_id) => {
                    // Prevent concurrent re-entrant paint dispatch across threads
                    if self
                        .scheduler
                        .threads
                        .iter()
                        .any(|t| t.call_stack.iter().any(|f| f.method_name == "paint"))
                    {
                        self.context.ui_queue.coalesced += 1;
                        self.context.ui_queue.coalesced_repaints += 1;
                        return;
                    }
                    // Throttle asynchronous repaints to max_repaints_per_tick per display tick
                    if self.context.repaints_this_tick >= self.max_repaints_per_tick {
                        self.context.ui_queue.defer_paint(disp_id);
                        return;
                    }
                    if let Some(ObjectData::Instance(inst)) = self.heap.get(disp_id) {
                        let cls = inst.class_name.clone();
                        if let Some(paint_m) = self.class_loader.find_method(
                            &cls,
                            "paint",
                            "(Ljavax/microedition/lcdui/Graphics;)V",
                        ) {
                            let g_id = self
                                .heap
                                .alloc_instance("javax/microedition/lcdui/Graphics");
                            self.context.get_or_create_graphics(
                                g_id,
                                crate::bridge::context::GraphicsTarget::Display,
                            );
                            let mut paint_frame = Frame::new(
                                cls,
                                "paint".to_string(),
                                "(Ljavax/microedition/lcdui/Graphics;)V".to_string(),
                                Arc::clone(&paint_m.instructions),
                                paint_m.max_locals,
                                paint_m.max_stack,
                                paint_m.exception_table.clone(),
                                Arc::clone(&paint_m.pc_map),
                            )
                            .with_method_id(paint_m.method_id);
                            if paint_m.is_synchronized() {
                                paint_frame.sync_monitor = Some(disp_id);
                            }
                            paint_frame.set_local(0, JavaValue::Object(Some(disp_id)));
                            paint_frame.set_local(1, JavaValue::Object(Some(g_id)));
                            self.context.paint_calls_count += 1;
                            self.context.repaints_this_tick += 1;
                            self.scheduler
                                .spawn(UI_DISPATCHER_THREAD, paint_frame, None);
                            return;
                        }
                    }
                }
                UiEvent::Key {
                    key,
                    action,
                    displayable,
                } => {
                    self.context
                        .set_key(key, action != crate::input::KeyAction::Released);

                    // MIDP 2.0 Command action dispatch for Soft1 (-6, -21) and Soft2 (-7, -22)
                    if (key == -6 || key == -7 || key == -21 || key == -22)
                        && action == crate::input::KeyAction::Pressed
                    {
                        let (soft1, soft2) =
                            self.context.get_soft_commands(displayable, &self.heap);
                        let target_cmd = if key == -6 || key == -21 { soft1 } else { soft2 };
                        if let Some(cmd_id) = target_cmd {
                            if self.dispatch_command(displayable, cmd_id) {
                                return;
                            }
                        }
                    }

                    // Keypad handling for active List / TextBox
                    if action == crate::input::KeyAction::Pressed {
                        if let Some(list) = self.context.lists.get_mut(&displayable) {
                            if key == -1 {
                                // UP
                                list.selected_index = (list.selected_index - 1).max(0);
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                                return;
                            } else if key == -2 {
                                // DOWN
                                list.selected_index = (list.selected_index + 1)
                                    .min((list.elements.len() as i32 - 1).max(0));
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                                return;
                            } else if key == -5 || key == 53 {
                                // FIRE or 5
                                self.context.input_affected_game_state = true;
                                let idx = list.selected_index as usize;
                                if list.list_type == 3 {
                                    // IMPLICIT: dispatch select_command or List.SELECT_COMMAND
                                    let select_cmd = list.select_command.unwrap_or_else(|| {
                                        let c = self
                                            .heap
                                            .alloc_instance("javax/microedition/lcdui/Command");
                                        let label_id = self.heap.alloc_string("Select");
                                        self.heap.set_field(
                                            c,
                                            "label",
                                            JavaValue::Object(Some(label_id)),
                                        );
                                        self.heap.set_field(c, "commandType", JavaValue::Int(1));
                                        self.heap.set_field(c, "priority", JavaValue::Int(0));
                                        c
                                    });
                                    if self.dispatch_command(displayable, select_cmd) {
                                        return;
                                    }
                                } else if list.list_type == 2 {
                                    // MULTIPLE
                                    if idx < list.elements.len() {
                                        list.elements[idx].selected = !list.elements[idx].selected;
                                        self.context.screen_dirty = true;
                                        return;
                                    }
                                } else if list.list_type == 1 {
                                    // EXCLUSIVE
                                    for (i, elem) in list.elements.iter_mut().enumerate() {
                                        elem.selected = i == idx;
                                    }
                                    self.context.screen_dirty = true;
                                    return;
                                }
                            }
                        } else if let Some(tb) = self.context.text_boxes.get_mut(&displayable) {
                            let max_len = tb.max_size.max(256) as usize;
                            if key == -8 || key == 8 || key == 127 {
                                // CLEAR / Backspace
                                tb.text.pop();
                                tb.caret_position = tb.text.len() as i32;
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                                return;
                            } else if (32..=126).contains(&key) && tb.text.chars().count() < max_len
                            {
                                tb.text.push((key as u8) as char);
                                tb.caret_position = tb.text.len() as i32;
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                                return;
                            }
                        } else {
                            // Dismiss Alert to next_displayable on FIRE / Softkey press
                            let is_alert = self
                                .heap
                                .get(displayable)
                                .and_then(|o| match o {
                                    ObjectData::Instance(i) => Some(
                                        i.class_name == "javax/microedition/lcdui/Alert"
                                            || self.class_loader.is_instance_of(
                                                &i.class_name,
                                                "javax/microedition/lcdui/Alert",
                                            ),
                                    ),
                                    _ => None,
                                })
                                .unwrap_or(false);
                            if is_alert && matches!(key, -5 | -6 | -7 | -21 | -22 | 53) {
                                if let Some(next_disp) = self
                                    .heap
                                    .get_field(displayable, "__next_displayable")
                                    .as_object()
                                    .ok()
                                    .flatten()
                                {
                                    self.context.current_displayable = Some(next_disp);
                                    if let Some(wb) = self.context.whitebox.as_mut() {
                                        wb.clear_frame_texts();
                                    }
                                    self.context
                                        .ui_queue
                                        .canvas_changed(Some(displayable), Some(next_disp));
                                    self.context.request_repaint(next_disp);
                                    self.context.screen_dirty = true;
                                    self.context.input_affected_game_state = true;
                                    return;
                                }
                            }
                        }
                    }

                    let is_suppressed = self
                        .context
                        .game_canvas_suppress_keys
                        .get(&displayable)
                        .copied()
                        .unwrap_or(self.context.suppress_key_events);

                    // MIDP 2.0: suppressKeyEvents only suppresses keys mapped to game actions.
                    // Device softkeys (-6, -7, -21, -22) and unmapped keys still dispatch.
                    let is_softkey = matches!(key, -6 | -7 | -21 | -22);
                    let is_game_key = !is_softkey && Self::key_to_game_action(key) != 0;
                    let should_suppress = is_suppressed && is_game_key;

                    if !should_suppress {
                        if let Some(ObjectData::Instance(inst)) = self.heap.get(displayable) {
                            let cls = inst.class_name.clone();
                            let method_name = action.method_name();
                            if let Some(key_m) =
                                self.class_loader.find_method(&cls, method_name, "(I)V")
                            {
                                let mut key_frame = Frame::new(
                                    cls.clone(),
                                    method_name.to_string(),
                                    "(I)V".to_string(),
                                    Arc::clone(&key_m.instructions),
                                    key_m.max_locals,
                                    key_m.max_stack,
                                    key_m.exception_table.clone(),
                                    Arc::clone(&key_m.pc_map),
                                )
                                .with_method_id(key_m.method_id);
                                if key_m.is_synchronized() {
                                    key_frame.sync_monitor = Some(displayable);
                                }
                                key_frame.set_local(0, JavaValue::Object(Some(displayable)));
                                key_frame.set_local(1, JavaValue::Int(key));
                                self.scheduler.spawn(
                                    UI_DISPATCHER_THREAD,
                                    key_frame,
                                    None,
                                );
                                self.context.input_affected_game_state = true;
                                return;
                            }
                        }
                    }
                }
                UiEvent::Pointer {
                    action,
                    x,
                    y,
                    displayable,
                } => {
                    // 1. Check softkey bar hit-test on Press for non-fullscreen displayables
                    if action == crate::ui::PointerAction::Pressed {
                        let sh = self.context.screen_height as i32;
                        let sw = self.context.screen_width as i32;
                        if y >= sh.saturating_sub(22) {
                            let (soft1, soft2) =
                                self.context.get_soft_commands(displayable, &self.heap);
                            let target_cmd = if x < sw / 2 { soft1 } else { soft2 };
                            if let Some(cmd_id) = target_cmd {
                                if self.dispatch_command(displayable, cmd_id) {
                                    self.context.input_affected_game_state = true;
                                    return;
                                }
                            }
                        }
                        // 2. Touch item selection on LCDUI List
                        if let Some(list) = self.context.lists.get_mut(&displayable) {
                            if y >= 26 && !list.elements.is_empty() {
                                let row = ((y - 26) / 18).clamp(0, list.elements.len() as i32 - 1);
                                list.selected_index = row;
                                self.context.screen_dirty = true;
                                self.context.input_affected_game_state = true;
                            }
                        }
                    }

                    // 3. Dispatch pointerPressed/pointerReleased/pointerDragged(int x, int y) to Canvas
                    if let Some(ObjectData::Instance(inst)) = self.heap.get(displayable) {
                        let cls = inst.class_name.clone();
                        let method_name = action.method_name();
                        if let Some(ptr_m) =
                            self.class_loader.find_method(&cls, method_name, "(II)V")
                        {
                            let mut ptr_frame = Frame::new(
                                cls,
                                method_name.to_string(),
                                "(II)V".to_string(),
                                Arc::clone(&ptr_m.instructions),
                                ptr_m.max_locals,
                                ptr_m.max_stack,
                                ptr_m.exception_table.clone(),
                                Arc::clone(&ptr_m.pc_map),
                            )
                            .with_method_id(ptr_m.method_id);
                            if ptr_m.is_synchronized() {
                                ptr_frame.sync_monitor = Some(displayable);
                            }
                            ptr_frame.set_local(0, JavaValue::Object(Some(displayable)));
                            ptr_frame.set_local(1, JavaValue::Int(x));
                            ptr_frame.set_local(2, JavaValue::Int(y));
                            self.scheduler
                                .spawn(UI_DISPATCHER_THREAD, ptr_frame, None);
                            self.context.input_affected_game_state = true;
                            return;
                        }
                    }
                }
                UiEvent::ShowNotify(disp_id) => {
                    if let Some(ObjectData::Instance(inst)) = self.heap.get(disp_id) {
                        let cls = inst.class_name.clone();
                        if let Some(show_m) =
                            self.class_loader.find_method(&cls, "showNotify", "()V")
                        {
                            let mut show_frame = Frame::new(
                                cls,
                                "showNotify".to_string(),
                                "()V".to_string(),
                                Arc::clone(&show_m.instructions),
                                show_m.max_locals,
                                show_m.max_stack,
                                show_m.exception_table.clone(),
                                Arc::clone(&show_m.pc_map),
                            )
                            .with_method_id(show_m.method_id);
                            if show_m.is_synchronized() {
                                show_frame.sync_monitor = Some(disp_id);
                            }
                            show_frame.set_local(0, JavaValue::Object(Some(disp_id)));
                            self.scheduler
                                .spawn(UI_DISPATCHER_THREAD, show_frame, None);
                            return;
                        }
                    }
                }
                UiEvent::HideNotify(disp_id) => {
                    if let Some(ObjectData::Instance(inst)) = self.heap.get(disp_id) {
                        let cls = inst.class_name.clone();
                        if let Some(hide_m) =
                            self.class_loader.find_method(&cls, "hideNotify", "()V")
                        {
                            let mut hide_frame = Frame::new(
                                cls,
                                "hideNotify".to_string(),
                                "()V".to_string(),
                                Arc::clone(&hide_m.instructions),
                                hide_m.max_locals,
                                hide_m.max_stack,
                                hide_m.exception_table.clone(),
                                Arc::clone(&hide_m.pc_map),
                            )
                            .with_method_id(hide_m.method_id);
                            if hide_m.is_synchronized() {
                                hide_frame.sync_monitor = Some(disp_id);
                            }
                            hide_frame.set_local(0, JavaValue::Object(Some(disp_id)));
                            self.scheduler
                                .spawn(UI_DISPATCHER_THREAD, hide_frame, None);
                            return;
                        }
                    }
                }
            }
        }
    }

    pub fn framebuffer_ptr(&self) -> *const u8 {
        self.context.framebuffer.as_ptr() as *const u8
    }

    pub fn framebuffer_len(&self) -> usize {
        self.context.framebuffer.len() * 4
    }

    pub fn read_audio_samples(&mut self, dest: &mut [f32]) -> usize {
        self.context.audio.read_samples(dest)
    }

    pub fn export_rms(&self) -> Vec<u8> {
        self.context.rms.serialize()
    }

    pub fn import_rms(&mut self, data: &[u8]) -> Result<(), String> {
        self.context.rms.deserialize(data)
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
            static_fields: self.class_loader.static_fields.clone(),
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
            });
        }

        self.heap = state.heap;
        self.class_loader.static_fields = state.static_fields;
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

    pub fn key_to_game_action(key: i32) -> i32 {
        match key {
            -1 | 50 | 1 => 1,                 // UP (or KEY_NUM2 or Canvas.UP)
            -3 | 52 | 2 => 2,                 // LEFT (or KEY_NUM4 or Canvas.LEFT)
            -4 | 54 | 5 => 5,                 // RIGHT (or KEY_NUM6 or Canvas.RIGHT)
            -2 | 56 | 6 => 6,                 // DOWN (or KEY_NUM8 or Canvas.DOWN)
            -5 | 53 | 13 | 32 | 8 => 8,       // FIRE (or KEY_NUM5, Enter, Space or Canvas.FIRE)
            49 | -6 | -21 | 9 => 9,           // GAME_A / SOFT1 / Motorola -21
            51 | -7 | -22 | 10 => 10,         // GAME_B / SOFT2 / Motorola -22
            55 | 11 => 11,                    // GAME_C (KEY_NUM7)
            57 | 12 => 12,                    // GAME_D (KEY_NUM9)
            _ => 0,
        }
    }

    pub fn pause_app(&mut self) {
        if self.context.is_app_paused {
            return;
        }
        self.context.is_app_paused = true;
        if let Some(disp_id) = self.context.current_displayable {
            self.context.ui_queue.post_hide_notify(disp_id);
        }
        if let Some(midlet_id) = self.midlet_obj {
            if let Some(ObjectData::Instance(inst)) = self.heap.get(midlet_id) {
                let cls = inst.class_name.clone();
                if let Some(m) = self.class_loader.find_method(&cls, "pauseApp", "()V") {
                    let mut frame = Frame::new(
                        cls,
                        "pauseApp".to_string(),
                        "()V".to_string(),
                        Arc::clone(&m.instructions),
                        m.max_locals,
                        m.max_stack,
                        m.exception_table.clone(),
                        Arc::clone(&m.pc_map),
                    )
                    .with_method_id(m.method_id);
                    if m.is_synchronized() {
                        frame.sync_monitor = Some(midlet_id);
                    }
                    frame.set_local(0, JavaValue::Object(Some(midlet_id)));
                    self.scheduler.spawn("Lifecycle-pauseApp", frame, None);
                }
            }
        }
    }

    pub fn resume_app(&mut self) {
        if !self.context.is_app_paused {
            return;
        }
        self.context.is_app_paused = false;
        if let Some(disp_id) = self.context.current_displayable {
            self.context.ui_queue.post_show_notify(disp_id);
            self.context.request_repaint(disp_id);
        }
        if self.scheduler.threads.iter().any(|t| (t.name == "Lifecycle-startApp" || t.name == "main") && t.is_alive()) {
            return;
        }
        if let Some(midlet_id) = self.midlet_obj {
            if let Some(ObjectData::Instance(inst)) = self.heap.get(midlet_id) {
                let cls = inst.class_name.clone();
                if let Some(m) = self.class_loader.find_method(&cls, "startApp", "()V") {
                    let mut frame = Frame::new(
                        cls,
                        "startApp".to_string(),
                        "()V".to_string(),
                        Arc::clone(&m.instructions),
                        m.max_locals,
                        m.max_stack,
                        m.exception_table.clone(),
                        Arc::clone(&m.pc_map),
                    )
                    .with_method_id(m.method_id);
                    if m.is_synchronized() {
                        frame.sync_monitor = Some(midlet_id);
                    }
                    frame.set_local(0, JavaValue::Object(Some(midlet_id)));
                    self.scheduler.spawn("Lifecycle-startApp", frame, None);
                }
            }
        }
    }

    pub fn destroy_app(&mut self, unconditional: bool) {
        if let Some(midlet_id) = self.midlet_obj {
            if let Some(ObjectData::Instance(inst)) = self.heap.get(midlet_id) {
                let cls = inst.class_name.clone();
                if let Some(m) = self.class_loader.find_method(&cls, "destroyApp", "(Z)V") {
                    let mut frame = Frame::new(
                        cls,
                        "destroyApp".to_string(),
                        "(Z)V".to_string(),
                        Arc::clone(&m.instructions),
                        m.max_locals,
                        m.max_stack,
                        m.exception_table.clone(),
                        Arc::clone(&m.pc_map),
                    )
                    .with_method_id(m.method_id);
                    if m.is_synchronized() {
                        frame.sync_monitor = Some(midlet_id);
                    }
                    frame.set_local(0, JavaValue::Object(Some(midlet_id)));
                    frame.set_local(1, JavaValue::Int(if unconditional { 1 } else { 0 }));
                    self.scheduler.spawn("Lifecycle-destroyApp", frame, None);
                }
            }
        }
    }

    pub fn set_strict_mode(&mut self, strict: bool) {
        self.context.strict_mode = strict;
        self.scheduler.strict_mode = strict;
        for t in &mut self.scheduler.threads {
            t.strict_mode = strict;
        }
    }

    pub fn is_strict_mode(&self) -> bool {
        self.context.strict_mode
    }

    pub fn set_whitebox_enabled(&mut self, enabled: bool) {
        if enabled {
            if self.context.whitebox.is_none() {
                self.context.whitebox = Some(Box::new(crate::bridge::whitebox::WhiteBoxState::new()));
            }
        } else {
            self.context.whitebox = None;
        }
    }

    pub fn is_whitebox_enabled(&self) -> bool {
        self.context.whitebox.is_some()
    }

    pub fn coverage_edge_count(&self) -> usize {
        self.context
            .whitebox
            .as_ref()
            .map(|wb| wb.coverage.unique_edges())
            .unwrap_or(0)
    }

    pub fn coverage_hash(&self) -> u64 {
        self.context
            .whitebox
            .as_ref()
            .map(|wb| wb.coverage.coverage_hash())
            .unwrap_or(0)
    }

    pub fn coverage_bucket(&self) -> u64 {
        self.context
            .whitebox
            .as_ref()
            .map(|wb| wb.coverage.coverage_bucket())
            .unwrap_or(0)
    }

    pub fn coverage_native_count(&self) -> usize {
        self.context.apis_invoked.len()
    }

    pub fn reset_coverage(&mut self) {
        if let Some(wb) = self.context.whitebox.as_mut() {
            wb.coverage.reset();
        }
    }

    pub fn inspect_ui_snapshot(&self) -> crate::bridge::whitebox::UiSnapshot {
        use crate::bridge::whitebox::{CommandInfo, UiSnapshot};

        let Some(disp_id) = self.context.current_displayable else {
            return UiSnapshot {
                displayable_kind: "None".to_string(),
                ..UiSnapshot::default()
            };
        };

        let disp_class = match self.heap.get(disp_id) {
            Some(ObjectData::Instance(inst)) => Some(inst.class_name.clone()),
            _ => None,
        };

        let kind = if self.context.lists.contains_key(&disp_id) {
            "List"
        } else if self.context.forms.contains_key(&disp_id) {
            "Form"
        } else if self.context.text_boxes.contains_key(&disp_id) {
            "TextBox"
        } else if let Some(ref cls) = disp_class {
            if self
                .class_loader
                .is_instance_of(cls, "javax/microedition/lcdui/Alert")
            {
                "Alert"
            } else if self
                .class_loader
                .is_instance_of(cls, "com/nokia/mid/ui/FullCanvas")
            {
                "FullCanvas"
            } else if self
                .class_loader
                .is_instance_of(cls, "javax/microedition/lcdui/game/GameCanvas")
            {
                "GameCanvas"
            } else if self
                .class_loader
                .is_instance_of(cls, "javax/microedition/lcdui/Canvas")
            {
                "Canvas"
            } else {
                "Displayable"
            }
        } else {
            "Displayable"
        };

        let (soft1_id, soft2_id) = self.context.get_soft_commands(disp_id, &self.heap);
        let build_cmd = |cmd_id: ObjectId| -> CommandInfo {
            let label = self
                .heap
                .get_field(cmd_id, "label")
                .as_object()
                .ok()
                .flatten()
                .and_then(|sid| self.heap.get_string_utf8(sid))
                .unwrap_or_default();
            let long_label = self
                .heap
                .get_field(cmd_id, "longLabel")
                .as_object()
                .ok()
                .flatten()
                .and_then(|sid| self.heap.get_string_utf8(sid));
            let command_type = self.heap.get_field(cmd_id, "commandType").as_int().unwrap_or(1);
            let priority = self.heap.get_field(cmd_id, "priority").as_int().unwrap_or(1);
            let bound_softkey = if soft1_id == Some(cmd_id) {
                Some("SOFT1".to_string())
            } else if soft2_id == Some(cmd_id) {
                Some("SOFT2".to_string())
            } else {
                None
            };
            CommandInfo {
                object_id: cmd_id.0,
                label,
                long_label,
                command_type,
                command_type_name: CommandInfo::type_name_for(command_type).to_string(),
                priority,
                bound_softkey,
            }
        };

        let mut commands = Vec::new();
        let mut is_full_screen = kind == "FullCanvas";
        let mut has_command_listener = false;
        if let Some(dc) = self.context.displayable_commands.get(&disp_id) {
            is_full_screen = is_full_screen || dc.is_full_screen;
            has_command_listener = dc.listener.is_some();
            for &cid in &dc.commands {
                commands.push(build_cmd(cid));
            }
        }
        let soft1 = soft1_id.map(&build_cmd);
        let soft2 = soft2_id.map(&build_cmd);

        let mut title = self
            .heap
            .get_field(disp_id, "title")
            .as_object()
            .ok()
            .flatten()
            .and_then(|sid| self.heap.get_string_utf8(sid));
        let mut list_type = None;
        let mut list_items = Vec::new();
        let mut selected_index = None;
        let mut alert_text = None;
        let mut textbox_text = None;
        let mut form_items = Vec::new();

        if let Some(ls) = self.context.lists.get(&disp_id) {
            if title.is_none() && !ls.title.is_empty() {
                title = Some(ls.title.clone());
            }
            list_type = Some(ls.list_type);
            selected_index = Some(ls.selected_index);
            list_items = ls.elements.iter().map(|e| e.string_part.clone()).collect();
        }
        if let Some(tb) = self.context.text_boxes.get(&disp_id) {
            if title.is_none() && !tb.title.is_empty() {
                title = Some(tb.title.clone());
            }
            textbox_text = Some(tb.text.clone());
        }
        if let Some(fs) = self.context.forms.get(&disp_id) {
            if title.is_none() && !fs.title.is_empty() {
                title = Some(fs.title.clone());
            }
            for &item_id in &fs.items {
                if let Some(si) = self.context.string_items.get(&item_id) {
                    let lbl = si.label.as_deref().unwrap_or("");
                    let txt = si.text.as_deref().unwrap_or("");
                    form_items.push(format!("{}{}", lbl, txt));
                } else if let Some(tb) = self.context.text_boxes.get(&item_id) {
                    form_items.push(format!("{}: {}", tb.title, tb.text));
                }
            }
        }
        if kind == "Alert" {
            alert_text = self
                .heap
                .get_field(disp_id, "text")
                .as_object()
                .ok()
                .flatten()
                .and_then(|sid| self.heap.get_string_utf8(sid));
        }

        UiSnapshot {
            displayable_id: Some(disp_id.0),
            displayable_kind: kind.to_string(),
            displayable_class: disp_class,
            title,
            is_full_screen,
            has_command_listener,
            soft1,
            soft2,
            commands,
            list_type,
            list_items,
            selected_index,
            alert_text,
            textbox_text,
            form_items,
        }
    }

    pub fn whitebox_snapshot(&self) -> crate::bridge::whitebox::WhiteBoxSnapshot {
        use crate::bridge::whitebox::{ThreadSnapshot, WhiteBoxSnapshot};

        let threads = self
            .scheduler
            .threads
            .iter()
            .map(|t| {
                let top_frame = t.call_stack.last().map(|f| {
                    format!("{}.{}{} pc={}", f.class_name, f.method_name, f.descriptor, f.pc)
                });
                ThreadSnapshot {
                    id: t.id.0,
                    name: t.name.clone(),
                    state: format!("{:?}", t.state),
                    priority: t.priority,
                    instructions_executed: t.instructions_executed,
                    stack_depth: t.call_stack.len(),
                    top_frame,
                }
            })
            .collect();

        let ui = self.inspect_ui_snapshot();
        let heap_bytes = self.total_managed_bytes();

        if let Some(wb) = self.context.whitebox.as_ref() {
            WhiteBoxSnapshot {
                enabled: true,
                tick_count: self.context.tick_count,
                total_instructions: self.scheduler.total_instructions(),
                ui,
                frame_texts: wb.current_frame_texts().to_vec(),
                coverage_edges: wb.coverage.unique_edges(),
                coverage_hash: wb.coverage.coverage_hash(),
                unique_native_calls: self.context.apis_invoked.len(),
                unhandled_native_calls: self.context.unhandled_native_calls,
                recent_exceptions: wb.recent_exceptions.iter().cloned().collect(),
                recent_unhandled_apis: wb.recent_unhandled_apis(),
                threads,
                live_heap_objects: self.heap.live_objects(),
                heap_bytes,
            }
        } else {
            WhiteBoxSnapshot {
                enabled: false,
                tick_count: self.context.tick_count,
                total_instructions: self.scheduler.total_instructions(),
                ui,
                frame_texts: Vec::new(),
                coverage_edges: 0,
                coverage_hash: 0,
                unique_native_calls: self.context.apis_invoked.len(),
                unhandled_native_calls: self.context.unhandled_native_calls,
                recent_exceptions: Vec::new(),
                recent_unhandled_apis: Vec::new(),
                threads,
                live_heap_objects: self.heap.live_objects(),
                heap_bytes,
            }
        }
    }

    pub fn evaluate_observability(&self, wall_timeout: bool) -> crate::bridge::context::RuntimeObservabilityReport {
        self.evaluate_observability_for_scenario("AUTO", wall_timeout, true)
    }

    pub fn evaluate_observability_for_scenario(
        &self,
        scenario_type: &str,
        wall_timeout: bool,
        expected_checkpoints_met: bool,
    ) -> crate::bridge::context::RuntimeObservabilityReport {
        let midlet_initialized = self.midlet_obj.is_some() || self.context.current_displayable.is_some();
        let jar_parsed = self.context.jar.is_some() || !self.class_loader.classes.is_empty() || midlet_initialized;
        let has_live_thread = self.scheduler.threads.iter().any(|t| {
            matches!(t.state, ThreadState::Ready | ThreadState::Running | ThreadState::Sleeping { .. } | ThreadState::Waiting { .. })
        });
        let thread_running = (self.scheduler.threads.iter().any(|t| t.instructions_executed > 0)
            || self.scheduler.total_instructions() > 0)
            && has_live_thread;
        let thread_sleeping = self.scheduler.threads.iter().any(|t| matches!(t.state, ThreadState::Sleeping { .. }));
        let thread_terminated = self.scheduler.threads.iter().any(|t| matches!(t.state, ThreadState::Terminated));
        let framebuffer_published = self.context.fb_publishes_count > 0;
        let framebuffer_changed = self.context.framebuffer_changes_count > 0;
        let input_delivered = self.context.input_delivered_count > 0;
        let input_affected_game_state = self.context.input_affected_game_state;
        let audio_generated = self.context.audio.generated_samples > 0;

        // Accurate RMS criteria
        let rms_accessed = self.context.rms_accessed_ok;
        let rms_records_present = self.context.rms.stores.values().any(|s| !s.records.is_empty());
        let rms_round_trip_verified = self.context.rms_round_trip_verified;
        let rms_write_read_ok = (rms_accessed && rms_records_present) || rms_round_trip_verified;

        let host_crash = self.context.exception_telemetry.host_panics > 0;
        let fatal_guest_exception = self.context.exception_telemetry.fatal_guest_exception.is_some();
        let auto_heal_occurred = self.context.exception_telemetry.auto_healing_count > 0
            || !self.context.exception_telemetry.auto_healing_events.is_empty();
        let guest_exception = fatal_guest_exception
            || (self.context.exception_telemetry.last_uncaught.is_some() && !auto_heal_occurred);

        let active_threads = self.scheduler.active_thread_count();
        let deadlock_suspected = active_threads > 0 && self.scheduler.threads.iter().all(|t| {
            matches!(t.state, ThreadState::Blocked { .. } | ThreadState::Waiting { timeout_wake_ms: None, .. })
        });

        // Compute 9 orthogonal compatibility dimensions
        let load_success = jar_parsed && !host_crash;
        let lifecycle_success = load_success && midlet_initialized && !fatal_guest_exception;
        let has_visible_pixels = self.context.framebuffer.iter().any(|&p| (p & 0x00FFFFFF) != 0);
        let render_success = framebuffer_published && framebuffer_changed && has_visible_pixels;
        let input_delivery = input_delivered;
        let input_consumption = input_delivered && input_affected_game_state;
        let input_success = input_consumption;
        let gameplay_progress = input_consumption && expected_checkpoints_met && self.context.framebuffer_changes_count >= 1;
        let audio_success = audio_generated;
        let rms_success = rms_round_trip_verified || (rms_accessed && rms_records_present);
        let stability_success = has_live_thread && thread_running && !deadlock_suspected && !wall_timeout && !host_crash && !fatal_guest_exception;

        let sc_norm = scenario_type.to_ascii_uppercase();
        let compatibility_success = match sc_norm.as_str() {
            "INIT" => load_success && lifecycle_success && render_success && !auto_heal_occurred && !guest_exception,
            "INPUT_SMOKE" => load_success && lifecycle_success && render_success && input_consumption && !auto_heal_occurred && !guest_exception,
            "GAMEPLAY" => load_success && lifecycle_success && render_success && input_consumption && gameplay_progress && !auto_heal_occurred && !guest_exception,
            "LONGRUNNING" => load_success && lifecycle_success && render_success && stability_success && !auto_heal_occurred && !guest_exception,
            _ => {
                if input_delivered {
                    load_success && lifecycle_success && render_success && input_consumption && !auto_heal_occurred && !guest_exception
                } else {
                    load_success && lifecycle_success && render_success && !auto_heal_occurred && !guest_exception
                }
            }
        };

        let dimensions = crate::bridge::context::CompatibilityDimensionsReport {
            load_success,
            lifecycle_success,
            render_success,
            input_delivery,
            input_consumption,
            input_success,
            gameplay_progress,
            audio_success,
            rms_success,
            stability_success,
            compatibility_success,
        };

        let criteria = crate::bridge::context::RuntimeObservabilityCriteria {
            jar_parsed,
            midlet_initialized,
            thread_running,
            thread_sleeping,
            thread_terminated,
            framebuffer_published,
            framebuffer_changed,
            input_delivered,
            input_affected_game_state,
            audio_generated,
            rms_write_read_ok,
            rms_accessed,
            rms_records_present,
            rms_round_trip_verified,
            guest_exception,
            host_crash,
            auto_heal_occurred,
            wall_timeout,
            deadlock_suspected,
        };

        let mut blocker_summary = Vec::new();
        if host_crash {
            blocker_summary.push("Host crash / panic occurred during VM execution".to_string());
        }
        if fatal_guest_exception || guest_exception {
            if let Some(ref exc) = self.context.exception_telemetry.last_uncaught {
                blocker_summary.push(format!(
                    "Guest Java unhandled exception: {} in {}.{}{}:{}",
                    exc.exception_class, exc.class_name, exc.method_name, exc.descriptor, exc.pc
                ));
            } else {
                blocker_summary.push("Guest Java unhandled exception terminated thread".to_string());
            }
        }
        if auto_heal_occurred {
            blocker_summary.push(format!(
                "Auto-Healing intervened {} time(s) to suppress uncaught exceptions",
                self.context.exception_telemetry.auto_healing_count
            ));
        }
        if deadlock_suspected {
            blocker_summary.push("Suspected deadlock: all active threads are blocked or waiting indefinitely".to_string());
        }
        if wall_timeout {
            blocker_summary.push("Wall timeout reached".to_string());
        }

        // Scenario-aware verdict determination
        let verdict = if host_crash || fatal_guest_exception || deadlock_suspected {
            crate::bridge::context::TestVerdict::Fail
        } else if wall_timeout {
            crate::bridge::context::TestVerdict::Timeout
        } else if !load_success || !lifecycle_success {
            crate::bridge::context::TestVerdict::Fail
        } else if auto_heal_occurred || guest_exception {
            crate::bridge::context::TestVerdict::Degraded
        } else {
            match sc_norm.as_str() {
                "INIT" => {
                    if render_success {
                        crate::bridge::context::TestVerdict::Pass
                    } else if framebuffer_published || thread_running {
                        crate::bridge::context::TestVerdict::Partial
                    } else {
                        crate::bridge::context::TestVerdict::Fail
                    }
                }
                "INPUT_SMOKE" => {
                    if input_consumption && render_success {
                        crate::bridge::context::TestVerdict::Pass
                    } else if load_success && lifecycle_success {
                        crate::bridge::context::TestVerdict::Partial
                    } else {
                        crate::bridge::context::TestVerdict::Fail
                    }
                }
                "GAMEPLAY" => {
                    if input_success && gameplay_progress && render_success {
                        crate::bridge::context::TestVerdict::Pass
                    } else if load_success && lifecycle_success {
                        // Lifecycle passed, but gameplay reaction / checkpoints were NOT proven
                        crate::bridge::context::TestVerdict::Partial
                    } else {
                        crate::bridge::context::TestVerdict::Fail
                    }
                }
                "LONGRUNNING" => {
                    if stability_success && render_success && !deadlock_suspected {
                        crate::bridge::context::TestVerdict::Pass
                    } else if load_success && lifecycle_success {
                        crate::bridge::context::TestVerdict::Partial
                    } else {
                        crate::bridge::context::TestVerdict::Fail
                    }
                }
                _ => {
                    // AUTO mode:
                    if input_delivered && !input_affected_game_state {
                        // Crucial fix: input delivered without response must NEVER be PASS
                        crate::bridge::context::TestVerdict::Partial
                    } else if framebuffer_changed && thread_running && (!input_delivered || input_affected_game_state) {
                        crate::bridge::context::TestVerdict::Pass
                    } else if framebuffer_published || thread_running {
                        crate::bridge::context::TestVerdict::Partial
                    } else {
                        crate::bridge::context::TestVerdict::Fail
                    }
                }
            }
        };

        // Extract failure diagnostic metadata
        let active_displayable_class = self.context.current_displayable.and_then(|id| {
            if let Some(j2me_core::heap::object::ObjectData::Instance(inst)) = self.heap.get(id) {
                Some(inst.class_name.clone())
            } else {
                None
            }
        });

        let guest_call_stack = if let Some(ref exc) = self.context.exception_telemetry.last_uncaught {
            exc.stack_trace.clone()
        } else if let Some(main_t) = self.scheduler.threads.iter().find(|t| t.name == "main" || t.name == "UI-Dispatcher") {
            main_t.call_stack.iter().map(|f| format!("{}.{}{}:{}", f.class_name, f.method_name, f.descriptor, f.pc)).collect()
        } else {
            Vec::new()
        };

        crate::bridge::context::RuntimeObservabilityReport {
            verdict,
            strict_mode: self.context.strict_mode,
            criteria,
            dimensions,
            instructions_executed: self.scheduler.total_instructions(),
            fb_publishes_count: self.context.fb_publishes_count,
            fb_changes_count: self.context.framebuffer_changes_count,
            input_events_count: self.context.input_delivered_count,
            swallowed_exceptions_count: self.context.exception_telemetry.critical_exceptions_caught as usize,
            unique_swallowed_classes: self.context.exception_telemetry.caught_exception_classes.clone(),
            auto_healing_events: self.context.exception_telemetry.auto_healing_events.clone(),
            last_uncaught_exception: self.context.exception_telemetry.last_uncaught.clone(),
            host_crash_error: None,
            blocker_summary,
            last_input_event: self.context.last_input_event.clone(),
            last_native_call: self.context.last_native_call.clone(),
            active_displayable_class,
            guest_call_stack,
        }
    }
}

#[cfg(test)]
mod phase_verification_tests {
    use super::*;
    use crate::bridge::native_bridge::NativeBridge;
    use crate::m3d::{MascotUtil3D, Mat4, SoftwareRenderer3D, Vertex3D};
    use crate::media::wav::WavDecoder;
    use crate::midp::lcdui::image::Image;
    use j2me_core::heap::value::JavaValue;

    #[test]
    fn test_savestate_roundtrip_preserves_heap_fb_and_rms() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        let str_id = emu.heap.alloc_string("SaveStateMarker");
        emu.class_loader
            .static_fields
            .entry("TestClass".to_string())
            .or_default()
            .insert("marker".to_string(), JavaValue::Object(Some(str_id)));
        emu.context.framebuffer[42] = 0xFF123456;
        if let Ok(store) = emu.context.rms.open("test_rms", true) {
            store.add_record(&[1, 2, 3, 4]);
        }

        let snapshot = emu.export_savestate();
        assert!(snapshot.starts_with(b"J2SS"));

        let mut emu2 = J2meEmulator::new(128, 128, 44100);
        assert!(emu2.import_savestate(&snapshot).is_ok());
        assert_eq!(emu2.context.screen_width, 240);
        assert_eq!(emu2.context.screen_height, 320);
        assert_eq!(emu2.context.framebuffer[42], 0xFF123456);
        let store2 = emu2
            .context
            .rms
            .stores
            .get("test_rms")
            .expect("RMS restored");
        assert_eq!(store2.get_record(1).unwrap(), &[1, 2, 3, 4]);
        let restored_ref = emu2
            .class_loader
            .static_fields
            .get("TestClass")
            .and_then(|m| m.get("marker"))
            .and_then(|v| v.as_object().ok())
            .flatten()
            .expect("Static field reference restored");
        assert_eq!(
            emu2.heap.get_string_utf8(restored_ref).as_deref(),
            Some("SaveStateMarker")
        );
    }

    #[test]
    fn test_sprite_pixel_level_and_bbox_collision() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        let mut img1 = Image::new_mutable(4, 4);
        // Only pixel (3, 3) is opaque in img1
        img1.pixels.fill(0x00000000);
        img1.pixels[3 * 4 + 3] = 0xFFFF0000;
        let img1_id = emu.heap.alloc_instance("javax/microedition/lcdui/Image");
        emu.context.images.insert(img1_id, img1);

        let mut img2 = Image::new_mutable(4, 4);
        // Only pixel (0, 0) is opaque in img2
        img2.pixels.fill(0x00000000);
        img2.pixels[0] = 0xFF00FF00;
        let img2_id = emu.heap.alloc_instance("javax/microedition/lcdui/Image");
        emu.context.images.insert(img2_id, img2);

        let s1 = emu
            .heap
            .alloc_instance("javax/microedition/lcdui/game/Sprite");
        let s2 = emu
            .heap
            .alloc_instance("javax/microedition/lcdui/game/Sprite");

        let _ = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "<init>",
            "(Ljavax/microedition/lcdui/Image;)V",
            Some(s1),
            &[JavaValue::Object(Some(img1_id))],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );
        let _ = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "<init>",
            "(Ljavax/microedition/lcdui/Image;)V",
            Some(s2),
            &[JavaValue::Object(Some(img2_id))],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );

        // Place s2 at (1, 1): bounding boxes overlap ([0..4, 0..4] vs [1..5, 1..5]),
        // but opaque pixels (s1 at (3,3) vs s2 at (1,1)) do NOT overlap!
        let _ = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "setPosition",
            "(II)V",
            Some(s2),
            &[JavaValue::Int(1), JavaValue::Int(1)],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );

        let bbox_hit = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "collidesWith",
            "(Ljavax/microedition/lcdui/game/Sprite;Z)Z",
            Some(s1),
            &[JavaValue::Object(Some(s2)), JavaValue::Int(0)],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        )
        .unwrap();
        assert_eq!(bbox_hit, Some(JavaValue::Int(1)));

        let pixel_hit = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "collidesWith",
            "(Ljavax/microedition/lcdui/game/Sprite;Z)Z",
            Some(s1),
            &[JavaValue::Object(Some(s2)), JavaValue::Int(1)],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        )
        .unwrap();
        assert_eq!(pixel_hit, Some(JavaValue::Int(0)));

        // Move s2 to (3, 3) so s2's (0,0) aligns with s1's (3,3)
        let _ = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "setPosition",
            "(II)V",
            Some(s2),
            &[JavaValue::Int(3), JavaValue::Int(3)],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );
        let pixel_hit2 = NativeBridge::dispatch(
            "javax/microedition/lcdui/game/Sprite",
            "collidesWith",
            "(Ljavax/microedition/lcdui/game/Sprite;Z)Z",
            Some(s1),
            &[JavaValue::Object(Some(s2)), JavaValue::Int(1)],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        )
        .unwrap();
        assert_eq!(pixel_hit2, Some(JavaValue::Int(1)));
    }

    #[test]
    fn test_m3d_software_renderer_and_mascot_math() {
        let mut renderer = SoftwareRenderer3D::new(64, 64);
        renderer.set_viewport(0, 0, 64, 64);
        let mut fb = vec![0xFF000000u32; 64 * 64];
        renderer.clear_depth();

        let mvp = Mat4::identity();
        let v0 = Vertex3D {
            pos: [-0.5, -0.5, 0.0],
            uv: [0.0, 0.0],
            color: 0xFFFF0000,
        };
        let v1 = Vertex3D {
            pos: [0.5, -0.5, 0.0],
            uv: [1.0, 0.0],
            color: 0xFFFF0000,
        };
        let v2 = Vertex3D {
            pos: [0.0, 0.5, 0.0],
            uv: [0.5, 1.0],
            color: 0xFFFF0000,
        };
        renderer.draw_triangle(
            &mut fb, &v0, &v1, &v2, &mvp, None, true, true, 162, false,
        );
        // Center pixel (32, 32) must be colored red
        assert_eq!(fb[32 * 64 + 32], 0xFFFF0000);

        // Verify MascotCapsule fixed-point trig (4096 = 360 deg, 1024 = 90 deg)
        assert_eq!(MascotUtil3D::sin(0), 0);
        assert!((MascotUtil3D::sin(1024) - 4096).abs() <= 2);
        assert!((MascotUtil3D::cos(0) - 4096).abs() <= 2);
        assert_eq!(MascotUtil3D::sqrt(144), 12);
    }

    #[test]
    fn test_tone_control_sequence_decoder() {
        // VERSION 1 (-2, 1), TEMPO 30 (-3, 30), C4 (60, 8), E4 (64, 8)
        let seq: [i8; 8] = [-2, 1, -3, 30, 60, 8, 64, 8];
        let decoder = WavDecoder::parse_tone_sequence(&seq, 44100).expect("Valid tone sequence");
        assert!(decoder.samples.len() > 1000);
        assert!(decoder.samples.iter().any(|&s| s.abs() > 0.05));
    }
}
