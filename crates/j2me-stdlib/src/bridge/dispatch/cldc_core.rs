//! CLDC 1.1 core: System, PrintStream, Runtime, Object, Class, Throwable, Thread, Math

#[allow(unused_imports)]
use crate::bridge::context::{
    FormState, GraphicsTarget, ListElement, ListState, StringItemState, TextBoxState,
    TiledLayerState, VmContext,
};
#[allow(unused_imports)]
use crate::bridge::native_bridge::{
    graphics_target_name, is_builtin_interface, with_graphics_target_mut, with_graphics_target_ref,
    ArrayCopyError, NativeBridge,
};
#[allow(unused_imports)]
use crate::midp::lcdui::font::FontSpec;
#[allow(unused_imports)]
use crate::midp::lcdui::image::{make_rgba, unpack_rgba, Image};
#[allow(unused_imports)]
use crate::nokia::direct_graphics::DirectGraphics;
#[allow(unused_imports)]
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
#[allow(unused_imports)]
use j2me_core::heap::value::JavaValue;
#[allow(unused_imports)]
use j2me_core::threads::green_thread::ThreadState;
#[allow(unused_imports)]
use j2me_core::threads::scheduler::Scheduler;
#[allow(unused_imports)]
use j2me_core::vm::class_loader::ClassLoader;
#[allow(unused_imports)]
use j2me_core::vm::frame::Frame;
#[allow(unused_imports)]
use std::sync::Arc;

impl NativeBridge {
    #[allow(clippy::too_many_arguments, clippy::ptr_arg, clippy::needless_borrow, clippy::collapsible_match, unused_variables)]
    pub(in crate::bridge) fn dispatch_cldc_core(
        cls: &str,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Option<Result<Option<JavaValue>, String>> {
        // 1. java/lang/System
        if cls == "java/lang/System" {
            match method_name {
                "currentTimeMillis" => {
                    context.time_polls_this_tick = context.time_polls_this_tick.saturating_add(1);
                    if context.time_polls_this_tick >= 64 {
                        if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                            t.state = ThreadState::Sleeping {
                                wake_time_ms: scheduler.current_time_ms + 1,
                            };
                        }
                        let other_ready = scheduler
                            .threads
                            .iter()
                            .enumerate()
                            .any(|(i, t)| i != thread_idx && t.state == ThreadState::Ready);
                        if !other_ready {
                            context.tick_budget_exhausted = true;
                        }
                    }
                    return Some(Ok(Some(JavaValue::Long(
                        crate::bridge::native_bridge::wall_clock_ms(scheduler.current_time_ms) as i64,
                    ))));
                }
                "identityHashCode" => {
                    let id = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .map(|o| o.0 as i32)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(id))));
                }
                "gc" => {
                    return Some(Ok(None));
                }
                "arraycopy" => match Self::handle_arraycopy(args, heap) {
                    Ok(()) => return Some(Ok(None)),
                    Err(ArrayCopyError::NullPointer) => {
                        let exc_id = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc_id.0)));
                    }
                    Err(ArrayCopyError::IndexOutOfBounds) => {
                        let exc_id = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/IndexOutOfBoundsException:{}",
                            exc_id.0
                        )));
                    }
                    Err(ArrayCopyError::ArrayStore) => {
                        let exc_id = heap.alloc_instance("java/lang/ArrayStoreException");
                        return Some(Err(format!("EXC:java/lang/ArrayStoreException:{}", exc_id.0)));
                    }
                },
                "getProperty" => {
                    let key_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let key = key_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    if key == "com.nokia.mid.ui.softkey.height" {
                        let s = context.softkey_bar_height().to_string();
                        let str_id = heap.alloc_string(&s);
                        return Some(Ok(Some(JavaValue::Object(Some(str_id)))));
                    }
                    let val: Option<&str> = match key.as_str() {
                        "microedition.platform" => Some(context.platform_name.as_str()),
                        "microedition.profiles" => Some("MIDP-2.0"),
                        "microedition.configuration" => Some("CLDC-1.1"),
                        "microedition.locale" => Some("en-US"),
                        "microedition.encoding" => Some("ISO-8859-1"),
                        "file.separator" => Some("/"),
                        "path.separator" => Some(":"),
                        "line.separator" => Some("\n"),
                        "microedition.commports" => Some(""),
                        "microedition.hostname" => Some("localhost"),
                        "microedition.jtwi.version" => Some("1.0"),
                        "microedition.m3g.version" => Some("1.1"),
                        "microedition.media.version" => Some("1.1"),
                        "microedition.io.file.FileConnection.version" => Some("1.0"),
                        "microedition.pim.version" => Some("1.0"),
                        "microedition.smartcardslots" => Some(""),
                        "supports.mixing" => Some("true"),
                        "supports.audio.capture" => Some("false"),
                        "supports.video.capture" => Some("false"),
                        "supports.recording" => Some("false"),
                        "audio.encodings" => Some("encoding=pcm"),
                        "video.encodings" => Some(""),
                        "video.snapshot.encodings" => Some(""),
                        "streamable.contents" => Some(""),
                        "com.nokia.mid.dateformat" => Some("dd.MM.yyyy"),
                        "com.nokia.mid.timeformat" => Some("HH:mm:ss"),
                        "com.nokia.network.access" => Some("true"),
                        _ => None,
                    };
                    if let Some(v) = val {
                        let str_id = heap.alloc_string(v);
                        return Some(Ok(Some(JavaValue::Object(Some(str_id)))));
                    }
                    if let Some(prop) = context.get_app_property(&key) {
                        let str_id = heap.alloc_string(prop);
                        return Some(Ok(Some(JavaValue::Object(Some(str_id)))));
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "exit" => return Some(Ok(None)),
                _ => {}
            }
        }

        // java/io/PrintStream
        if cls == "java/io/PrintStream" {
            match method_name {
                "println" | "print" => {
                    const MAX_STDOUT_LINES: u64 = 256;
                    if context.stdout_lines_printed < MAX_STDOUT_LINES {
                        context.stdout_lines_printed += 1;
                        if let Some(arg) = args.first() {
                            let text = match arg {
                                JavaValue::Object(Some(id)) => heap
                                    .get_string_utf8(*id)
                                    .unwrap_or_else(|| format!("Object({:?})", id)),
                                JavaValue::Object(None) => "null".to_string(),
                                JavaValue::Int(v) => v.to_string(),
                                JavaValue::Long(v) => v.to_string(),
                                JavaValue::Float(v) => v.to_string(),
                                JavaValue::Double(v) => v.to_string(),
                            };
                            println!("[STDOUT] {}", text);
                        } else {
                            println!("[STDOUT]");
                        }
                    } else if context.stdout_lines_printed == MAX_STDOUT_LINES {
                        context.stdout_lines_printed += 1;
                        println!("[STDOUT] ... (further guest stdout suppressed)");
                    }
                    return Some(Ok(None));
                }
                "flush" | "close" | "write" => return Some(Ok(None)),
                "checkError" => return Some(Ok(Some(JavaValue::Int(0)))),
                // Fall through so Object methods (getClass, hashCode, equals, toString, wait/notify) dispatch normally.
                _ => {}
            }
        }

        // 2. java/lang/Runtime
        if cls == "java/lang/Runtime" {
            match method_name {
                "getRuntime" => {
                    let id = heap.alloc_instance("java/lang/Runtime");
                    return Some(Ok(Some(JavaValue::Object(Some(id)))));
                }
                "totalMemory" => return Some(Ok(Some(JavaValue::Long(16 * 1024 * 1024)))), // 16 MiB ceiling
                "freeMemory" => {
                    let used = heap
                        .estimated_bytes()
                        .saturating_add(context.native_pixel_bytes());
                    let total = 16usize * 1024 * 1024;
                    let free = total.saturating_sub(used).max(256 * 1024);
                    return Some(Ok(Some(JavaValue::Long(free as i64))));
                }
                "gc" => return Some(Ok(None)),
                _ => {}
            }
        }

        // 3. java/lang/Object methods & framework constructors (inherited/called by all classes)
        match method_name {
            "<init>" if cls == "javax/microedition/lcdui/game/GameCanvas" => {
                let suppress = if let Some(arg) = args.first() {
                    arg.as_int().unwrap_or(0) != 0
                } else {
                    false
                };
                if let Some(c_id) = receiver {
                    context.game_canvas_suppress_keys.insert(c_id, suppress);
                    context.get_or_create_game_canvas_buffer(c_id);
                }
                context.suppress_key_events = suppress;
                return Some(Ok(None));
            }
            "<init>"
                if cls == "java/lang/Object"
                    || cls == "javax/microedition/midlet/MIDlet"
                    || cls == "javax/microedition/lcdui/Displayable"
                    || cls == "javax/microedition/lcdui/Canvas"
                    || cls == "com/nokia/mid/ui/FullCanvas"
                    || cls == "java/util/TimerTask"
                    || cls.ends_with("Exception")
                    || cls.ends_with("Error")
                    || cls.ends_with("Throwable") =>
            {
                return Some(Ok(None));
            }
            "getClass" if args.is_empty() => {
                let rec_cls = if let Some(id) = receiver {
                    if let Some(obj) = heap.get(id) {
                        match obj {
                            ObjectData::Instance(inst) => inst.class_name.clone(),
                            ObjectData::Array(arr) => match arr {
                                ArrayData::Boolean(_) => "[Z".to_string(),
                                ArrayData::Byte(_) => "[B".to_string(),
                                ArrayData::Char(_) => "[C".to_string(),
                                ArrayData::Short(_) => "[S".to_string(),
                                ArrayData::Int(_) => "[I".to_string(),
                                ArrayData::Long(_) => "[J".to_string(),
                                ArrayData::Float(_) => "[F".to_string(),
                                ArrayData::Double(_) => "[D".to_string(),
                                ArrayData::Reference(elements) => {
                                    let elem_cls = elements
                                        .iter()
                                        .filter_map(|opt| *opt)
                                        .find_map(|id| {
                                            if let Some(ObjectData::Instance(i)) = heap.get(id) {
                                                Some(i.class_name.clone())
                                            } else {
                                                None
                                            }
                                        })
                                        .unwrap_or_else(|| "java/lang/Object".to_string());
                                    format!("[L{};", elem_cls.replace('/', "."))
                                }
                            },
                            ObjectData::String(_) => "java/lang/String".to_string(),
                        }
                    } else {
                        cls.to_string()
                    }
                } else {
                    cls.to_string()
                };
                let cls_obj = class_loader.get_or_create_class_object(heap, &rec_cls);
                return Some(Ok(Some(JavaValue::Object(Some(cls_obj)))));
            }
            "hashCode" if args.is_empty() => {
                let code = match receiver {
                    None => 0,
                    Some(id) => match heap.get(id) {
                        Some(ObjectData::String(s)) => {
                            let mut h: i32 = 0;
                            for u in s.encode_utf16() {
                                h = h.wrapping_mul(31).wrapping_add(u as i32);
                            }
                            h
                        }
                        Some(ObjectData::Instance(inst)) => {
                            match inst.class_name.as_str() {
                                "java/lang/Integer"
                                | "java/lang/Short"
                                | "java/lang/Byte"
                                | "java/lang/Character" => {
                                    heap.get_field(id, "value").as_int().unwrap_or(0)
                                }
                                "java/lang/Boolean" => {
                                    if heap.get_field(id, "value").as_int().unwrap_or(0) != 0 {
                                        1231
                                    } else {
                                        1237
                                    }
                                }
                                "java/lang/Long" => {
                                    let v = heap.get_field(id, "value").as_long().unwrap_or(0) as u64;
                                    (v ^ (v >> 32)) as i32
                                }
                                "java/lang/Float" => {
                                    let f = heap.get_field(id, "value").as_float().unwrap_or(0.0);
                                    f.to_bits() as i32
                                }
                                "java/lang/Double" => {
                                    let d = heap.get_field(id, "value").as_double().unwrap_or(0.0);
                                    let bits = d.to_bits();
                                    (bits ^ (bits >> 32)) as i32
                                }
                                _ => id.0 as i32,
                            }
                        }
                        _ => id.0 as i32,
                    },
                };
                return Some(Ok(Some(JavaValue::Int(code))));
            }
            "equals" if args.len() == 1 => {
                let other = args[0].as_object().ok().flatten();
                let eq = Self::java_objects_equal(heap, receiver, other);
                return Some(Ok(Some(JavaValue::Int(if eq { 1 } else { 0 }))));
            }
            "toString" if args.is_empty() => {
                if cls == "java/lang/String" {
                    return Some(Ok(Some(JavaValue::Object(receiver))));
                }
                if cls == "java/lang/StringBuffer" || cls == "java/lang/StringBuilder" {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let sid = Self::string_buffer_to_string(heap, r_id);
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                let s = if let Some(r_id) = receiver {
                    Self::object_to_java_string(heap, r_id)
                } else {
                    "null".to_string()
                };
                let sid = heap.alloc_string(&s);
                return Some(Ok(Some(JavaValue::Object(Some(sid)))));
            }
            "wait" => {
                let ms = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                if ms < 0 {
                    let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                    return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                }
                let m = match receiver {
                    Some(m) => m,
                    None => {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                    }
                };
                let tid = scheduler.threads[thread_idx].id;
                let wake_ms = if ms > 0 {
                    Some(scheduler.current_time_ms + ms as u64)
                } else {
                    None
                };
                if scheduler.wait_monitor(tid, m, wake_ms).is_err() {
                    if std::env::var_os("J2ME_DEBUG_THREADS").is_some() {
                        eprintln!("[EXC] IllegalMonitorStateException on wait! tid={:?} m={:?} owner={:?}", tid, m, scheduler.get_monitor_owner(m));
                    }
                    let exc = heap.alloc_instance("java/lang/IllegalMonitorStateException");
                    return Some(Err(format!(
                        "EXC:java/lang/IllegalMonitorStateException:{}",
                        exc.0
                    )));
                }
                return Some(Ok(None));
            }
            "notify" => {
                let m = match receiver {
                    Some(m) => m,
                    None => {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                    }
                };
                let tid = scheduler.threads[thread_idx].id;
                if scheduler.notify_monitor(tid, m).is_err() {
                    if std::env::var_os("J2ME_DEBUG_THREADS").is_some() {
                        eprintln!("[EXC] IllegalMonitorStateException on notify! tid={:?} m={:?} owner={:?}", tid, m, scheduler.get_monitor_owner(m));
                    }
                    let exc = heap.alloc_instance("java/lang/IllegalMonitorStateException");
                    return Some(Err(format!(
                        "EXC:java/lang/IllegalMonitorStateException:{}",
                        exc.0
                    )));
                }
                return Some(Ok(None));
            }
            "notifyAll" => {
                let m = match receiver {
                    Some(m) => m,
                    None => {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                    }
                };
                let tid = scheduler.threads[thread_idx].id;
                if scheduler.notify_all_monitor(tid, m).is_err() {
                    let exc = heap.alloc_instance("java/lang/IllegalMonitorStateException");
                    return Some(Err(format!(
                        "EXC:java/lang/IllegalMonitorStateException:{}",
                        exc.0
                    )));
                }
                return Some(Ok(None));
            }
            _ => {}
        }

        if method_name == "getResourceAsStream" {
            let path_id = args.first().and_then(|v| v.as_object().ok()).flatten();
            let raw_path = path_id
                .and_then(|id| heap.get_string_utf8(id))
                .unwrap_or_default();
            if raw_path.is_empty() {
                return Some(Ok(Some(JavaValue::NULL)));
            }

            if let Some(ref jar) = context.jar {
                let canonical_path = if let Some(stripped) = raw_path.strip_prefix('/') {
                    Self::normalize_jar_resource_path(stripped)
                } else {
                    let pkg_prefix = receiver
                        .and_then(|id| heap.get_field(id, "name").as_object().ok().flatten())
                        .and_then(|id| heap.get_string_utf8(id))
                        .map(|name| {
                            let norm = name.replace('.', "/");
                            if let Some(idx) = norm.rfind('/') {
                                norm[..idx].to_string()
                            } else {
                                String::new()
                            }
                        })
                        .unwrap_or_default();

                    let combined = if pkg_prefix.is_empty() {
                        raw_path.clone()
                    } else {
                        format!("{}/{}", pkg_prefix, raw_path)
                    };
                    Self::normalize_jar_resource_path(&combined)
                };

                let entry_data = jar
                    .get_entry(&canonical_path)
                    .or_else(|| jar.get_entry(&raw_path));

                if let Some(entry_data) = entry_data {
                    let byte_arr = heap.alloc_array(ArrayData::Byte(
                        entry_data.iter().map(|&b| b as i8).collect(),
                    ));
                    let stream_id = heap.alloc_instance("java/io/ByteArrayInputStream");
                    heap.set_field(stream_id, "buf", JavaValue::Object(Some(byte_arr)));
                    heap.set_field(stream_id, "count", JavaValue::Int(entry_data.len() as i32));
                    heap.set_field(stream_id, "pos", JavaValue::Int(0));
                    heap.set_field(stream_id, "mark", JavaValue::Int(0));
                    return Some(Ok(Some(JavaValue::Object(Some(stream_id)))));
                }
            }
            return Some(Ok(Some(JavaValue::NULL)));
        }

        if method_name == "getAppProperty" {
            let key_id = args.first().and_then(|v| v.as_object().ok()).flatten();
            let key = key_id
                .and_then(|id| heap.get_string_utf8(id))
                .unwrap_or_default();
            if let Some(val) = context.get_app_property(&key) {
                let val_id = heap.alloc_string(val);
                return Some(Ok(Some(JavaValue::Object(Some(val_id)))));
            }
            if std::env::var_os("J2ME_DEBUG_PROPS").is_some() {
                eprintln!("[PROP] MISSING key='{}'", key);
            }
            return Some(Ok(Some(JavaValue::NULL)));
        }

        // 4. java/lang/Class
        if cls == "java/lang/Class" {
            match method_name {
                "getName" => {
                    let name = receiver
                        .and_then(|id| heap.get_field(id, "name").as_object().ok().flatten())
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_else(|| cls.to_string());
                    let binary_name = if name.starts_with('[') {
                        // Array descriptor: replace internal slashes with dots in class reference,
                        // e.g. "[Ljava/lang/String;" -> "[Ljava.lang.String;", "[B" -> "[B"
                        name.replace('/', ".")
                    } else {
                        name.replace('/', ".")
                    };
                    let name_id = heap.alloc_string(&binary_name);
                    return Some(Ok(Some(JavaValue::Object(Some(name_id)))));
                }
                "forName" => {
                    let Some(str_id) = args.first().and_then(|v| v.as_object().ok()).flatten()
                    else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                    };
                    let cls_name = heap.get_string_utf8(str_id).unwrap_or_default();
                    let norm = cls_name.replace('.', "/");
                    let array_elem = if norm.starts_with('[') {
                        let elem = norm.trim_start_matches('[');
                        if elem.starts_with('L') && elem.ends_with(';') && elem.len() > 2 {
                            Some(&elem[1..elem.len() - 1])
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    let mut exists = !norm.is_empty()
                        && (class_loader.has_known_class(&norm)
                            || array_elem
                                .is_some_and(|e| class_loader.has_known_class(e))
                            || ClassLoader::is_supported_platform_class(&norm));

                    if !exists && !norm.is_empty() {
                        if let Some(load_name) =
                            array_elem.or((!norm.starts_with('[')).then_some(norm.as_str()))
                        {
                            let entry_path = format!("{}.class", load_name);
                            let raw_bytes = context
                                .jar
                                .as_ref()
                                .and_then(|jar| jar.get_entry(&entry_path).map(|b| b.to_vec()));
                            if let Some(bytes) = raw_bytes {
                                if let Ok(cf) =
                                    j2me_core::classfile::class_file::ClassFile::parse(&bytes)
                                {
                                    class_loader.define_class(cf);
                                    exists = true;
                                }
                            }
                        }
                    }

                    if !exists {
                        let exc = heap.alloc_instance("java/lang/ClassNotFoundException");
                        let msg_id = heap.alloc_string(&cls_name);
                        heap.set_field(exc, "detailMessage", JavaValue::Object(Some(msg_id)));
                        return Some(Err(format!("EXC:java/lang/ClassNotFoundException:{}", exc.0)));
                    }

                    if norm.starts_with('[') {
                        let cls_obj = class_loader.get_or_create_class_object(heap, &norm);
                        return Some(Ok(Some(JavaValue::Object(Some(cls_obj)))));
                    }

                    let owner_tid = scheduler
                        .threads
                        .get(thread_idx)
                        .map(|t| t.id.0)
                        .unwrap_or(0);
                    match j2me_core::vm::interpreter::Interpreter::prepare_clinit_frames(
                        owner_tid,
                        class_loader,
                        &norm,
                    ) {
                        j2me_core::vm::interpreter::ClinitPrep::Erroneous => {
                            let exc = heap.alloc_instance("java/lang/NoClassDefFoundError");
                            let msg_id = heap.alloc_string(&cls_name);
                            heap.set_field(exc, "detailMessage", JavaValue::Object(Some(msg_id)));
                            return Some(Err(format!("EXC:java/lang/NoClassDefFoundError:{}", exc.0)));
                        }
                        j2me_core::vm::interpreter::ClinitPrep::YieldWait => {
                            if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                                if let Some(caller) = t.current_frame_mut() {
                                    caller.push(JavaValue::Object(Some(str_id)));
                                    if caller.pc > 0 {
                                        caller.pc -= 1;
                                    }
                                }
                                t.on_yield();
                                t.state = ThreadState::Ready;
                            }
                            return Some(Ok(None));
                        }
                        j2me_core::vm::interpreter::ClinitPrep::Frames(frames) => {
                            let cls_obj = class_loader.get_or_create_class_object(heap, &norm);
                            if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                                if let Some(caller) = t.current_frame_mut() {
                                    caller.push(JavaValue::Object(Some(cls_obj)));
                                }
                                t.call_stack.extend(frames);
                                return Some(Ok(None));
                            }
                            return Some(Ok(Some(JavaValue::Object(Some(cls_obj)))));
                        }
                        j2me_core::vm::interpreter::ClinitPrep::Ready => {
                            let cls_obj = class_loader.get_or_create_class_object(heap, &norm);
                            return Some(Ok(Some(JavaValue::Object(Some(cls_obj)))));
                        }
                    }
                }
                "newInstance" => {
                    let Some(rec_id) = receiver else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                    };
                    let target_class = heap
                        .get_field(rec_id, "target_class")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .or_else(|| {
                            heap.get_field(rec_id, "name")
                                .as_object()
                                .ok()
                                .flatten()
                                .and_then(|id| heap.get_string_utf8(id))
                                .map(|s| s.replace('.', "/"))
                        })
                        .unwrap_or_else(|| "java/lang/Object".to_string());

                    let is_iface_or_abs = target_class.starts_with('[')
                        || is_builtin_interface(&target_class)
                        || class_loader.get_class(&target_class).is_some_and(|cf| {
                            cf.access_flags
                                & (j2me_core::classfile::class_file::ACC_INTERFACE
                                    | j2me_core::classfile::class_file::ACC_ABSTRACT)
                                != 0
                        });
                    if is_iface_or_abs {
                        let exc = heap.alloc_instance("java/lang/InstantiationException");
                        let msg_id = heap.alloc_string(&target_class);
                        heap.set_field(exc, "detailMessage", JavaValue::Object(Some(msg_id)));
                        return Some(Err(format!("EXC:java/lang/InstantiationException:{}", exc.0)));
                    }

                    let owner_tid = scheduler
                        .threads
                        .get(thread_idx)
                        .map(|t| t.id.0)
                        .unwrap_or(0);
                    let clinit_frames =
                        match j2me_core::vm::interpreter::Interpreter::prepare_clinit_frames(
                            owner_tid,
                            class_loader,
                            &target_class,
                        ) {
                            j2me_core::vm::interpreter::ClinitPrep::Erroneous => {
                                let exc = heap.alloc_instance("java/lang/NoClassDefFoundError");
                                let msg_id = heap.alloc_string(&target_class);
                                heap.set_field(exc, "detailMessage", JavaValue::Object(Some(msg_id)));
                                return Some(Err(format!("EXC:java/lang/NoClassDefFoundError:{}", exc.0)));
                            }
                            j2me_core::vm::interpreter::ClinitPrep::YieldWait => {
                                if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                                    if let Some(caller) = t.current_frame_mut() {
                                        caller.push(JavaValue::Object(Some(rec_id)));
                                        if caller.pc > 0 {
                                            caller.pc -= 1;
                                        }
                                    }
                                    t.on_yield();
                                    t.state = ThreadState::Ready;
                                }
                                return Some(Ok(None));
                            }
                            j2me_core::vm::interpreter::ClinitPrep::Ready => Vec::new(),
                            j2me_core::vm::interpreter::ClinitPrep::Frames(frames) => frames,
                        };

                    let layout = class_loader.get_instance_layout(&target_class);
                    let new_id = if layout.is_empty() {
                        heap.alloc_instance(&target_class)
                    } else {
                        heap.alloc_instance_with_layout(&target_class, &layout)
                    };

                    let init_frame_opt = class_loader
                        .find_method(&target_class, "<init>", "()V")
                        .filter(|m| !m.is_native())
                        .map(|init_method| {
                            let mut new_frame = Frame::new(
                                target_class.clone(),
                                "<init>".to_string(),
                                "()V".to_string(),
                                Arc::clone(&init_method.instructions),
                                init_method.max_locals,
                                init_method.max_stack,
                                init_method.exception_table.clone(),
                                Arc::clone(&init_method.pc_map),
                            )
                            .with_method_id(init_method.method_id);
                            new_frame.set_local(0, JavaValue::Object(Some(new_id)));
                            if init_method.is_synchronized() {
                                new_frame.sync_monitor = Some(new_id);
                            }
                            new_frame
                        });

                    if init_frame_opt.is_some() || !clinit_frames.is_empty() {
                        if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                            if let Some(caller_frame) = t.current_frame_mut() {
                                caller_frame.push(JavaValue::Object(Some(new_id)));
                            }
                            if let Some(init_frame) = init_frame_opt {
                                t.call_stack.push(init_frame);
                            }
                            t.call_stack.extend(clinit_frames);
                            return Some(Ok(None));
                        }
                    }
                    return Some(Ok(Some(JavaValue::Object(Some(new_id)))));
                }
                "isInstance" => {
                    let Some(obj_id) = args.first().and_then(|v| v.as_object().ok()).flatten()
                    else {
                        return Some(Ok(Some(JavaValue::Int(0))));
                    };
                    let target_cls = receiver
                        .and_then(|id| {
                            heap.get_field(id, "target_class")
                                .as_object()
                                .ok()
                                .flatten()
                        })
                        .and_then(|id| heap.get_string_utf8(id))
                        .or_else(|| {
                            receiver
                                .and_then(|id| heap.get_field(id, "name").as_object().ok().flatten())
                                .and_then(|id| heap.get_string_utf8(id))
                                .map(|s| s.replace('.', "/"))
                        })
                        .unwrap_or_else(|| "java/lang/Object".to_string());
                    let is_inst = j2me_core::vm::interpreter::Interpreter::check_object_is_instance(
                        heap,
                        class_loader,
                        obj_id,
                        &target_cls,
                    );
                    return Some(Ok(Some(JavaValue::Int(if is_inst { 1 } else { 0 }))));
                }
                "isAssignableFrom" => {
                    let Some(other_cls_obj) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                    };
                    let resolve_cls_name = |cid: ObjectId| -> String {
                        heap.get_field(cid, "target_class")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|id| heap.get_string_utf8(id))
                            .or_else(|| {
                                heap.get_field(cid, "name")
                                    .as_object()
                                    .ok()
                                    .flatten()
                                    .and_then(|id| heap.get_string_utf8(id))
                                    .map(|s| s.replace('.', "/"))
                            })
                            .unwrap_or_else(|| "java/lang/Object".to_string())
                    };
                    let self_cls = receiver
                        .map(resolve_cls_name)
                        .unwrap_or_else(|| "java/lang/Object".to_string());
                    let other_cls = resolve_cls_name(other_cls_obj);
                    let assignable = if other_cls.starts_with('[') {
                        class_loader.is_array_assignable_to(&other_cls, &self_cls)
                    } else if self_cls.starts_with('[') {
                        false
                    } else {
                        class_loader.is_instance_of(&other_cls, &self_cls)
                    };
                    return Some(Ok(Some(JavaValue::Int(if assignable { 1 } else { 0 }))));
                }
                "isInterface" => {
                    let self_cls = receiver
                        .and_then(|id| {
                            heap.get_field(id, "target_class")
                                .as_object()
                                .ok()
                                .flatten()
                        })
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let is_iface = class_loader
                        .get_class(&self_cls)
                        .map(|cf| {
                            cf.access_flags & j2me_core::classfile::class_file::ACC_INTERFACE != 0
                        })
                        .unwrap_or_else(|| is_builtin_interface(&self_cls));
                    return Some(Ok(Some(JavaValue::Int(if is_iface { 1 } else { 0 }))));
                }
                "isArray" => {
                    let self_cls = receiver
                        .and_then(|id| {
                            heap.get_field(id, "target_class")
                                .as_object()
                                .ok()
                                .flatten()
                        })
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    return Some(Ok(Some(JavaValue::Int(
                        if self_cls.starts_with('[') { 1 } else { 0 },
                    ))));
                }
                _ => {}
            }
        }

        // 5. java/lang/Throwable
        if cls == "java/lang/Throwable" || class_loader.is_instance_of(&cls, "java/lang/Throwable")
        {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        if let Some(msg) = args.first() {
                            heap.set_field(r_id, "detailMessage", *msg);
                        }
                    }
                    return Some(Ok(None));
                }
                "getMessage" => {
                    let msg = receiver.and_then(|r| {
                        heap.get_field(r, "detailMessage")
                            .as_object()
                            .ok()
                            .flatten()
                    });
                    return Some(Ok(Some(JavaValue::Object(msg))));
                }
                "toString" => {
                    let cls_opt = receiver.and_then(|r| {
                        if let Some(ObjectData::Instance(inst)) = heap.get(r) {
                            Some(inst.class_name.clone())
                        } else {
                            None
                        }
                    });
                    let msg = cls_opt.map(|c| heap.alloc_string(&c));
                    return Some(Ok(Some(JavaValue::Object(msg))));
                }
                "printStackTrace" => {
                    let exc_info = receiver.and_then(|r| {
                        if let Some(ObjectData::Instance(inst)) = heap.get(r) {
                            Some(format!("{}: {:?}", inst.class_name, inst.fields))
                        } else {
                            None
                        }
                    });
                    eprintln!("[GUEST printStackTrace] {:?}", exc_info);
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        // 6. java/lang/Thread
        if cls == "java/lang/Thread" || class_loader.is_instance_of(&cls, "java/lang/Thread") {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let existing_prio = heap.get_field(r_id, "priority").as_int().unwrap_or(0);
                        if !(1..=10).contains(&existing_prio) {
                            let inherited_prio = scheduler
                                .threads
                                .get(thread_idx)
                                .map(|t| t.priority)
                                .unwrap_or(5)
                                .clamp(1, 10);
                            heap.set_field(r_id, "priority", JavaValue::Int(inherited_prio));
                        }
                        if let Some(arg0) = args.first() {
                            if let Ok(Some(obj_id)) = arg0.as_object() {
                                let is_string = matches!(
                                    heap.get(obj_id),
                                    Some(ObjectData::String(_))
                                ) || matches!(
                                    heap.get(obj_id),
                                    Some(ObjectData::Instance(i)) if i.class_name == "java/lang/String"
                                );
                                if is_string {
                                    heap.set_field(r_id, "name", *arg0);
                                } else {
                                    heap.set_field(r_id, "target", *arg0);
                                }
                            }
                        }
                        if let Some(arg1) = args.get(1) {
                            if let Ok(Some(obj_id)) = arg1.as_object() {
                                let is_string = matches!(
                                    heap.get(obj_id),
                                    Some(ObjectData::String(_))
                                ) || matches!(
                                    heap.get(obj_id),
                                    Some(ObjectData::Instance(i)) if i.class_name == "java/lang/String"
                                );
                                if is_string {
                                    heap.set_field(r_id, "name", *arg1);
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "start" => {
                    if let Some(r_id) = receiver {
                        let target_obj = heap
                            .get_field(r_id, "target")
                            .as_object()
                            .ok()
                            .flatten()
                            .unwrap_or(r_id);
                        let target_cls =
                            if let Some(ObjectData::Instance(inst)) = heap.get(target_obj) {
                                inst.class_name.clone()
                            } else {
                                "java/lang/Runnable".to_string()
                            };

                        if let Some(run_m) = class_loader.find_method(&target_cls, "run", "()V") {
                            let mut run_frame = Frame::new(
                                target_cls.to_string(),
                                "run".to_string(),
                                "()V".to_string(),
                                Arc::clone(&run_m.instructions),
                                run_m.max_locals,
                                run_m.max_stack,
                                run_m.exception_table.clone(),
                                Arc::clone(&run_m.pc_map),
                            )
                            .with_method_id(run_m.method_id);
                            run_frame.set_local(0, JavaValue::Object(Some(target_obj)));
                            if run_m.is_synchronized() {
                                run_frame.sync_monitor = Some(target_obj);
                            }
                            let thread_name = heap
                                .get_field(r_id, "name")
                                .as_object()
                                .ok()
                                .flatten()
                                .and_then(|sid| heap.get_string_utf8(sid))
                                .unwrap_or_else(|| format!("{}-run", target_cls));
                            let new_tid = scheduler.spawn(&thread_name, run_frame, Some(r_id));
                            let heap_prio = heap.get_field(r_id, "priority").as_int().unwrap_or(0);
                            let effective_prio = if (1..=10).contains(&heap_prio) {
                                heap_prio
                            } else {
                                scheduler
                                    .threads
                                    .get(thread_idx)
                                    .map(|t| t.priority)
                                    .unwrap_or(5)
                                    .clamp(1, 10)
                            };
                            if let Some(spawned) =
                                scheduler.threads.iter_mut().find(|t| t.id == new_tid)
                            {
                                spawned.priority = effective_prio;
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "run" => {
                    if let Some(r_id) = receiver {
                        if let Some(target_obj) = heap.get_field(r_id, "target").as_object().ok().flatten() {
                            if target_obj != r_id {
                                let target_cls =
                                    if let Some(ObjectData::Instance(inst)) = heap.get(target_obj) {
                                        inst.class_name.clone()
                                    } else {
                                        "java/lang/Runnable".to_string()
                                    };
                                if let Some(run_m) = class_loader.find_method(&target_cls, "run", "()V") {
                                    let mut run_frame = Frame::new(
                                        target_cls,
                                        "run".to_string(),
                                        "()V".to_string(),
                                        Arc::clone(&run_m.instructions),
                                        run_m.max_locals,
                                        run_m.max_stack,
                                        run_m.exception_table.clone(),
                                        Arc::clone(&run_m.pc_map),
                                    )
                                    .with_method_id(run_m.method_id);
                                    run_frame.set_local(0, JavaValue::Object(Some(target_obj)));
                                    if run_m.is_synchronized() {
                                        run_frame.sync_monitor = Some(target_obj);
                                    }
                                    if let Some(th) = scheduler.threads.get_mut(thread_idx) {
                                        th.call_stack.push(run_frame);
                                    }
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "sleep" => {
                    let ms = args
                        .first()
                        .and_then(|v| match v {
                            JavaValue::Long(l) => Some(*l),
                            JavaValue::Int(i) => Some(*i as i64),
                            _ => v.as_long().ok(),
                        })
                        .unwrap_or(0);
                    if ms < 0 {
                        let exc_id = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Some(Err(format!(
                            "EXC:java/lang/IllegalArgumentException:{}",
                            exc_id.0
                        )));
                    }
                    if std::env::var_os("J2ME_DEBUG_THREADS").is_some() {
                        eprintln!(
                            "[THREAD SLEEP] thread={} ms={}",
                            scheduler
                                .threads
                                .get(thread_idx)
                                .map(|t| t.name.as_str())
                                .unwrap_or("?"),
                            ms
                        );
                    }
                    if ms <= 15 && context.repaints_this_tick >= context.max_repaints_per_tick {
                        context.tick_budget_exhausted = true;
                    }
                    if ms > 0 && thread_idx < scheduler.threads.len() {
                        scheduler.threads[thread_idx].consecutive_yields = 0;
                        scheduler.threads[thread_idx].state = ThreadState::Sleeping {
                            wake_time_ms: scheduler.current_time_ms + ms as u64,
                        };
                    } else if thread_idx < scheduler.threads.len() {
                        scheduler.threads[thread_idx].on_yield();
                        scheduler.threads[thread_idx].state = ThreadState::Ready;
                        if scheduler.threads[thread_idx].yield_count_in_frame >= 4 {
                            context.tick_budget_exhausted = true;
                        }
                    }
                    return Some(Ok(None));
                }
                "yield" => {
                    if thread_idx < scheduler.threads.len() {
                        scheduler.threads[thread_idx].on_yield();
                        scheduler.threads[thread_idx].state = ThreadState::Ready;
                        if scheduler.threads[thread_idx].yield_count_in_frame >= 4 {
                            context.tick_budget_exhausted = true;
                        }
                    }
                    if context.repaints_this_tick >= context.max_repaints_per_tick {
                        context.tick_budget_exhausted = true;
                    }
                    return Some(Ok(None));
                }
                "isAlive" => {
                    let alive = receiver
                        .map(|rid| {
                            scheduler.threads.iter().any(|t| {
                                (t.java_thread_obj == Some(rid)
                                    || heap.get_field(rid, "target").as_object().ok().flatten()
                                        == t.java_thread_obj)
                                    && t.state != ThreadState::Terminated
                            })
                        })
                        .unwrap_or(false);
                    return Some(Ok(Some(JavaValue::Int(if alive { 1 } else { 0 }))));
                }
                "join" => {
                    if let Some(target_rid) = receiver {
                        let is_target_alive = scheduler.threads.iter().any(|t| {
                            (t.java_thread_obj == Some(target_rid)
                                || heap.get_field(target_rid, "target").as_object().ok().flatten()
                                    == t.java_thread_obj)
                                && t.state != ThreadState::Terminated
                                && t.id != scheduler.threads[thread_idx].id
                        });
                        if is_target_alive {
                            let timeout_ms = args
                                .first()
                                .and_then(|v| match v {
                                    JavaValue::Long(l) => Some(*l as u64),
                                    JavaValue::Int(i) => Some(*i as u64),
                                    _ => None,
                                })
                                .filter(|&t| t > 0)
                                .unwrap_or(5000);
                            let total_inst = scheduler.total_instructions();
                            let wake_ms = scheduler.current_time_ms + timeout_ms;
                            if let Some(cur) = scheduler.threads.get_mut(thread_idx) {
                                cur.wait_start_instructions = total_inst;
                                cur.state = ThreadState::Waiting {
                                    monitor: Some(target_rid),
                                    timeout_wake_ms: Some(wake_ms),
                                    saved_recursion: 0,
                                };
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "setPriority" => {
                    let prio = args.first().and_then(|v| v.as_int().ok()).unwrap_or(5);
                    if !(1..=10).contains(&prio) {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                    }
                    if let Some(rid) = receiver {
                        heap.set_field(rid, "priority", JavaValue::Int(prio));
                        for t in &mut scheduler.threads {
                            if t.java_thread_obj == Some(rid) {
                                t.priority = prio;
                            }
                        }
                    } else if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                        t.priority = prio;
                    }
                    return Some(Ok(None));
                }
                "getPriority" => {
                    if let Some(rid) = receiver {
                        if let Some(t) = scheduler
                            .threads
                            .iter()
                            .find(|t| t.java_thread_obj == Some(rid))
                        {
                            return Some(Ok(Some(JavaValue::Int(t.priority))));
                        }
                        let field_p = heap.get_field(rid, "priority").as_int().unwrap_or(0);
                        if (1..=10).contains(&field_p) {
                            return Some(Ok(Some(JavaValue::Int(field_p))));
                        }
                    }
                    let fallback = scheduler
                        .threads
                        .get(thread_idx)
                        .map(|t| t.priority)
                        .unwrap_or(5);
                    return Some(Ok(Some(JavaValue::Int(fallback))));
                }
                "getName" => {
                    let name = if let Some(rid) = receiver {
                        if let Some(t) = scheduler
                            .threads
                            .iter()
                            .find(|t| t.java_thread_obj == Some(rid))
                        {
                            t.name.clone()
                        } else if let Some(s) = heap
                            .get_field(rid, "name")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|sid| heap.get_string_utf8(sid))
                        {
                            s
                        } else {
                            "Thread".to_string()
                        }
                    } else {
                        scheduler
                            .threads
                            .get(thread_idx)
                            .map(|t| t.name.clone())
                            .unwrap_or_else(|| "Thread".to_string())
                    };
                    let s_id = heap.alloc_string(&name);
                    return Some(Ok(Some(JavaValue::Object(Some(s_id)))));
                }
                "setName" => {
                    if let Some(new_name) = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                    {
                        if let Some(rid) = receiver {
                            let s_id = heap.alloc_string(&new_name);
                            heap.set_field(rid, "name", JavaValue::Object(Some(s_id)));
                            for t in &mut scheduler.threads {
                                if t.java_thread_obj == Some(rid) {
                                    t.name = new_name.clone();
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "activeCount" => {
                    let active = scheduler
                        .threads
                        .iter()
                        .filter(|t| t.is_alive())
                        .count() as i32;
                    return Some(Ok(Some(JavaValue::Int(active.max(1)))));
                }
                "interrupt" => {
                    if let Some(rid) = receiver {
                        for t in &mut scheduler.threads {
                            if t.java_thread_obj == Some(rid)
                                && matches!(t.state, ThreadState::Sleeping { .. })
                            {
                                t.state = ThreadState::Ready;
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "currentThread" => {
                    let t_id = if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                        if let Some(obj) = t.java_thread_obj {
                            obj
                        } else {
                            let new_th = heap.alloc_instance("java/lang/Thread");
                            t.java_thread_obj = Some(new_th);
                            new_th
                        }
                    } else {
                        heap.alloc_instance("java/lang/Thread")
                    };
                    return Some(Ok(Some(JavaValue::Object(Some(t_id)))));
                }
                _ => {}
            }
        }

        // 6. java/lang/Math
        if cls == "java/lang/Math" {
            match method_name {
                "sin" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Double(a.sin()))));
                }
                "cos" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Double(a.cos()))));
                }
                "tan" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Double(a.tan()))));
                }
                "sqrt" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Double(a.sqrt()))));
                }
                "toRadians" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Double(a.to_radians()))));
                }
                "toDegrees" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Double(a.to_degrees()))));
                }
                "ceil" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Double(a.ceil()))));
                }
                "floor" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Double(a.floor()))));
                }
                "abs" => {
                    if let Ok(i) = args[0].as_int() {
                        return Some(Ok(Some(JavaValue::Int(i.wrapping_abs()))));
                    }
                    if let Ok(l) = args[0].as_long() {
                        return Some(Ok(Some(JavaValue::Long(l.wrapping_abs()))));
                    }
                    if let Ok(f) = args[0].as_float() {
                        return Some(Ok(Some(JavaValue::Float(f.abs()))));
                    }
                    if let Ok(d) = args[0].as_double() {
                        return Some(Ok(Some(JavaValue::Double(d.abs()))));
                    }
                }
                "min" => {
                    if let (Ok(a), Ok(b)) = (args[0].as_int(), args[1].as_int()) {
                        return Some(Ok(Some(JavaValue::Int(a.min(b)))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_long(), args[1].as_long()) {
                        return Some(Ok(Some(JavaValue::Long(a.min(b)))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_float(), args[1].as_float()) {
                        return Some(Ok(Some(JavaValue::Float(a.min(b)))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_double(), args[1].as_double()) {
                        return Some(Ok(Some(JavaValue::Double(a.min(b)))));
                    }
                }
                "max" => {
                    if let (Ok(a), Ok(b)) = (args[0].as_int(), args[1].as_int()) {
                        return Some(Ok(Some(JavaValue::Int(a.max(b)))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_long(), args[1].as_long()) {
                        return Some(Ok(Some(JavaValue::Long(a.max(b)))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_float(), args[1].as_float()) {
                        return Some(Ok(Some(JavaValue::Float(a.max(b)))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_double(), args[1].as_double()) {
                        return Some(Ok(Some(JavaValue::Double(a.max(b)))));
                    }
                }
                _ => {}
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn dummy_frame() -> Frame {
        Frame::new(
            "Test".to_string(),
            "run".to_string(),
            "()V".to_string(),
            Arc::new(Vec::new()),
            1,
            1,
            Vec::new(),
            Arc::new(HashMap::new()),
        )
    }

    #[test]
    fn thread_init_string_sets_name_not_target() {
        let mut heap = Heap::new();
        let mut loader = ClassLoader::new();
        let mut scheduler = Scheduler::default();
        let mut context = VmContext::new(240, 320, 44100);
        scheduler.spawn("main", dummy_frame(), None);

        let th = heap.alloc_instance("java/lang/Thread");
        let name_str = heap.alloc_string("Worker-1");
        let res = NativeBridge::dispatch_cldc_core(
            "java/lang/Thread",
            "java/lang/Thread",
            "<init>",
            "(Ljava/lang/String;)V",
            Some(th),
            &[JavaValue::Object(Some(name_str))],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(matches!(res, Some(Ok(None))));
        assert_eq!(heap.get_field(th, "target").as_object().ok().flatten(), None);
        assert_eq!(
            heap.get_field(th, "name")
                .as_object()
                .ok()
                .flatten()
                .and_then(|id| heap.get_string_utf8(id))
                .as_deref(),
            Some("Worker-1")
        );

        let th2 = heap.alloc_instance("java/lang/Thread");
        let runnable = heap.alloc_instance("MyRunnable");
        let name_str2 = heap.alloc_string("Worker-2");
        let res2 = NativeBridge::dispatch_cldc_core(
            "java/lang/Thread",
            "java/lang/Thread",
            "<init>",
            "(Ljava/lang/Runnable;Ljava/lang/String;)V",
            Some(th2),
            &[
                JavaValue::Object(Some(runnable)),
                JavaValue::Object(Some(name_str2)),
            ],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(matches!(res2, Some(Ok(None))));
        assert_eq!(
            heap.get_field(th2, "target").as_object().ok().flatten(),
            Some(runnable)
        );
        assert_eq!(
            heap.get_field(th2, "name")
                .as_object()
                .ok()
                .flatten()
                .and_then(|id| heap.get_string_utf8(id))
                .as_deref(),
            Some("Worker-2")
        );
    }

    #[test]
    fn math_abs_min_value_wraps_without_panic() {
        let mut heap = Heap::new();
        let mut loader = ClassLoader::new();
        let mut scheduler = Scheduler::default();
        let mut context = VmContext::new(240, 320, 44100);

        let res_i32 = NativeBridge::dispatch_cldc_core(
            "java/lang/Math",
            "java/lang/Math",
            "abs",
            "(I)I",
            None,
            &[JavaValue::Int(i32::MIN)],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_i32, Some(Ok(Some(JavaValue::Int(i32::MIN)))));

        let res_i64 = NativeBridge::dispatch_cldc_core(
            "java/lang/Math",
            "java/lang/Math",
            "abs",
            "(J)J",
            None,
            &[JavaValue::Long(i64::MIN)],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_i64, Some(Ok(Some(JavaValue::Long(i64::MIN)))));
    }

    #[test]
    fn string_buffer_to_string_sets_shared_for_cow() {
        let mut heap = Heap::new();
        let mut loader = ClassLoader::new();
        let mut scheduler = Scheduler::default();
        let mut context = VmContext::new(240, 320, 44100);

        let sb = heap.alloc_instance("java/lang/StringBuffer");
        let init_str = heap.alloc_string("hello");
        let _ = NativeBridge::dispatch(
            "java/lang/StringBuffer",
            "<init>",
            "(Ljava/lang/String;)V",
            Some(sb),
            &[JavaValue::Object(Some(init_str))],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );

        let snap_res = NativeBridge::dispatch_cldc_core(
            "java/lang/StringBuffer",
            "java/lang/StringBuffer",
            "toString",
            "()Ljava/lang/String;",
            Some(sb),
            &[],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        let snap_id = match snap_res {
            Some(Ok(Some(JavaValue::Object(Some(id))))) => id,
            other => panic!("unexpected toString result: {:?}", other),
        };
        assert_eq!(heap.get_field(sb, "shared").as_int(), Ok(1));

        let world = heap.alloc_string(" world");
        let _ = NativeBridge::dispatch(
            "java/lang/StringBuffer",
            "append",
            "(Ljava/lang/String;)Ljava/lang/StringBuffer;",
            Some(sb),
            &[JavaValue::Object(Some(world))],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );

        assert_eq!(heap.get_string_utf8(snap_id).as_deref(), Some("hello"));
        let after_id = NativeBridge::string_buffer_to_string(&mut heap, sb);
        assert_eq!(
            heap.get_string_utf8(after_id).as_deref(),
            Some("hello world")
        );
    }

    #[test]
    fn thread_join_records_wait_start_instructions() {
        let mut heap = Heap::new();
        let mut loader = ClassLoader::new();
        let mut scheduler = Scheduler::default();
        let mut context = VmContext::new(240, 320, 44100);

        let main_obj = heap.alloc_instance("java/lang/Thread");
        let worker_obj = heap.alloc_instance("java/lang/Thread");
        scheduler.spawn("main", dummy_frame(), Some(main_obj));
        scheduler.spawn("worker", dummy_frame(), Some(worker_obj));
        scheduler.threads[0].instructions_executed = 123_456;
        scheduler.threads[1].instructions_executed = 50_000;
        let expected_total = scheduler.total_instructions();

        let res = NativeBridge::dispatch_cldc_core(
            "java/lang/Thread",
            "java/lang/Thread",
            "join",
            "()V",
            Some(worker_obj),
            &[],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(matches!(res, Some(Ok(None))));
        assert_eq!(scheduler.threads[0].wait_start_instructions, expected_total);
        assert!(matches!(
            scheduler.threads[0].state,
            ThreadState::Waiting {
                monitor: Some(m),
                ..
            } if m == worker_obj
        ));
    }
}
