mod gc;
mod observability;
mod savestate;
#[cfg(test)]
mod tests;
mod ui_render;

pub use savestate::{DeviceProfile, EmulatorSaveState, RewindBuffer, SavedFrame, SavedThread};

use crate::bridge::context::VmContext;
use crate::bridge::native_bridge::NativeBridge;
use crate::input::KeyInput;
use crate::ui::UI_DISPATCHER_THREAD;
use j2me_core::classfile::class_file::ClassFile;
use j2me_core::heap::object::{Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::jar::jar_loader::JarArchive;
use j2me_core::threads::green_thread::{GreenThread, ThreadState};
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;
use j2me_core::vm::frame::Frame;
use j2me_core::vm::interpreter::{
    ClinitPrep, Interpreter, NativeCallHandler, NativeDispatchResult, NoopObserver, StepResult,
};
use observability::WhiteBoxObserver;
use std::sync::Arc;

struct EmulatorNativeHandler<'a> {
    context: &'a mut VmContext,
    current_time_ms: u64,
    inline_calls: usize,
}

impl NativeCallHandler for EmulatorNativeHandler<'_> {
    const ENABLED: bool = true;

    #[inline]
    fn try_handle(
        &mut self,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
    ) -> NativeDispatchResult {
        let Some(res) = NativeBridge::dispatch_inline(
            class_name,
            method_name,
            descriptor,
            receiver,
            args,
            heap,
            class_loader,
            self.context,
            self.current_time_ms,
        ) else {
            return NativeDispatchResult::Fallback;
        };
        let Ok(ret_opt) = res else {
            return NativeDispatchResult::Fallback;
        };
        self.inline_calls += 1;
        self.context.native_calls_count += 1;
        thread_local! {
            static INLINE_KEY_BUF: std::cell::RefCell<String> = std::cell::RefCell::new(String::with_capacity(128));
        }
        let already_recorded = INLINE_KEY_BUF.with(|buf| {
            let mut b = buf.borrow_mut();
            b.clear();
            b.push_str(class_name);
            b.push('.');
            b.push_str(method_name);
            self.context.apis_invoked.contains(&**b)
        });
        if !already_recorded {
            let method_key = format!("{}.{}", class_name, method_name);
            self.context.apis_invoked.insert(method_key.clone());
            self.context.platform_apis_invoked.insert(method_key);
        }
        let mut entry = if self.context.recent_native_calls.len() >= 8 {
            self.context.recent_native_calls.pop_front().unwrap_or_default()
        } else {
            String::with_capacity(64)
        };
        entry.clear();
        entry.push_str(class_name);
        entry.push('.');
        entry.push_str(method_name);
        self.context.recent_native_calls.push_back(entry);
        NativeDispatchResult::Continue(ret_opt)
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
    pub next_gc_objects: usize,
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
            next_gc_objects: 25_000,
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
        if detected.source != j2me_core::jar::ResolutionSource::FallbackDefault {
            self.set_screen_size(detected.width, detected.height);
            self.context.viewport_autofit_pending = false;
        } else if self.context.screen_width == 240 && self.context.screen_height == 320 {
            self.context.viewport_autofit_pending = true;
            self.context.viewport_autofit_max_x = 0;
            self.context.viewport_autofit_max_y = 0;
            self.context.viewport_autofit_frames = 0;
        }
        println!(
            " [RESOLUTION] Auto-detected native display: {}x{} (source: {})",
            self.context.screen_width, self.context.screen_height, detected.source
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
        let mut normalized_cls = primary_class.replace('.', "/");
        if !self.class_loader.classes.contains_key(&normalized_cls) {
            let mut candidates: Vec<String> = self
                .class_loader
                .classes
                .iter()
                .filter(|(name, cf)| {
                    (cf.access_flags & 0x0400) == 0 // non-abstract
                        && self
                            .class_loader
                            .is_instance_of(name, "javax/microedition/midlet/MIDlet")
                })
                .map(|(name, _)| name.clone())
                .collect();
            candidates.sort();
            if let Some(found) = candidates.into_iter().find(|c| {
                self.class_loader
                    .find_method(c, "startApp", "()V")
                    .is_some()
            }) {
                eprintln!(
                    "[INIT] Manifest MIDlet class '{}' not found; recovered concrete MIDlet '{}'",
                    normalized_cls, found
                );
                normalized_cls = found;
            }
        }

        // Auto-inject game compatibility properties
        let is_heroes_lore = app_name.to_lowercase().contains("heroes lore")
            || normalized_cls.contains("rpg/GameMIDlet");
        if is_heroes_lore && self.get_app_property("HO-Demo").is_none() {
            self.set_app_property("HO-Demo", "PAID");
        }

        // Instantiate MIDlet class using its InstanceLayout so FieldSlot(u16) lookups succeed
        let midlet_layout = self.class_loader.get_instance_layout(&normalized_cls);
        let midlet_id = if midlet_layout.is_empty() {
            self.heap.alloc_instance(&normalized_cls)
        } else {
            self.heap
                .alloc_instance_with_layout(&normalized_cls, &midlet_layout)
        };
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
            let tid = self.scheduler.allocate_thread_id();
            // 3. Ensure <clinit> for the MIDlet class (and its superclasses) executes
            // BEFORE <init> and startApp per JVM §5.5 class initialization rules.
            if let ClinitPrep::Frames(clinit_frames) =
                Interpreter::prepare_clinit_frames(tid.0, &mut self.class_loader, &normalized_cls)
            {
                main_thread_frames.extend(clinit_frames);
            }
            let initial = main_thread_frames.remove(0);
            let main_thread_obj = self.heap.alloc_instance("java/lang/Thread");
            let mut thread =
                GreenThread::new(tid, "main".to_string(), initial, Some(main_thread_obj));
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
        if std::env::var_os("J2ME_LOG_CRIT_EXC").is_some() {
            if let Some(ev) = self.scheduler.threads[thread_idx].last_exception_event.as_ref() {
                eprintln!(
                    "[VM ERROR TRACE] loc={}.{}:{} msg={:?} trace={:?}",
                    ev.class_name,
                    ev.method_name,
                    ev.pc,
                    ev.message,
                    ev.stack_trace.iter().take(4).collect::<Vec<_>>()
                );
            }
        }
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
        if th_name == UI_DISPATCHER_THREAD {
            // MIDP 2.0 Event Dispatch Thread catches exceptions from individual input
            // callbacks (keyPressed/keyReleased/commandAction/pointer*) without killing the EDT.
            let is_input_cb = rec.as_ref().is_some_and(|r| {
                let top_is_input = matches!(
                    r.method_name.as_str(),
                    "keyPressed"
                        | "keyReleased"
                        | "keyRepeated"
                        | "pointerPressed"
                        | "pointerReleased"
                        | "pointerDragged"
                        | "commandAction"
                );
                let trace_is_input = r.stack_trace.iter().any(|f| {
                    f.contains(".keyPressed(")
                        || f.contains(".keyReleased(")
                        || f.contains(".keyRepeated(")
                        || f.contains(".pointerPressed(")
                        || f.contains(".commandAction(")
                });
                top_is_input || trace_is_input
            });
            if is_input_cb {
                self.scheduler.threads[thread_idx].exceptions_uncaught = self.scheduler.threads
                    [thread_idx]
                    .exceptions_uncaught
                    .saturating_sub(1);
                if self.context.exception_telemetry.uncaught_exception_threads.last().map(|s| s.as_str()) == Some(UI_DISPATCHER_THREAD) {
                    self.context.exception_telemetry.uncaught_exception_threads.pop();
                }
            }
            self.scheduler.threads[thread_idx].state = ThreadState::Terminated;
            self.scheduler.clean_terminated();
            if !self.context.ui_queue.is_empty() {
                self.dispatch_ui();
            }
            return;
        }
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
        self.context.time_polls_this_tick = 0;
        self.context.call_serially_executed_this_tick.clear();
        if !self.context.deferred_call_serially.is_empty() {
            let deferred = std::mem::take(&mut self.context.deferred_call_serially);
            for r_id in deferred {
                self.context.ui_queue.post_call_serially(r_id);
            }
        }

        // Drain pending input before executing VM instruction slice and render
        if self.last_displayable != self.context.current_displayable {
            if self.context.current_displayable.is_some() {
                self.context.framebuffer.fill(0xFF00_0000);
            }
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

        let mut total_executed = 0;

        loop {
            let max_frame_instructions =
                if self.context.repaints_this_tick == 0 && self.context.paint_calls_count <= 2 {
                    1_200_000
                } else if self.context.tick_count <= 20 {
                    500_000
                } else if self.context.repaints_this_tick > 0 {
                    220_000
                } else {
                    320_000
                };
            if total_executed >= max_frame_instructions {
                break;
            }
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
            let current_time_ms = self.scheduler.current_time_ms;
            let mut wb_owned = self.context.whitebox.take();
            let tick_count = self.context.tick_count;
            let mut native_handler = EmulatorNativeHandler {
                context: &mut self.context,
                current_time_ms,
                inline_calls: 0,
            };
            let step_result = if let Some(ref mut wb_inner) = wb_owned {
                let mut obs = WhiteBoxObserver {
                    tick: tick_count,
                    wb: wb_inner,
                };
                Interpreter::step_slice_with_native(
                    &mut self.scheduler.threads[ready_idx],
                    &mut self.class_loader,
                    &mut self.heap,
                    5000,
                    &mut obs,
                    &mut native_handler,
                )
            } else {
                let mut noop = NoopObserver;
                Interpreter::step_slice_with_native(
                    &mut self.scheduler.threads[ready_idx],
                    &mut self.class_loader,
                    &mut self.heap,
                    5000,
                    &mut noop,
                    &mut native_handler,
                )
            };
            let inline_calls = native_handler.inline_calls;
            self.context.whitebox = wb_owned;
            let executed = (self.scheduler.threads[ready_idx]
                .instructions_executed
                .saturating_sub(prev_inst)) as usize;
            total_executed += executed.max(1) + inline_calls.saturating_mul(4);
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
                            if std::env::var_os("J2ME_DEBUG_THREADS").is_some() {
                                eprintln!("[EXC] IllegalMonitorStateException on monitorexit! tid={:?} m={:?} owner={:?}", tid, monitor, self.scheduler.get_monitor_owner(monitor));
                            }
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
                    self.scheduler.clean_terminated();
                    if is_ui_dispatcher && !self.context.ui_queue.is_empty() {
                        self.dispatch_ui();
                    }
                }
                StepResult::NativeCall {
                    class_name,
                    method_name,
                    descriptor,
                    receiver,
                    args,
                } => {
                    total_executed += if class_name == "java/lang/Thread" && method_name == "start" {
                        100
                    } else {
                        5
                    };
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
                    let mut rec = if self.context.recent_native_calls.len() >= 8 {
                        self.context.recent_native_calls.pop_front().unwrap_or_default()
                    } else {
                        String::with_capacity(64)
                    };
                    rec.clear();
                    rec.push_str(&class_name);
                    rec.push('.');
                    rec.push_str(&method_name);
                    if res.is_err() {
                        rec.push_str(&descriptor);
                        rec.push_str(" -> Err");
                    }
                    self.context.recent_native_calls.push_back(rec);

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

        // Mark-and-Sweep Garbage Collection (periodic, adaptive object count, or adaptive byte watermark)
        if (self.scheduler.current_time_ms % 4000 < 20 && self.heap.live_objects() > 2000)
            || self.heap.live_objects() > self.next_gc_objects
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
        // Suppress publishing half-drawn frames if a thread is currently mid-paint()
        let mid_paint = self.scheduler.threads.iter().any(|t| {
            t.is_alive() && t.call_stack.iter().any(|f| f.method_name == "paint")
        });
        if mid_paint {
            self.maybe_capture_rewind_keyframe();
            return false;
        }

        if self.context.screen_dirty {
            self.maybe_autofit_viewport();
        }
        self.render_softkey_bar();
        self.context.rasterizer_time_us += t_rast.elapsed_micros();

        if self.context.screen_dirty {
            let tick_count = self.context.tick_count;
            if let Some(wb) = self.context.whitebox.as_mut() {
                wb.commit_frame_texts();
                wb.commit_frame_canvas_events(tick_count);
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

    /// Detects packed-asset games (e.g. Gameloft/EA binary blobs with no filename or PNG
    /// resolution hint) that hardcode a smaller viewport (128x128, 128x160, 176x208, 176x220)
    /// inside a 240x320 fallback canvas, and snaps the display cleanly once confirmed.
    fn maybe_autofit_viewport(&mut self) {
        if !self.context.viewport_autofit_pending || self.context.paint_calls_count == 0 {
            return;
        }
        let w = self.context.screen_width as usize;
        let h = self.context.screen_height as usize;
        if w != 240 || h != 320 || self.context.framebuffer.len() != w * h {
            self.context.viewport_autofit_pending = false;
            return;
        }

        let scan_h = h.saturating_sub(32);
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        for y in (0..scan_h).step_by(2) {
            let row = &self.context.framebuffer[y * w..(y + 1) * w];
            // Compare against far-right pixel of the same row (and black) so any
            // untouched background or vertical gradient is ignored cleanly.
            let row_bg = row[w - 1] & 0x00FF_FFFF;
            for x in (0..w).step_by(2) {
                let rgb = row[x] & 0x00FF_FFFF;
                if rgb != row_bg && rgb != 0 {
                    if x + 1 > max_x {
                        max_x = x + 1;
                    }
                    if y + 1 > max_y {
                        max_y = y + 1;
                    }
                }
            }
        }

        if max_x == 0 || max_y == 0 {
            return;
        }
        if (max_x as u32) > self.context.viewport_autofit_max_x {
            self.context.viewport_autofit_max_x = max_x as u32;
        }
        if (max_y as u32) > self.context.viewport_autofit_max_y {
            self.context.viewport_autofit_max_y = max_y as u32;
        }

        // Game genuinely uses QVGA (240x320) -> stop monitoring immediately
        if self.context.viewport_autofit_max_x > 180 || self.context.viewport_autofit_max_y > 224 {
            self.context.viewport_autofit_pending = false;
            return;
        }

        self.context.viewport_autofit_frames += 1;
        if self.context.viewport_autofit_frames < 10 {
            return;
        }

        let bx = self.context.viewport_autofit_max_x;
        let by = self.context.viewport_autofit_max_y;
        let target = if bx <= 130 && by <= 130 {
            Some((128u32, 128u32))
        } else if bx <= 130 && by <= 162 {
            Some((128u32, 160u32))
        } else if bx <= 178 && by <= 210 {
            Some((176u32, 208u32))
        } else if bx <= 178 && by <= 224 {
            Some((176u32, 220u32))
        } else {
            None
        };

        self.context.viewport_autofit_pending = false;
        if let Some((nw, nh)) = target {
            let old_fb = self.context.framebuffer.clone();
            self.set_screen_size(nw, nh);
            let nw_u = nw as usize;
            let nh_u = nh as usize;
            for y in 0..nh_u {
                let src_start = y * w;
                let dst_start = y * nw_u;
                if src_start + nw_u <= old_fb.len() && dst_start + nw_u <= self.context.framebuffer.len() {
                    self.context.framebuffer[dst_start..dst_start + nw_u]
                        .copy_from_slice(&old_fb[src_start..src_start + nw_u]);
                }
            }
            self.context.screen_dirty = true;
            println!(
                " [RESOLUTION] Runtime viewport auto-fit snapped 240x320 -> {}x{} (bbox {}x{})",
                nw, nh, bx, by
            );
        }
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
}
