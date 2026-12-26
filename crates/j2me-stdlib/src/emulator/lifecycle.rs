use super::J2meEmulator;
use crate::ui::UI_DISPATCHER_THREAD;
use j2me_core::classfile::class_file::ClassFile;
use j2me_core::heap::object::{ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::jar::jar_loader::JarArchive;
use j2me_core::threads::green_thread::{GreenThread, ThreadState};
use j2me_core::vm::class_loader::ClassLoader;
use j2me_core::vm::frame::Frame;
use j2me_core::vm::interpreter::{ClinitPrep, Interpreter};
use std::sync::Arc;

impl J2meEmulator {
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
            let sound_enabled = self.context.sound_enabled;
            let device_profile = self.device_profile;
            let target_fps = self.target_fps;
            let rewind_enabled = self.rewind.enabled;
            let sample_rate = self.context.audio.sample_rate;
            let w = self.context.screen_width;
            let h = self.context.screen_height;
            *self = Self::new(w, h, sample_rate);
            self.set_strict_mode(strict_mode);
            self.set_whitebox_enabled(whitebox_enabled);
            self.set_sound_enabled(sound_enabled);
            self.set_device_profile(device_profile);
            self.set_target_fps(target_fps);
            self.enable_rewind(rewind_enabled);
        }
        self.context.clear_media_blob_cache();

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
        let text = j2me_core::jar::jar_loader::decode_text_utf8_or_cp1251(jad_bytes);
        self.load_jad_str(&text);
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
                if self
                    .context
                    .exception_telemetry
                    .uncaught_exception_threads
                    .last()
                    .map(|s| s.as_str())
                    == Some(UI_DISPATCHER_THREAD)
                {
                    self.context
                        .exception_telemetry
                        .uncaught_exception_threads
                        .pop();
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
        if self
            .scheduler
            .threads
            .iter()
            .any(|t| (t.name == "Lifecycle-startApp" || t.name == "main") && t.is_alive())
        {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulator::DeviceProfile;

    #[test]
    fn load_jad_decodes_cp1251_bytes() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        // "MIDlet-Name: Привет\n" in CP1251: П=0xCF, р=0xF0, и=0xE8, в=0xE2, е=0xE5, т=0xF2
        let mut cp1251 = b"MIDlet-Name: ".to_vec();
        cp1251.extend_from_slice(&[0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2, b'\n']);
        emu.load_jad(&cp1251);
        assert_eq!(emu.get_app_property("MIDlet-Name"), Some("Привет"));
    }

    #[test]
    fn reload_jar_preserves_host_prefs_and_does_not_leak_jad_or_filename() {
        let jar_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("web/bounce_tales.jar"));
        let Some(path) = jar_path else { return };
        let Ok(jar_bytes) = std::fs::read(&path) else {
            return;
        };

        let mut emu = J2meEmulator::new(240, 320, 44100);
        emu.set_sound_enabled(false);
        emu.set_device_profile(DeviceProfile::MotorolaV3_176x220);
        emu.enable_rewind(true);
        emu.set_app_property("Leaked-Key", "old_game_val");
        emu.load_jar_with_filename(&jar_bytes, Some("game1.jar"))
            .expect("first load");
        emu.rewind.keyframes.push_back((15, vec![1, 2, 3]));
        emu.context
            .cache_media_blob(42, std::sync::Arc::new(vec![9u8; 16]));

        // Reload without passing filename or JAD
        emu.load_jar_with_filename(&jar_bytes, None)
            .expect("second load");

        assert!(!emu.context.sound_enabled, "sound_enabled must be preserved");
        assert_eq!(emu.device_profile, DeviceProfile::MotorolaV3_176x220);
        assert_eq!(
            emu.context.platform_name,
            DeviceProfile::MotorolaV3_176x220.platform_name()
        );
        assert_eq!(emu.get_target_fps(), 25, "25 FPS must be preserved");
        assert!(emu.rewind.enabled, "rewind.enabled must be preserved");
        assert!(
            emu.rewind.keyframes.is_empty(),
            "rewind keyframes must be cleared on reload"
        );
        assert!(
            emu.context.media_blob_cache.is_empty(),
            "media_blob_cache must be cleared on reload"
        );
        assert_eq!(
            emu.get_app_property("Leaked-Key"),
            None,
            "old JAD properties must not leak into new game"
        );
        assert_eq!(
            emu.context.jar_filename, None,
            "old jar_filename must not leak into new game"
        );
    }
}
