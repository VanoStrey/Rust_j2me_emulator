use crate::bridge::context::{
    FormState, GraphicsTarget, ListElement, ListState, StringItemState, TextBoxState,
    TiledLayerState, VmContext,
};
use crate::midp::lcdui::font::FontSpec;
use crate::midp::lcdui::image::{make_rgba, unpack_rgba, Image};
use crate::nokia::direct_graphics::DirectGraphics;
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::green_thread::ThreadState;
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;
use j2me_core::vm::frame::Frame;
use std::sync::Arc;

#[derive(Debug, PartialEq, Eq)]
pub enum ArrayCopyError {
    NullPointer,
    IndexOutOfBounds,
    ArrayStore,
}

#[inline]
fn graphics_target_name(target: GraphicsTarget) -> &'static str {
    match target {
        GraphicsTarget::Display => "Display",
        GraphicsTarget::GameCanvas(_) => "GameCanvas",
        GraphicsTarget::Image(_) => "Image",
    }
}

#[inline]
fn is_builtin_interface(cls: &str) -> bool {
    matches!(
        cls,
        "java/lang/Runnable"
            | "java/util/Enumeration"
            | "java/io/DataInput"
            | "java/io/DataOutput"
            | "javax/microedition/lcdui/CommandListener"
            | "javax/microedition/lcdui/ItemStateListener"
            | "javax/microedition/lcdui/ItemCommandListener"
            | "com/nokia/mid/ui/DirectGraphics"
            | "javax/microedition/media/Player"
            | "javax/microedition/media/Control"
            | "javax/microedition/media/PlayerListener"
            | "javax/microedition/media/control/VolumeControl"
            | "javax/microedition/media/control/ToneControl"
            | "javax/microedition/rms/RecordEnumeration"
            | "javax/microedition/rms/RecordFilter"
            | "javax/microedition/rms/RecordComparator"
            | "javax/microedition/rms/RecordListener"
            | "javax/microedition/io/Connection"
            | "javax/microedition/io/InputConnection"
            | "javax/microedition/io/OutputConnection"
            | "javax/microedition/io/StreamConnection"
            | "javax/microedition/io/ContentConnection"
            | "javax/microedition/io/HttpConnection"
            | "javax/microedition/io/SocketConnection"
    )
}

#[inline]
pub(crate) fn with_graphics_target_mut<F>(context: &mut VmContext, target: GraphicsTarget, f: F)
where
    F: FnOnce(&mut [u32]),
{
    match target {
        GraphicsTarget::Display => {
            f(&mut context.framebuffer);
            context.screen_dirty = true;
        }
        GraphicsTarget::Image(t_id) => {
            if let Some(img) = context.images.get_mut(&t_id) {
                f(&mut img.pixels);
            }
        }
        GraphicsTarget::GameCanvas(c_id) => {
            if let Some(buf) = context.game_canvas_buffers.get_mut(&c_id) {
                f(buf);
            }
        }
    }
}

#[inline]
pub(crate) fn with_graphics_target_ref<F, R>(
    context: &VmContext,
    target: GraphicsTarget,
    f: F,
) -> Option<R>
where
    F: FnOnce(&[u32]) -> R,
{
    match target {
        GraphicsTarget::Display => Some(f(&context.framebuffer)),
        GraphicsTarget::Image(t_id) => context.images.get(&t_id).map(|img| f(&img.pixels)),
        GraphicsTarget::GameCanvas(c_id) => {
            context.game_canvas_buffers.get(&c_id).map(|buf| f(buf))
        }
    }
}

pub struct NativeBridge;

impl NativeBridge {
    pub fn object_to_java_string(heap: &Heap, oid: ObjectId) -> String {
        if let Some(s) = heap.get_string_utf8(oid) {
            s
        } else if let Some(ObjectData::Instance(inst)) = heap.get(oid) {
            if inst.class_name == "java/lang/StringBuffer"
                || inst.class_name == "java/lang/StringBuilder"
            {
                let sid = heap.get_field(oid, "str").as_object().ok().flatten();
                sid.and_then(|id| heap.get_string_utf8(id))
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Integer" {
                heap.get_field(oid, "value")
                    .as_int()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Long" {
                heap.get_field(oid, "value")
                    .as_long()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Boolean" {
                heap.get_field(oid, "value")
                    .as_int()
                    .map(|v| if v != 0 { "true" } else { "false" })
                    .unwrap_or("false")
                    .to_string()
            } else if inst.class_name == "java/lang/Byte" || inst.class_name == "java/lang/Short" {
                heap.get_field(oid, "value")
                    .as_int()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Character" {
                heap.get_field(oid, "value")
                    .as_int()
                    .ok()
                    .and_then(|v| char::from_u32(v as u32))
                    .map(|c| c.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Float" {
                heap.get_field(oid, "value")
                    .as_float()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Double" {
                heap.get_field(oid, "value")
                    .as_double()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Class" {
                let name = heap
                    .get_field(oid, "name")
                    .as_object()
                    .ok()
                    .flatten()
                    .and_then(|id| heap.get_string_utf8(id))
                    .unwrap_or_else(|| "java.lang.Class".to_string());
                format!("class {}", name.replace('/', "."))
            } else {
                format!("{}@{:x}", inst.class_name.replace('/', "."), oid.0)
            }
        } else if let Some(ObjectData::Array(arr)) = heap.get(oid) {
            match arr {
                ArrayData::Boolean(_) => format!("[Z@{:x}", oid.0),
                ArrayData::Byte(_) => format!("[B@{:x}", oid.0),
                ArrayData::Char(_) => format!("[C@{:x}", oid.0),
                ArrayData::Short(_) => format!("[S@{:x}", oid.0),
                ArrayData::Int(_) => format!("[I@{:x}", oid.0),
                ArrayData::Long(_) => format!("[J@{:x}", oid.0),
                ArrayData::Float(_) => format!("[F@{:x}", oid.0),
                ArrayData::Double(_) => format!("[D@{:x}", oid.0),
                ArrayData::Reference(elements) => {
                    let elem_cls = elements
                        .iter()
                        .filter_map(|opt| *opt)
                        .find_map(|id| match heap.get(id) {
                            Some(ObjectData::Instance(i)) => Some(i.class_name.clone()),
                            Some(ObjectData::String(_)) => Some("java/lang/String".to_string()),
                            _ => None,
                        })
                        .unwrap_or_else(|| "java/lang/Object".to_string());
                    format!("[L{};@{:x}", elem_cls.replace('/', "."), oid.0)
                }
            }
        } else {
            format!("Object@{:x}", oid.0)
        }
    }

    pub fn normalize_jar_resource_path(path: &str) -> String {
        let mut segments = Vec::new();
        for seg in path.split('/') {
            if seg.is_empty() || seg == "." {
                continue;
            } else if seg == ".." {
                segments.pop();
            } else {
                segments.push(seg);
            }
        }
        segments.join("/")
    }

    pub fn validate_direct_graphics_bounds(
        offset: i32,
        scanlength: i32,
        width: i32,
        height: i32,
        arr_len: usize,
    ) -> bool {
        if offset < 0 {
            return false;
        }
        if width > 0 && height > 0 {
            let h_sub_1 = (height as i64) - 1;
            let w_sub_1 = (width as i64) - 1;
            let scan64 = scanlength as i64;
            let off64 = offset as i64;
            let stride_prod = match h_sub_1.checked_mul(scan64) {
                Some(p) => p,
                None => return false,
            };
            let last_start = match off64.checked_add(stride_prod) {
                Some(s) => s,
                None => return false,
            };
            let min_idx = off64.min(last_start);
            let max_start = off64.max(last_start);
            let max_idx = match max_start.checked_add(w_sub_1) {
                Some(m) => m,
                None => return false,
            };
            if min_idx < 0 || max_idx >= (arr_len as i64) {
                return false;
            }
        }
        true
    }

    pub fn validate_direct_graphics_byte_bounds(
        offset: i32,
        scanlength: i32,
        width: i32,
        height: i32,
        arr_len: usize,
        format: i32,
    ) -> bool {
        if offset < 0 {
            return false;
        }
        if width <= 0 || height <= 0 {
            return true;
        }
        if Self::validate_direct_graphics_bounds(offset, scanlength, width, height, arr_len) {
            return true;
        }
        let off = offset as usize;
        let w = width as usize;
        let h = height as usize;
        let scan = scanlength.max(0) as usize;
        match format {
            DirectGraphics::TYPE_BYTE_1_GRAY => {
                let bytes_needed_pixels = off + ((h - 1) * scan + w).div_ceil(8);
                let bytes_needed_bytes = off + (h - 1) * scan + w.div_ceil(8);
                bytes_needed_pixels <= arr_len || bytes_needed_bytes <= arr_len
            }
            DirectGraphics::TYPE_BYTE_1_GRAY_VERTICAL => {
                let bytes_needed = off + (h.div_ceil(8) - 1) * scan + w;
                bytes_needed <= arr_len
            }
            DirectGraphics::TYPE_BYTE_2_GRAY => {
                let bytes_needed = off + ((h - 1) * scan + w).div_ceil(4);
                bytes_needed <= arr_len
            }
            DirectGraphics::TYPE_BYTE_4_GRAY => {
                let bytes_needed = off + ((h - 1) * scan + w).div_ceil(2);
                bytes_needed <= arr_len
            }
            _ => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn dispatch(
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
    ) -> Result<Option<JavaValue>, String> {
        let cls = class_name.replace('.', "/");

        // 1. java/lang/System
        if cls == "java/lang/System" {
            match method_name {
                "currentTimeMillis" => {
                    return Ok(Some(JavaValue::Long(scheduler.current_time_ms as i64)));
                }
                "identityHashCode" => {
                    let id = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .map(|o| o.0 as i32)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(id)));
                }
                "gc" => {
                    return Ok(None);
                }
                "arraycopy" => match Self::handle_arraycopy(args, heap) {
                    Ok(()) => return Ok(None),
                    Err(ArrayCopyError::NullPointer) => {
                        let exc_id = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc_id.0));
                    }
                    Err(ArrayCopyError::IndexOutOfBounds) => {
                        let exc_id = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Err(format!(
                            "EXC:java/lang/IndexOutOfBoundsException:{}",
                            exc_id.0
                        ));
                    }
                    Err(ArrayCopyError::ArrayStore) => {
                        let exc_id = heap.alloc_instance("java/lang/ArrayStoreException");
                        return Err(format!("EXC:java/lang/ArrayStoreException:{}", exc_id.0));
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
                        return Ok(Some(JavaValue::Object(Some(str_id))));
                    }
                    let val: Option<&str> = match key.as_str() {
                        "microedition.platform" => Some("Nokia6230i/3.80"),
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
                        "com.nokia.mid.dateformat" => Some("dd.MM.yyyy"),
                        "com.nokia.mid.timeformat" => Some("HH:mm:ss"),
                        "com.nokia.network.access" => Some("true"),
                        _ => None,
                    };
                    if let Some(v) = val {
                        let str_id = heap.alloc_string(v);
                        return Ok(Some(JavaValue::Object(Some(str_id))));
                    }
                    if let Some(prop) = context.get_app_property(&key) {
                        let str_id = heap.alloc_string(prop);
                        return Ok(Some(JavaValue::Object(Some(str_id))));
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "exit" => return Ok(None),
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
                    return Ok(None);
                }
                "flush" | "close" | "write" => return Ok(None),
                "checkError" => return Ok(Some(JavaValue::Int(0))),
                // Fall through so Object methods (getClass, hashCode, equals, toString, wait/notify) dispatch normally.
                _ => {}
            }
        }

        // 2. java/lang/Runtime
        if cls == "java/lang/Runtime" {
            match method_name {
                "getRuntime" => {
                    let id = heap.alloc_instance("java/lang/Runtime");
                    return Ok(Some(JavaValue::Object(Some(id))));
                }
                "totalMemory" => return Ok(Some(JavaValue::Long(16 * 1024 * 1024))), // 16 MiB ceiling
                "freeMemory" => {
                    let used = heap
                        .estimated_bytes()
                        .saturating_add(context.native_pixel_bytes());
                    let total = 16usize * 1024 * 1024;
                    let free = total.saturating_sub(used).max(256 * 1024);
                    return Ok(Some(JavaValue::Long(free as i64)));
                }
                "gc" => return Ok(None),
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
                return Ok(None);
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
                return Ok(None);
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
                return Ok(Some(JavaValue::Object(Some(cls_obj))));
            }
            "hashCode" if args.is_empty() => {
                let code = receiver.map(|id| id.0 as i32).unwrap_or(0);
                return Ok(Some(JavaValue::Int(code)));
            }
            "equals" if args.len() == 1 => {
                let other = args[0].as_object().ok().flatten();
                let eq = Self::java_objects_equal(heap, receiver, other);
                return Ok(Some(JavaValue::Int(if eq { 1 } else { 0 })));
            }
            "toString" if args.is_empty() => {
                if cls == "java/lang/String" {
                    return Ok(Some(JavaValue::Object(receiver)));
                }
                if cls == "java/lang/StringBuffer" || cls == "java/lang/StringBuilder" {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let sid = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .unwrap_or(r_id);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                let s = if let Some(r_id) = receiver {
                    Self::object_to_java_string(heap, r_id)
                } else {
                    "null".to_string()
                };
                let sid = heap.alloc_string(&s);
                return Ok(Some(JavaValue::Object(Some(sid))));
            }
            "wait" => {
                let ms = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                if ms < 0 {
                    let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                    return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                }
                let m = match receiver {
                    Some(m) => m,
                    None => {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                    }
                };
                let tid = scheduler.threads[thread_idx].id;
                let wake_ms = if ms > 0 {
                    Some(scheduler.current_time_ms + ms as u64)
                } else {
                    None
                };
                if scheduler.wait_monitor(tid, m, wake_ms).is_err() {
                    eprintln!("[EXC] IllegalMonitorStateException on wait! tid={:?} m={:?} owner={:?}", tid, m, scheduler.get_monitor_owner(m));
                    let exc = heap.alloc_instance("java/lang/IllegalMonitorStateException");
                    return Err(format!(
                        "EXC:java/lang/IllegalMonitorStateException:{}",
                        exc.0
                    ));
                }
                return Ok(None);
            }
            "notify" => {
                let m = match receiver {
                    Some(m) => m,
                    None => {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                    }
                };
                let tid = scheduler.threads[thread_idx].id;
                if scheduler.notify_monitor(tid, m).is_err() {
                    eprintln!("[EXC] IllegalMonitorStateException on notify! tid={:?} m={:?} owner={:?}", tid, m, scheduler.get_monitor_owner(m));
                    let exc = heap.alloc_instance("java/lang/IllegalMonitorStateException");
                    return Err(format!(
                        "EXC:java/lang/IllegalMonitorStateException:{}",
                        exc.0
                    ));
                }
                return Ok(None);
            }
            "notifyAll" => {
                let m = match receiver {
                    Some(m) => m,
                    None => {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                    }
                };
                let tid = scheduler.threads[thread_idx].id;
                if scheduler.notify_all_monitor(tid, m).is_err() {
                    let exc = heap.alloc_instance("java/lang/IllegalMonitorStateException");
                    return Err(format!(
                        "EXC:java/lang/IllegalMonitorStateException:{}",
                        exc.0
                    ));
                }
                return Ok(None);
            }
            _ => {}
        }

        if method_name == "getResourceAsStream" {
            let path_id = args.first().and_then(|v| v.as_object().ok()).flatten();
            let raw_path = path_id
                .and_then(|id| heap.get_string_utf8(id))
                .unwrap_or_default();
            if raw_path.is_empty() {
                return Ok(Some(JavaValue::NULL));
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
                    return Ok(Some(JavaValue::Object(Some(stream_id))));
                }
            }
            return Ok(Some(JavaValue::NULL));
        }

        if method_name == "getAppProperty" {
            let key_id = args.first().and_then(|v| v.as_object().ok()).flatten();
            let key = key_id
                .and_then(|id| heap.get_string_utf8(id))
                .unwrap_or_default();
            if let Some(val) = context.get_app_property(&key) {
                let val_id = heap.alloc_string(val);
                return Ok(Some(JavaValue::Object(Some(val_id))));
            }
            if std::env::var_os("J2ME_DEBUG_PROPS").is_some() {
                eprintln!("[PROP] MISSING key='{}'", key);
            }
            return Ok(Some(JavaValue::NULL));
        }

        // 4. java/lang/Class
        if cls == "java/lang/Class" {
            match method_name {
                "getName" => {
                    let name = receiver
                        .and_then(|id| heap.get_field(id, "name").as_object().ok().flatten())
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_else(|| cls.clone());
                    let binary_name = if name.starts_with('[') {
                        // Array descriptor: replace internal slashes with dots in class reference,
                        // e.g. "[Ljava/lang/String;" -> "[Ljava.lang.String;", "[B" -> "[B"
                        name.replace('/', ".")
                    } else {
                        name.replace('/', ".")
                    };
                    let name_id = heap.alloc_string(&binary_name);
                    return Ok(Some(JavaValue::Object(Some(name_id))));
                }
                "forName" => {
                    let Some(str_id) = args.first().and_then(|v| v.as_object().ok()).flatten()
                    else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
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
                        return Err(format!("EXC:java/lang/ClassNotFoundException:{}", exc.0));
                    }

                    if norm.starts_with('[') {
                        let cls_obj = class_loader.get_or_create_class_object(heap, &norm);
                        return Ok(Some(JavaValue::Object(Some(cls_obj))));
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
                            return Err(format!("EXC:java/lang/NoClassDefFoundError:{}", exc.0));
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
                            return Ok(None);
                        }
                        j2me_core::vm::interpreter::ClinitPrep::Frames(frames) => {
                            let cls_obj = class_loader.get_or_create_class_object(heap, &norm);
                            if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                                if let Some(caller) = t.current_frame_mut() {
                                    caller.push(JavaValue::Object(Some(cls_obj)));
                                }
                                t.call_stack.extend(frames);
                                return Ok(None);
                            }
                            return Ok(Some(JavaValue::Object(Some(cls_obj))));
                        }
                        j2me_core::vm::interpreter::ClinitPrep::Ready => {
                            let cls_obj = class_loader.get_or_create_class_object(heap, &norm);
                            return Ok(Some(JavaValue::Object(Some(cls_obj))));
                        }
                    }
                }
                "newInstance" => {
                    let Some(rec_id) = receiver else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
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
                        return Err(format!("EXC:java/lang/InstantiationException:{}", exc.0));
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
                                return Err(format!("EXC:java/lang/NoClassDefFoundError:{}", exc.0));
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
                                return Ok(None);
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
                            return Ok(None);
                        }
                    }
                    return Ok(Some(JavaValue::Object(Some(new_id))));
                }
                "isInstance" => {
                    let Some(obj_id) = args.first().and_then(|v| v.as_object().ok()).flatten()
                    else {
                        return Ok(Some(JavaValue::Int(0)));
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
                    return Ok(Some(JavaValue::Int(if is_inst { 1 } else { 0 })));
                }
                "isAssignableFrom" => {
                    let Some(other_cls_obj) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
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
                        .map(&resolve_cls_name)
                        .unwrap_or_else(|| "java/lang/Object".to_string());
                    let other_cls = resolve_cls_name(other_cls_obj);
                    let assignable = if other_cls.starts_with('[') {
                        class_loader.is_array_assignable_to(&other_cls, &self_cls)
                    } else if self_cls.starts_with('[') {
                        false
                    } else {
                        class_loader.is_instance_of(&other_cls, &self_cls)
                    };
                    return Ok(Some(JavaValue::Int(if assignable { 1 } else { 0 })));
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
                    return Ok(Some(JavaValue::Int(if is_iface { 1 } else { 0 })));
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
                    return Ok(Some(JavaValue::Int(
                        if self_cls.starts_with('[') { 1 } else { 0 },
                    )));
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
                    return Ok(None);
                }
                "getMessage" => {
                    let msg = receiver.and_then(|r| {
                        heap.get_field(r, "detailMessage")
                            .as_object()
                            .ok()
                            .flatten()
                    });
                    return Ok(Some(JavaValue::Object(msg)));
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
                    return Ok(Some(JavaValue::Object(msg)));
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
                    return Ok(None);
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
                        if let Some(target) = args.first() {
                            if let Ok(Some(obj_id)) = target.as_object() {
                                let is_string = heap
                                    .get(obj_id)
                                    .map(|o| match o {
                                        ObjectData::Instance(i) => {
                                            i.class_name == "java/lang/String"
                                        }
                                        _ => false,
                                    })
                                    .unwrap_or(false);
                                if !is_string {
                                    heap.set_field(r_id, "target", *target);
                                }
                            }
                        }
                    }
                    return Ok(None);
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
                                target_cls.clone(),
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
                            let new_tid = scheduler.spawn(
                                &format!("{}-run", target_cls),
                                run_frame,
                                Some(r_id),
                            );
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
                    return Ok(None);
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
                        return Err(format!(
                            "EXC:java/lang/IllegalArgumentException:{}",
                            exc_id.0
                        ));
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
                    }
                    return Ok(None);
                }
                "yield" => {
                    if thread_idx < scheduler.threads.len() {
                        scheduler.threads[thread_idx].on_yield();
                        scheduler.threads[thread_idx].state = ThreadState::Ready;
                        if scheduler.threads[thread_idx].yield_count_in_frame >= 25 {
                            context.tick_budget_exhausted = true;
                        }
                    }
                    if context.repaints_this_tick >= context.max_repaints_per_tick {
                        context.tick_budget_exhausted = true;
                    }
                    return Ok(None);
                }
                "run" => return Ok(None),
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
                    return Ok(Some(JavaValue::Int(if alive { 1 } else { 0 })));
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
                            scheduler.threads[thread_idx].state = ThreadState::Waiting {
                                monitor: Some(target_rid),
                                timeout_wake_ms: Some(scheduler.current_time_ms + timeout_ms),
                                saved_recursion: 0,
                            };
                        }
                    }
                    return Ok(None);
                }
                "setPriority" => {
                    let prio = args.first().and_then(|v| v.as_int().ok()).unwrap_or(5);
                    if !(1..=10).contains(&prio) {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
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
                    return Ok(None);
                }
                "getPriority" => {
                    if let Some(rid) = receiver {
                        if let Some(t) = scheduler
                            .threads
                            .iter()
                            .find(|t| t.java_thread_obj == Some(rid))
                        {
                            return Ok(Some(JavaValue::Int(t.priority)));
                        }
                        let field_p = heap.get_field(rid, "priority").as_int().unwrap_or(0);
                        if (1..=10).contains(&field_p) {
                            return Ok(Some(JavaValue::Int(field_p)));
                        }
                    }
                    let fallback = scheduler
                        .threads
                        .get(thread_idx)
                        .map(|t| t.priority)
                        .unwrap_or(5);
                    return Ok(Some(JavaValue::Int(fallback)));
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
                    return Ok(Some(JavaValue::Object(Some(s_id))));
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
                    return Ok(None);
                }
                "activeCount" => {
                    let active = scheduler
                        .threads
                        .iter()
                        .filter(|t| t.is_alive())
                        .count() as i32;
                    return Ok(Some(JavaValue::Int(active.max(1))));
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
                    return Ok(None);
                }
                "currentThread" => {
                    let cur_th_obj = scheduler.threads.get_mut(thread_idx).map(|t| {
                        if let Some(obj) = t.java_thread_obj {
                            obj
                        } else {
                            let new_th = heap.alloc_instance("java/lang/Thread");
                            t.java_thread_obj = Some(new_th);
                            new_th
                        }
                    });
                    let t_id = cur_th_obj.or(receiver).unwrap_or(ObjectId(1));
                    return Ok(Some(JavaValue::Object(Some(t_id))));
                }
                _ => {}
            }
        }

        // 6. java/lang/Math
        if cls == "java/lang/Math" {
            match method_name {
                "sin" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Ok(Some(JavaValue::Double(a.sin())));
                }
                "cos" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Ok(Some(JavaValue::Double(a.cos())));
                }
                "tan" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Ok(Some(JavaValue::Double(a.tan())));
                }
                "sqrt" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Ok(Some(JavaValue::Double(a.sqrt())));
                }
                "toRadians" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Ok(Some(JavaValue::Double(a.to_radians())));
                }
                "toDegrees" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Ok(Some(JavaValue::Double(a.to_degrees())));
                }
                "ceil" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Ok(Some(JavaValue::Double(a.ceil())));
                }
                "floor" => {
                    let a = args[0].as_double().unwrap_or(0.0);
                    return Ok(Some(JavaValue::Double(a.floor())));
                }
                "abs" => {
                    if let Ok(i) = args[0].as_int() {
                        return Ok(Some(JavaValue::Int(i.abs())));
                    }
                    if let Ok(l) = args[0].as_long() {
                        return Ok(Some(JavaValue::Long(l.abs())));
                    }
                    if let Ok(f) = args[0].as_float() {
                        return Ok(Some(JavaValue::Float(f.abs())));
                    }
                    if let Ok(d) = args[0].as_double() {
                        return Ok(Some(JavaValue::Double(d.abs())));
                    }
                }
                "min" => {
                    if let (Ok(a), Ok(b)) = (args[0].as_int(), args[1].as_int()) {
                        return Ok(Some(JavaValue::Int(a.min(b))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_long(), args[1].as_long()) {
                        return Ok(Some(JavaValue::Long(a.min(b))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_float(), args[1].as_float()) {
                        return Ok(Some(JavaValue::Float(a.min(b))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_double(), args[1].as_double()) {
                        return Ok(Some(JavaValue::Double(a.min(b))));
                    }
                }
                "max" => {
                    if let (Ok(a), Ok(b)) = (args[0].as_int(), args[1].as_int()) {
                        return Ok(Some(JavaValue::Int(a.max(b))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_long(), args[1].as_long()) {
                        return Ok(Some(JavaValue::Long(a.max(b))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_float(), args[1].as_float()) {
                        return Ok(Some(JavaValue::Float(a.max(b))));
                    }
                    if let (Ok(a), Ok(b)) = (args[0].as_double(), args[1].as_double()) {
                        return Ok(Some(JavaValue::Double(a.max(b))));
                    }
                }
                _ => {}
            }
        }

        let is_data_input_stream = cls == "java/io/DataInputStream"
            || class_loader.is_instance_of(&cls, "java/io/DataInputStream");
        let is_other_input_stream = !is_data_input_stream
            && (cls.ends_with("InputStream")
                || cls == "java/io/InputStream"
                || cls == "java/io/ByteArrayInputStream"
                || class_loader.is_instance_of(&cls, "java/io/InputStream"));

        // 7. java/io/InputStream & java/io/ByteArrayInputStream
        if is_other_input_stream {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        if !args.is_empty() {
                            let buf_val = match args[0].as_object().ok().flatten() {
                                Some(id) => JavaValue::Object(Some(id)),
                                None => {
                                    let empty_arr = heap.alloc_array(ArrayData::Byte(Vec::new()));
                                    JavaValue::Object(Some(empty_arr))
                                }
                            };
                            heap.set_field(r_id, "buf", buf_val);
                            let offset = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                            heap.set_field(r_id, "pos", JavaValue::Int(offset));
                            heap.set_field(r_id, "mark", JavaValue::Int(offset));
                            let count = if args.len() >= 3 {
                                let len = args[2].as_int().unwrap_or(0);
                                offset + len
                            } else {
                                if let Ok(Some(arr_id)) = buf_val.as_object() {
                                    heap.get(arr_id)
                                        .and_then(|o| o.as_array())
                                        .map(|a| a.len() as i32)
                                        .unwrap_or(0)
                                } else {
                                    0
                                }
                            };
                            heap.set_field(r_id, "count", JavaValue::Int(count));
                        }
                    }
                    return Ok(None);
                }
                "read" => {
                    let r_id = receiver
                        .map(|id| Self::resolve_stream_source(heap, id))
                        .unwrap_or(ObjectId(0));
                    let pos = heap.get_field(r_id, "pos").as_int().unwrap_or(0);
                    let count = heap.get_field(r_id, "count").as_int().unwrap_or(0);
                    let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();

                    if args.is_empty() {
                        // read() -> int
                        if pos >= count {
                            return Ok(Some(JavaValue::Int(-1)));
                        }
                        if let Some(bid) = buf_id {
                            if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(bid) {
                                if (pos as usize) < b.len() {
                                    let val = b[pos as usize] as u8 as i32;
                                    heap.set_field(r_id, "pos", JavaValue::Int(pos + 1));
                                    return Ok(Some(JavaValue::Int(val)));
                                }
                            }
                        }
                        return Ok(Some(JavaValue::Int(-1)));
                    } else {
                        // read(byte[] b) or read(byte[] b, int off, int len)
                        let dst_arr_id = args[0].as_object().ok().flatten();
                        let dst_off =
                            args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                        let dst_len = if args.len() >= 3 {
                            args[2].as_int().unwrap_or(0) as usize
                        } else {
                            dst_arr_id
                                .and_then(|id| heap.get(id))
                                .and_then(|o| o.as_array())
                                .map(|a| a.len())
                                .unwrap_or(0)
                        };

                        if pos >= count {
                            return Ok(Some(JavaValue::Int(-1)));
                        }
                        let avail = (count - pos) as usize;
                        let to_read = dst_len.min(avail);
                        if to_read == 0 {
                            return Ok(Some(JavaValue::Int(0)));
                        }

                        let src_bytes: Option<Vec<i8>> =
                            buf_id.and_then(|bid| match heap.get(bid) {
                                Some(ObjectData::Array(ArrayData::Byte(b))) => {
                                    let p = pos as usize;
                                    Some(b[p..p + to_read].to_vec())
                                }
                                _ => None,
                            });

                        if let (Some(bytes), Some(dst_id)) = (src_bytes, dst_arr_id) {
                            if let Some(ObjectData::Array(ArrayData::Byte(dst))) =
                                heap.get_mut(dst_id)
                            {
                                if dst_off + to_read <= dst.len() {
                                    dst[dst_off..dst_off + to_read].copy_from_slice(&bytes[..]);
                                    heap.set_field(
                                        r_id,
                                        "pos",
                                        JavaValue::Int(pos + to_read as i32),
                                    );
                                    return Ok(Some(JavaValue::Int(to_read as i32)));
                                }
                            }
                        }
                        return Ok(Some(JavaValue::Int(-1)));
                    }
                }
                "skip" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let n = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0) as i32;
                    let pos = heap.get_field(r_id, "pos").as_int().unwrap_or(0);
                    let count = heap.get_field(r_id, "count").as_int().unwrap_or(0);
                    let actual = n.min(count - pos).max(0);
                    heap.set_field(r_id, "pos", JavaValue::Int(pos + actual));
                    return Ok(Some(JavaValue::Long(actual as i64)));
                }
                "available" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let pos = heap.get_field(r_id, "pos").as_int().unwrap_or(0);
                    let count = heap.get_field(r_id, "count").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int((count - pos).max(0))));
                }
                "close" => return Ok(None),
                "reset" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let mark = heap.get_field(r_id, "mark").as_int().unwrap_or(0);
                    heap.set_field(r_id, "pos", JavaValue::Int(mark));
                    return Ok(None);
                }
                "mark" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let pos = heap.get_field(r_id, "pos").as_int().unwrap_or(0);
                    heap.set_field(r_id, "mark", JavaValue::Int(pos));
                    return Ok(None);
                }
                "markSupported" => return Ok(Some(JavaValue::Int(1))),
                _ => {}
            }
        }

        // 8. java/io/DataInputStream
        if is_data_input_stream {
            match method_name {
                "<init>" => {
                    println!(
                        "[DataInputStream.<init>] receiver: {:?}, in: {:?}",
                        receiver,
                        args.first()
                    );
                    if let Some(r_id) = receiver {
                        if let Some(stream_arg) = args.first() {
                            heap.set_field(r_id, "in", *stream_arg);
                        }
                    }
                    return Ok(None);
                }
                "readFully" => {
                    let in_stream = match receiver
                        .and_then(|r| heap.get_field(r, "in").as_object().ok().flatten())
                    {
                        Some(id) => id,
                        None => {
                            let exc_id = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc_id.0));
                        }
                    };
                    let dst_id = match args.first().and_then(|v| v.as_object().ok()).flatten() {
                        Some(id) => id,
                        None => {
                            let exc_id = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc_id.0));
                        }
                    };
                    let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let len = if args.len() >= 3 {
                        args[2].as_int().unwrap_or(0) as usize
                    } else {
                        heap.get(dst_id)
                            .and_then(|o| o.as_array())
                            .map(|a| a.len())
                            .unwrap_or(0)
                    };

                    Self::stream_read_bytes(heap, in_stream, dst_id, off, len)?;
                    return Ok(None);
                }
                "readByte" => {
                    let b = Self::data_stream_read_u8(heap, receiver)?;
                    return Ok(Some(JavaValue::Int(b as i8 as i32)));
                }
                "readUnsignedByte" => {
                    let b = Self::data_stream_read_u8(heap, receiver)?;
                    return Ok(Some(JavaValue::Int(b as i32)));
                }
                "readShort" => {
                    let b1 = Self::data_stream_read_u8(heap, receiver)? as u16;
                    let b2 = Self::data_stream_read_u8(heap, receiver)? as u16;
                    let val = ((b1 << 8) | b2) as i16 as i32;
                    return Ok(Some(JavaValue::Int(val)));
                }
                "readUnsignedShort" => {
                    let b1 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let b2 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let val = (b1 << 8) | b2;
                    return Ok(Some(JavaValue::Int(val as i32)));
                }
                "readInt" => {
                    let b1 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let b2 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let b3 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let b4 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let val = ((b1 << 24) | (b2 << 16) | (b3 << 8) | b4) as i32;
                    return Ok(Some(JavaValue::Int(val)));
                }
                "readLong" => {
                    let mut bytes = [0u8; 8];
                    for b in &mut bytes {
                        *b = Self::data_stream_read_u8(heap, receiver)?;
                    }
                    let val = i64::from_be_bytes(bytes);
                    return Ok(Some(JavaValue::Long(val)));
                }
                "readFloat" => {
                    let b1 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let b2 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let b3 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let b4 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let bits = (b1 << 24) | (b2 << 16) | (b3 << 8) | b4;
                    return Ok(Some(JavaValue::Float(f32::from_bits(bits))));
                }
                "readDouble" => {
                    let mut bytes = [0u8; 8];
                    for b in &mut bytes {
                        *b = Self::data_stream_read_u8(heap, receiver)?;
                    }
                    let bits = u64::from_be_bytes(bytes);
                    return Ok(Some(JavaValue::Double(f64::from_bits(bits))));
                }
                "readBoolean" => {
                    let b = Self::data_stream_read_u8(heap, receiver)?;
                    return Ok(Some(JavaValue::Int(if b != 0 { 1 } else { 0 })));
                }
                "readChar" => {
                    let b1 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    let b2 = Self::data_stream_read_u8(heap, receiver)? as u32;
                    return Ok(Some(JavaValue::Int(((b1 << 8) | b2) as i32)));
                }
                "readUTF" => {
                    let b1 = Self::data_stream_read_u8(heap, receiver)? as usize;
                    let b2 = Self::data_stream_read_u8(heap, receiver)? as usize;
                    let utflen = (b1 << 8) | b2;
                    let mut buf = Vec::with_capacity(utflen);
                    for _ in 0..utflen {
                        buf.push(Self::data_stream_read_u8(heap, receiver)?);
                    }
                    match Self::decode_modified_utf8(&buf) {
                        Ok(s) => {
                            let sid = heap.alloc_string(&s);
                            return Ok(Some(JavaValue::Object(Some(sid))));
                        }
                        Err(_) => {
                            let exc = heap.alloc_instance("java/io/UTFDataFormatException");
                            return Err(format!("EXC:java/io/UTFDataFormatException:{}", exc.0));
                        }
                    }
                }
                "read" => {
                    if args.is_empty() {
                        let b = Self::data_stream_read_u8(heap, receiver);
                        match b {
                            Ok(val) => return Ok(Some(JavaValue::Int(val as i32))),
                            Err(_) => return Ok(Some(JavaValue::Int(-1))),
                        }
                    } else {
                        let in_stream = receiver.map(|r| Self::resolve_stream_source(heap, r));
                        let dst_id = args[0].as_object().ok().flatten();
                        let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                        let len = if args.len() >= 3 {
                            args[2].as_int().unwrap_or(0) as usize
                        } else {
                            dst_id
                                .and_then(|id| heap.get(id))
                                .and_then(|o| o.as_array())
                                .map(|a| a.len())
                                .unwrap_or(0)
                        };
                        if let (Some(s_id), Some(d_id)) = (in_stream, dst_id) {
                            let read_bytes = Self::stream_read_bytes(heap, s_id, d_id, off, len);
                            match read_bytes {
                                Ok(n) => return Ok(Some(JavaValue::Int(n as i32))),
                                Err(_) => return Ok(Some(JavaValue::Int(-1))),
                            }
                        }
                        return Ok(Some(JavaValue::Int(-1)));
                    }
                }
                "skipBytes" => {
                    let n = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let in_stream = receiver.map(|r| Self::resolve_stream_source(heap, r));
                    if let Some(s_id) = in_stream {
                        let pos = heap.get_field(s_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(s_id, "count").as_int().unwrap_or(0);
                        let actual = n.min(count - pos).max(0);
                        heap.set_field(s_id, "pos", JavaValue::Int(pos + actual));
                        return Ok(Some(JavaValue::Int(actual)));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "skip" => {
                    let n = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0) as i32;
                    let in_stream = receiver.map(|r| Self::resolve_stream_source(heap, r));
                    if let Some(s_id) = in_stream {
                        let pos = heap.get_field(s_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(s_id, "count").as_int().unwrap_or(0);
                        let actual = n.min(count - pos).max(0);
                        heap.set_field(s_id, "pos", JavaValue::Int(pos + actual));
                        return Ok(Some(JavaValue::Long(actual as i64)));
                    }
                    return Ok(Some(JavaValue::Long(0)));
                }
                "available" => {
                    let in_stream = receiver.map(|r| Self::resolve_stream_source(heap, r));
                    if let Some(s_id) = in_stream {
                        let pos = heap.get_field(s_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(s_id, "count").as_int().unwrap_or(0);
                        return Ok(Some(JavaValue::Int((count - pos).max(0))));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "mark" => {
                    let in_stream = receiver.map(|r| Self::resolve_stream_source(heap, r));
                    if let Some(s_id) = in_stream {
                        let pos = heap.get_field(s_id, "pos").as_int().unwrap_or(0);
                        heap.set_field(s_id, "mark", JavaValue::Int(pos));
                    }
                    return Ok(None);
                }
                "reset" => {
                    let in_stream =
                        receiver.and_then(|r| heap.get_field(r, "in").as_object().ok().flatten());
                    if let Some(s_id) = in_stream {
                        let mark = heap.get_field(s_id, "mark").as_int().unwrap_or(0);
                        heap.set_field(s_id, "pos", JavaValue::Int(mark));
                    }
                    return Ok(None);
                }
                "markSupported" => return Ok(Some(JavaValue::Int(1))),
                "close" => return Ok(None),
                _ => {}
            }
        }

        // 9. java/io/ByteArrayOutputStream & DataOutputStream
        if cls == "java/io/ByteArrayOutputStream"
            || cls == "java/io/DataOutputStream"
            || cls.ends_with("OutputStream")
            || class_loader.is_instance_of(&cls, "java/io/OutputStream")
        {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        if cls == "java/io/ByteArrayOutputStream" {
                            let cap = args
                                .first()
                                .and_then(|v| v.as_int().ok())
                                .unwrap_or(32)
                                .max(0) as usize;
                            let buf_id = heap.alloc_array(ArrayData::Byte(Vec::with_capacity(cap)));
                            heap.set_field(r_id, "buf", JavaValue::Object(Some(buf_id)));
                        } else {
                            // FilterOutputStream / DataOutputStream
                            if let Some(out_arg) = args.first() {
                                heap.set_field(r_id, "out", *out_arg);
                            }
                        }
                    }
                    return Ok(None);
                }
                "write" => {
                    if args.len() == 1 {
                        if let Ok(Some(arr_id)) = args[0].as_object() {
                            if let Some(ObjectData::Array(ArrayData::Byte(src))) = heap.get(arr_id)
                            {
                                let slice = src.clone();
                                Self::output_stream_write_bytes(heap, receiver, &slice);
                            }
                        } else {
                            let b = args[0].as_int().unwrap_or(0) as i8;
                            Self::output_stream_write_byte(heap, receiver, b);
                        }
                    } else if args.len() >= 3 {
                        let arr_id = args[0].as_object().ok().flatten();
                        let off = args[1].as_int().unwrap_or(0) as usize;
                        let len = args[2].as_int().unwrap_or(0) as usize;
                        if let Some(aid) = arr_id {
                            if let Some(ObjectData::Array(ArrayData::Byte(src))) = heap.get(aid) {
                                let end = (off + len).min(src.len());
                                if off <= end {
                                    let slice = src[off..end].to_vec();
                                    Self::output_stream_write_bytes(heap, receiver, &slice);
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                "writeByte" => {
                    let b = args[0].as_int().unwrap_or(0) as i8;
                    Self::output_stream_write_byte(heap, receiver, b);
                    return Ok(None);
                }
                "writeShort" => {
                    let s = args[0].as_int().unwrap_or(0) as u16;
                    Self::output_stream_write_bytes(heap, receiver, &[(s >> 8) as i8, s as i8]);
                    return Ok(None);
                }
                "writeChar" => {
                    let c = args[0].as_int().unwrap_or(0) as u16;
                    Self::output_stream_write_bytes(heap, receiver, &[(c >> 8) as i8, c as i8]);
                    return Ok(None);
                }
                "writeChars" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let Some(s) = str_id.and_then(|id| heap.get_string_utf8(id)) else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                    };
                    let mut out = Vec::with_capacity(s.len() * 2);
                    for u in s.encode_utf16() {
                        out.push((u >> 8) as i8);
                        out.push(u as i8);
                    }
                    Self::output_stream_write_bytes(heap, receiver, &out);
                    return Ok(None);
                }
                "writeInt" => {
                    let i = args[0].as_int().unwrap_or(0) as u32;
                    Self::output_stream_write_bytes(
                        heap,
                        receiver,
                        &[(i >> 24) as i8, (i >> 16) as i8, (i >> 8) as i8, i as i8],
                    );
                    return Ok(None);
                }
                "writeLong" => {
                    let l = args[0].as_long().unwrap_or(0) as u64;
                    let mut b = [0i8; 8];
                    for shift in 0..8 {
                        b[7 - shift] = (l >> (shift * 8)) as i8;
                    }
                    Self::output_stream_write_bytes(heap, receiver, &b);
                    return Ok(None);
                }
                "writeFloat" => {
                    let v = args[0].as_float().unwrap_or(0.0);
                    let b: Vec<i8> = v.to_be_bytes().iter().map(|&x| x as i8).collect();
                    Self::output_stream_write_bytes(heap, receiver, &b);
                    return Ok(None);
                }
                "writeDouble" => {
                    let v = args[0].as_double().unwrap_or(0.0);
                    let b: Vec<i8> = v.to_be_bytes().iter().map(|&x| x as i8).collect();
                    Self::output_stream_write_bytes(heap, receiver, &b);
                    return Ok(None);
                }
                "writeBoolean" => {
                    let b = args[0].as_int().unwrap_or(0) != 0;
                    Self::output_stream_write_byte(heap, receiver, if b { 1 } else { 0 });
                    return Ok(None);
                }
                "writeUTF" => {
                    let str_id = args[0].as_object().ok().flatten();
                    let s = match str_id.and_then(|id| heap.get_string_utf8(id)) {
                        Some(s) => s,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };
                    let mut utf_bytes: Vec<u8> = Vec::with_capacity(s.len());
                    for ch in s.chars() {
                        let u = ch as u32;
                        if u == 0 {
                            utf_bytes.push(0xC0);
                            utf_bytes.push(0x80);
                        } else if u <= 0x007F {
                            utf_bytes.push(u as u8);
                        } else if u <= 0x07FF {
                            utf_bytes.push((0xC0 | ((u >> 6) & 0x1F)) as u8);
                            utf_bytes.push((0x80 | (u & 0x3F)) as u8);
                        } else if u <= 0xFFFF {
                            utf_bytes.push((0xE0 | ((u >> 12) & 0x0F)) as u8);
                            utf_bytes.push((0x80 | ((u >> 6) & 0x3F)) as u8);
                            utf_bytes.push((0x80 | (u & 0x3F)) as u8);
                        } else {
                            // Encode astral code point as CESU-8 surrogate pair
                            let v = u - 0x10000;
                            let high = 0xD800 + ((v >> 10) & 0x3FF);
                            let low = 0xDC00 + (v & 0x3FF);
                            for surr in [high, low] {
                                utf_bytes.push((0xE0 | ((surr >> 12) & 0x0F)) as u8);
                                utf_bytes.push((0x80 | ((surr >> 6) & 0x3F)) as u8);
                                utf_bytes.push((0x80 | (surr & 0x3F)) as u8);
                            }
                        }
                    }
                    if utf_bytes.len() > 65535 {
                        let exc = heap.alloc_instance("java/io/UTFDataFormatException");
                        return Err(format!("EXC:java/io/UTFDataFormatException:{}", exc.0));
                    }
                    let len = utf_bytes.len() as u16;
                    let mut payload = Vec::with_capacity(utf_bytes.len() + 2);
                    payload.push((len >> 8) as i8);
                    payload.push(len as i8);
                    for b in utf_bytes {
                        payload.push(b as i8);
                    }
                    Self::output_stream_write_bytes(heap, receiver, &payload);
                    return Ok(None);
                }
                "flush" | "close" => {
                    if let Some(r_id) = receiver {
                        let target_id = if cls == "java/io/DataOutputStream" {
                            heap.get_field(r_id, "out")
                                .as_object()
                                .ok()
                                .flatten()
                                .unwrap_or(r_id)
                        } else {
                            r_id
                        };
                        let vfs_path = heap
                            .get_field(target_id, "vfs_path")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|sid| heap.get_string_utf8(sid));
                        if let Some(path) = vfs_path {
                            let bytes = heap
                                .get_field(target_id, "buf")
                                .as_object()
                                .ok()
                                .flatten()
                                .and_then(|bid| heap.get(bid))
                                .and_then(|obj| match obj {
                                    ObjectData::Array(ArrayData::Byte(b)) => {
                                        Some(b.iter().map(|&x| x as u8).collect::<Vec<u8>>())
                                    }
                                    _ => None,
                                })
                                .unwrap_or_default();
                            context
                                .virtual_fs
                                .insert(path, crate::bridge::context::VirtualFsEntry::File(bytes));
                        }
                    }
                    return Ok(None);
                }
                "toByteArray" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();
                    if let Some(bid) = buf_id {
                        let cloned_b =
                            if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(bid) {
                                Some(b.clone())
                            } else {
                                None
                            };
                        if let Some(b) = cloned_b {
                            let len = b.len();
                            let copy_id = heap.alloc_array(ArrayData::Byte(b));
                            eprintln!(
                                "[TOBYTEARRAY] buf_id={:?} copy_id={:?} len={}",
                                bid, copy_id, len
                            );
                            return Ok(Some(JavaValue::Object(Some(copy_id))));
                        }
                    }
                    let empty_id = heap.alloc_array(ArrayData::Byte(Vec::new()));
                    eprintln!("[TOBYTEARRAY EMPTY] id={:?}", empty_id);
                    return Ok(Some(JavaValue::Object(Some(empty_id))));
                }
                "size" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();
                    let len = buf_id
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(len as i32)));
                }
                "reset" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();
                    if let Some(bid) = buf_id {
                        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get_mut(bid) {
                            b.clear();
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 9b. java/io/InputStreamReader & java/io/Reader
        if cls == "java/io/InputStreamReader"
            || cls == "java/io/Reader"
            || class_loader.is_instance_of(&cls, "java/io/InputStreamReader")
            || class_loader.is_instance_of(&cls, "java/io/Reader")
        {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        if let Some(in_stream) = args.first() {
                            heap.set_field(r_id, "in", *in_stream);
                        }
                        if let Some(enc_val) = args.get(1) {
                            heap.set_field(r_id, "encoding", *enc_val);
                        }
                    }
                    return Ok(None);
                }
                "read" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let in_val = heap.get_field(r_id, "in").as_object().ok().flatten();
                    let stream_id = match in_val {
                        Some(sid) => sid,
                        None => return Ok(Some(JavaValue::Int(-1))),
                    };
                    let enc = heap
                        .get_field(r_id, "encoding")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id));

                    if args.is_empty() {
                        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(stream_id, "count").as_int().unwrap_or(0);
                        let buf_id = heap.get_field(stream_id, "buf").as_object().ok().flatten();
                        if pos < count {
                            if let Some(bid) = buf_id {
                                let decoded_opt: Option<(i32, i32)> =
                                    if let Some(ObjectData::Array(ArrayData::Byte(b))) =
                                        heap.get(bid)
                                    {
                                        let p = pos as usize;
                                        if p < b.len() {
                                            let b0 = b[p] as u8;
                                            let is_utf8 = enc
                                                .as_deref()
                                                .map(|e| {
                                                    let u = e.to_ascii_uppercase();
                                                    u == "UTF-8" || u == "UTF8"
                                                })
                                                .unwrap_or(true);
                                            if is_utf8 && (b0 & 0xE0) == 0xC0 && p + 1 < b.len() {
                                                let b1 = b[p + 1] as u8;
                                                if (b1 & 0xC0) == 0x80 {
                                                    let cp = (((b0 & 0x1F) as u32) << 6)
                                                        | ((b1 & 0x3F) as u32);
                                                    Some((cp as i32, 2))
                                                } else {
                                                    let s = Self::decode_string_bytes(
                                                        &[b0],
                                                        enc.as_deref(),
                                                    );
                                                    Some((
                                                        s.chars().next().unwrap_or('?') as i32,
                                                        1,
                                                    ))
                                                }
                                            } else if is_utf8
                                                && (b0 & 0xF0) == 0xE0
                                                && p + 2 < b.len()
                                            {
                                                let b1 = b[p + 1] as u8;
                                                let b2 = b[p + 2] as u8;
                                                if (b1 & 0xC0) == 0x80 && (b2 & 0xC0) == 0x80 {
                                                    let cp = (((b0 & 0x0F) as u32) << 12)
                                                        | (((b1 & 0x3F) as u32) << 6)
                                                        | ((b2 & 0x3F) as u32);
                                                    Some((cp as i32, 3))
                                                } else {
                                                    let s = Self::decode_string_bytes(
                                                        &[b0],
                                                        enc.as_deref(),
                                                    );
                                                    Some((
                                                        s.chars().next().unwrap_or('?') as i32,
                                                        1,
                                                    ))
                                                }
                                            } else {
                                                let s = Self::decode_string_bytes(
                                                    &[b0],
                                                    enc.as_deref(),
                                                );
                                                Some((s.chars().next().unwrap_or('?') as i32, 1))
                                            }
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    };
                                if let Some((ch, adv)) = decoded_opt {
                                    heap.set_field(stream_id, "pos", JavaValue::Int(pos + adv));
                                    return Ok(Some(JavaValue::Int(ch)));
                                }
                            }
                        }
                        return Ok(Some(JavaValue::Int(-1)));
                    } else {
                        let cbuf_id = match args[0].as_object().ok().flatten() {
                            Some(cid) => cid,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Err(format!(
                                    "EXC:java/lang/NullPointerException:{}",
                                    exc.0
                                ));
                            }
                        };
                        let off = args
                            .get(1)
                            .and_then(|v| v.as_int().ok())
                            .unwrap_or(0)
                            .max(0) as usize;
                        let max_len = if args.len() >= 3 {
                            args[2].as_int().unwrap_or(0).max(0) as usize
                        } else {
                            heap.get(cbuf_id)
                                .and_then(|o| o.as_array())
                                .map(|a| a.len())
                                .unwrap_or(0)
                        };

                        if max_len == 0 {
                            return Ok(Some(JavaValue::Int(0)));
                        }

                        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(stream_id, "count").as_int().unwrap_or(0);
                        let buf_id = heap.get_field(stream_id, "buf").as_object().ok().flatten();

                        if pos >= count {
                            return Ok(Some(JavaValue::Int(-1)));
                        }

                        let available = (count - pos).max(0) as usize;
                        let to_read = available.min(max_len);

                        if let Some(bid) = buf_id {
                            let (chars_to_copy, bytes_consumed) =
                                if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(bid)
                                {
                                    let start = pos as usize;
                                    let end = (start + to_read).min(b.len());
                                    let raw: Vec<u8> =
                                        b[start..end].iter().map(|&x| x as u8).collect();
                                    let decoded =
                                        Self::decode_string_bytes(&raw, enc.as_deref());
                                    let utf16: Vec<u16> =
                                        decoded.encode_utf16().take(max_len).collect();
                                    (utf16, raw.len())
                                } else {
                                    (Vec::new(), 0)
                                };

                            let read_len = chars_to_copy.len();
                            if let Some(ObjectData::Array(ArrayData::Char(chars))) =
                                heap.get_mut(cbuf_id)
                            {
                                for (i, &ch) in chars_to_copy.iter().enumerate() {
                                    if off + i < chars.len() {
                                        chars[off + i] = ch;
                                    }
                                }
                            }
                            heap.set_field(
                                stream_id,
                                "pos",
                                JavaValue::Int(pos + bytes_consumed as i32),
                            );
                            return Ok(Some(JavaValue::Int(if read_len == 0 {
                                -1
                            } else {
                                read_len as i32
                            })));
                        }
                        return Ok(Some(JavaValue::Int(-1)));
                    }
                }
                "ready" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let in_val = heap.get_field(r_id, "in").as_object().ok().flatten();
                    if let Some(stream_id) = in_val {
                        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(stream_id, "count").as_int().unwrap_or(0);
                        return Ok(Some(JavaValue::Int(if pos < count { 1 } else { 0 })));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "close" => {
                    return Ok(None);
                }
                "skip" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let n = args
                        .first()
                        .and_then(|v| v.as_long().ok())
                        .unwrap_or(0)
                        .max(0) as i32;
                    let in_val = heap.get_field(r_id, "in").as_object().ok().flatten();
                    if let Some(stream_id) = in_val {
                        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(stream_id, "count").as_int().unwrap_or(0);
                        let actual = n.min(count - pos).max(0);
                        heap.set_field(stream_id, "pos", JavaValue::Int(pos + actual));
                        return Ok(Some(JavaValue::Long(actual as i64)));
                    }
                    return Ok(Some(JavaValue::Long(0)));
                }
                "markSupported" => return Ok(Some(JavaValue::Int(1))),
                "mark" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let in_val = heap.get_field(r_id, "in").as_object().ok().flatten();
                    if let Some(stream_id) = in_val {
                        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
                        heap.set_field(r_id, "markPos", JavaValue::Int(pos));
                    }
                    return Ok(None);
                }
                "reset" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let mark_pos = heap.get_field(r_id, "markPos").as_int().unwrap_or(0);
                    let in_val = heap.get_field(r_id, "in").as_object().ok().flatten();
                    if let Some(stream_id) = in_val {
                        heap.set_field(stream_id, "pos", JavaValue::Int(mark_pos));
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 10. java/lang/String
        if cls == "java/lang/String" {
            match method_name {
                "<init>" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    if args.is_empty() {
                        heap.set_string(r_id, "");
                    } else if let Ok(Some(obj_id)) = args[0].as_object() {
                        match heap.get(obj_id) {
                            Some(ObjectData::Array(ArrayData::Byte(b))) => {
                                let offset_i =
                                    args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                                let len_i = args.get(2).and_then(|v| v.as_int().ok());
                                let enc = args
                                    .get(3)
                                    .and_then(|v| v.as_object().ok())
                                    .flatten()
                                    .and_then(|id| heap.get_string_utf8(id));
                                if offset_i < 0 {
                                    return Err("EXC:java/lang/StringIndexOutOfBoundsException: offset is negative".to_string());
                                }
                                let offset = offset_i as usize;
                                let actual_len = match len_i {
                                    Some(l) => {
                                        if l < 0 {
                                            return Err("EXC:java/lang/StringIndexOutOfBoundsException: length is negative".to_string());
                                        }
                                        l as usize
                                    }
                                    None => b.len().saturating_sub(offset),
                                };
                                if offset + actual_len > b.len() {
                                    return Err("EXC:java/lang/StringIndexOutOfBoundsException: offset + length exceeds byte array length".to_string());
                                }
                                let slice: Vec<u8> = b[offset..offset + actual_len]
                                    .iter()
                                    .map(|&x| x as u8)
                                    .collect();
                                let decoded = Self::decode_string_bytes(&slice, enc.as_deref());
                                heap.set_string(r_id, &decoded);
                            }
                            Some(ObjectData::Array(ArrayData::Char(c))) => {
                                let offset_i =
                                    args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                                let len_i = args.get(2).and_then(|v| v.as_int().ok());
                                if offset_i < 0 {
                                    return Err("EXC:java/lang/StringIndexOutOfBoundsException: offset is negative".to_string());
                                }
                                let offset = offset_i as usize;
                                let actual_len = match len_i {
                                    Some(l) => {
                                        if l < 0 {
                                            return Err("EXC:java/lang/StringIndexOutOfBoundsException: length is negative".to_string());
                                        }
                                        l as usize
                                    }
                                    None => c.len().saturating_sub(offset),
                                };
                                if offset + actual_len > c.len() {
                                    return Err("EXC:java/lang/StringIndexOutOfBoundsException: offset + length exceeds char array length".to_string());
                                }
                                let chars: String =
                                    String::from_utf16_lossy(&c[offset..offset + actual_len]);
                                heap.set_string(r_id, &chars);
                            }
                            _ => {
                                let s = heap.get_string_utf8(obj_id).unwrap_or_default();
                                heap.set_string(r_id, &s);
                            }
                        }
                    }
                    return Ok(None);
                }
                "length" => {
                    let r_id = match receiver {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };
                    let len = heap.get_string_length(r_id).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(len as i32)));
                }
                "charAt" => {
                    let r_id = match receiver {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };
                    let idx_i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if idx_i < 0 {
                        let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                        return Err(format!(
                            "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                            exc.0
                        ));
                    }
                    if let Some(ch) = heap.get_string_char_at(r_id, idx_i as usize) {
                        return Ok(Some(JavaValue::Int(ch as i32)));
                    } else {
                        let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                        return Err(format!(
                            "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                            exc.0
                        ));
                    }
                }
                "substring" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let start_i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let end_opt = args.get(1).and_then(|v| v.as_int().ok());
                    if s.is_ascii() {
                        let b = s.as_bytes();
                        let end_i = end_opt.unwrap_or(b.len() as i32);
                        if start_i < 0
                            || end_i < 0
                            || (start_i as usize) > (end_i as usize)
                            || (end_i as usize) > b.len()
                        {
                            let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                            return Err(format!(
                                "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                exc.0
                            ));
                        }
                        let sub = &s[start_i as usize..end_i as usize];
                        let sid = heap.alloc_string(sub);
                        return Ok(Some(JavaValue::Object(Some(sid))));
                    } else {
                        let utf16: Vec<u16> = s.encode_utf16().collect();
                        let end_i = end_opt.unwrap_or(utf16.len() as i32);
                        if start_i < 0
                            || end_i < 0
                            || (start_i as usize) > (end_i as usize)
                            || (end_i as usize) > utf16.len()
                        {
                            let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                            return Err(format!(
                                "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                exc.0
                            ));
                        }
                        let sub = String::from_utf16_lossy(&utf16[start_i as usize..end_i as usize]);
                        let sid = heap.alloc_string(&sub);
                        return Ok(Some(JavaValue::Object(Some(sid))));
                    }
                }
                "getChars" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let src_begin = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let src_end = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dst_obj = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let dst_begin = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let dst_id = match dst_obj {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!(
                                "EXC:java/lang/NullPointerException:{}",
                                exc.0
                            ));
                        }
                    };

                    if s.is_ascii() {
                        let b = s.as_bytes();
                        if src_begin < 0
                            || src_begin > src_end
                            || (src_end as usize) > b.len()
                            || dst_begin < 0
                        {
                            let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                            return Err(format!(
                                "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                exc.0
                            ));
                        }
                        let count = (src_end - src_begin) as usize;
                        match heap.get_mut(dst_id) {
                            Some(ObjectData::Array(ArrayData::Char(dst_chars))) => {
                                let dst_idx = dst_begin as usize;
                                if dst_idx + count > dst_chars.len() {
                                    let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                                    return Err(format!(
                                        "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                        exc.0
                                    ));
                                }
                                for (i, &byte) in b[src_begin as usize..src_end as usize].iter().enumerate() {
                                    dst_chars[dst_idx + i] = byte as u16;
                                }
                            }
                            _ => {
                                let exc = heap.alloc_instance("java/lang/ArrayStoreException");
                                return Err(format!(
                                    "EXC:java/lang/ArrayStoreException:{}",
                                    exc.0
                                ));
                            }
                        }
                    } else {
                        let utf16: Vec<u16> = s.encode_utf16().collect();
                        if src_begin < 0
                            || src_begin > src_end
                            || (src_end as usize) > utf16.len()
                            || dst_begin < 0
                        {
                            let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                            return Err(format!(
                                "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                exc.0
                            ));
                        }
                        let count = (src_end - src_begin) as usize;
                        match heap.get_mut(dst_id) {
                            Some(ObjectData::Array(ArrayData::Char(dst_chars))) => {
                                let dst_idx = dst_begin as usize;
                                if dst_idx + count > dst_chars.len() {
                                    let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                                    return Err(format!(
                                        "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                        exc.0
                                    ));
                                }
                                dst_chars[dst_idx..dst_idx + count]
                                    .copy_from_slice(&utf16[src_begin as usize..src_end as usize]);
                            }
                            _ => {
                                let exc = heap.alloc_instance("java/lang/ArrayStoreException");
                                return Err(format!(
                                    "EXC:java/lang/ArrayStoreException:{}",
                                    exc.0
                                ));
                            }
                        }
                    }
                    return Ok(None);
                }
                "indexOf" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    if let Ok(ch) = args[0].as_int() {
                        let from = args
                            .get(1)
                            .and_then(|v| v.as_int().ok())
                            .unwrap_or(0)
                            .max(0) as usize;
                        let target = char::from_u32(ch as u32).unwrap_or('\0');
                        let pos = s
                            .chars()
                            .enumerate()
                            .skip(from)
                            .find(|&(_, c)| c == target)
                            .map(|(i, _)| i as i32)
                            .unwrap_or(-1);
                        return Ok(Some(JavaValue::Int(pos)));
                    } else if let Ok(Some(str_id)) = args[0].as_object() {
                        let target = heap.get_string_utf8(str_id).unwrap_or_default();
                        let from = args
                            .get(1)
                            .and_then(|v| v.as_int().ok())
                            .unwrap_or(0)
                            .max(0) as usize;
                        // Java semantics: search in CHAR units from `from`,
                        // returning a char index (never a byte offset).
                        let chars: Vec<char> = s.chars().collect();
                        let needle: Vec<char> = target.chars().collect();
                        let mut found = -1i32;
                        if !needle.is_empty() && needle.len() <= chars.len() {
                            let start = from.min(chars.len());
                            let last = chars.len() - needle.len();
                            let mut i = start;
                            while i <= last {
                                if chars[i..i + needle.len()] == needle[..] {
                                    found = i as i32;
                                    break;
                                }
                                i += 1;
                            }
                        }
                        return Ok(Some(JavaValue::Int(found)));
                    }
                    return Ok(Some(JavaValue::Int(-1)));
                }
                "lastIndexOf" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let ch = args[0].as_int().unwrap_or(0) as u32;
                    let target = char::from_u32(ch).unwrap_or('\0');
                    let pos = s
                        .chars()
                        .enumerate()
                        .filter(|&(_, c)| c == target)
                        .last()
                        .map(|(i, _)| i as i32)
                        .unwrap_or(-1);
                    return Ok(Some(JavaValue::Int(pos)));
                }
                "startsWith" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let prefix_id = args[0].as_object().ok().flatten();
                    let prefix = prefix_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    return Ok(Some(JavaValue::Int(if s.starts_with(&prefix) {
                        1
                    } else {
                        0
                    })));
                }
                "endsWith" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let suffix_id = args[0].as_object().ok().flatten();
                    let suffix = suffix_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    return Ok(Some(JavaValue::Int(if s.ends_with(&suffix) {
                        1
                    } else {
                        0
                    })));
                }
                "equals" => {
                    let s1 = receiver.and_then(|r| heap.get_string_utf8(r));
                    let s2 = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id));
                    let eq = s1.is_some() && s1 == s2;
                    return Ok(Some(JavaValue::Int(if eq { 1 } else { 0 })));
                }
                "equalsIgnoreCase" => {
                    let s1 = receiver.and_then(|r| heap.get_string_utf8(r));
                    let s2 = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id));
                    let eq = match (s1, s2) {
                        (Some(a), Some(b)) => a.eq_ignore_ascii_case(&b),
                        _ => false,
                    };
                    return Ok(Some(JavaValue::Int(if eq { 1 } else { 0 })));
                }
                "compareTo" => {
                    let s1 = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let s2 = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    return Ok(Some(JavaValue::Int(s1.cmp(&s2) as i32)));
                }
                "toCharArray" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let chars: Vec<u16> = s.encode_utf16().collect();
                    let aid = heap.alloc_array(ArrayData::Char(chars));
                    return Ok(Some(JavaValue::Object(Some(aid))));
                }
                "getBytes" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let enc = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id));
                    let bytes = Self::encode_string_bytes(&s, enc.as_deref());
                    let aid = heap.alloc_array(ArrayData::Byte(
                        bytes.into_iter().map(|b| b as i8).collect(),
                    ));
                    return Ok(Some(JavaValue::Object(Some(aid))));
                }
                "valueOf" => {
                    let s = if let Some(first) = args.first() {
                        match first {
                            JavaValue::Int(i) => {
                                if descriptor.contains('C') {
                                    char::from_u32(*i as u32)
                                        .map(|c| c.to_string())
                                        .unwrap_or_default()
                                } else if descriptor.contains('Z') {
                                    if *i != 0 {
                                        "true".to_string()
                                    } else {
                                        "false".to_string()
                                    }
                                } else {
                                    i.to_string()
                                }
                            }
                            JavaValue::Long(l) => l.to_string(),
                            JavaValue::Float(f) => f.to_string(),
                            JavaValue::Double(d) => d.to_string(),
                            JavaValue::Object(Some(oid)) => {
                                if let Some(ObjectData::Array(ArrayData::Char(chars))) =
                                    heap.get(*oid)
                                {
                                    if args.len() >= 3 && descriptor.contains("[CII") {
                                        let offset = args[1].as_int().unwrap_or(0).max(0) as usize;
                                        let len = args[2].as_int().unwrap_or(0).max(0) as usize;
                                        let slice = if offset < chars.len() {
                                            let end = (offset + len).min(chars.len());
                                            &chars[offset..end]
                                        } else {
                                            &[]
                                        };
                                        slice
                                            .iter()
                                            .filter_map(|&c| char::from_u32(c as u32))
                                            .collect()
                                    } else {
                                        chars
                                            .iter()
                                            .filter_map(|&c| char::from_u32(c as u32))
                                            .collect()
                                    }
                                } else {
                                    if let Some(ObjectData::Instance(inst)) = heap.get(*oid) {
                                        if inst.class_name != "java/lang/String"
                                            && inst.class_name != "java/lang/StringBuffer"
                                            && inst.class_name != "java/lang/StringBuilder"
                                            && inst.class_name != "java/lang/Integer"
                                            && inst.class_name != "java/lang/Long"
                                            && inst.class_name != "java/lang/Boolean"
                                            && inst.class_name != "java/lang/Byte"
                                            && inst.class_name != "java/lang/Short"
                                            && inst.class_name != "java/lang/Character"
                                            && inst.class_name != "java/lang/Float"
                                            && inst.class_name != "java/lang/Double"
                                            && inst.class_name != "java/lang/Class"
                                        {
                                            if let Some(m) = class_loader.find_method(
                                                &inst.class_name,
                                                "toString",
                                                "()Ljava/lang/String;",
                                            ) {
                                                if thread_idx < scheduler.threads.len()
                                                    && !m.instructions.is_empty()
                                                {
                                                    let mut to_string_frame = Frame::new(
                                                        inst.class_name.clone(),
                                                        "toString".to_string(),
                                                        "()Ljava/lang/String;".to_string(),
                                                        Arc::clone(&m.instructions),
                                                        m.max_locals,
                                                        m.max_stack,
                                                        m.exception_table.clone(),
                                                        Arc::clone(&m.pc_map),
                                                    )
                                                    .with_method_id(m.method_id);
                                                    to_string_frame.set_local(
                                                        0,
                                                        JavaValue::Object(Some(*oid)),
                                                    );
                                                    scheduler.threads[thread_idx]
                                                        .call_stack
                                                        .push(to_string_frame);
                                                    return Ok(None);
                                                }
                                            }
                                        }
                                    }
                                    Self::object_to_java_string(heap, *oid)
                                }
                            }
                            JavaValue::Object(None) => "null".to_string(),
                        }
                    } else {
                        String::new()
                    };
                    let sid = heap.alloc_string(&s);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "trim" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let utf16: Vec<u16> = s.encode_utf16().collect();
                    let mut start = 0;
                    let mut end = utf16.len();
                    while start < end && utf16[start] <= 0x20 {
                        start += 1;
                    }
                    while end > start && utf16[end - 1] <= 0x20 {
                        end -= 1;
                    }
                    let trimmed = String::from_utf16_lossy(&utf16[start..end]);
                    let sid = heap.alloc_string(&trimmed);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "toLowerCase" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let sid = heap.alloc_string(&s.to_lowercase());
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "toUpperCase" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let sid = heap.alloc_string(&s.to_uppercase());
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "concat" => {
                    let s1 = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let s2 = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let sid = heap.alloc_string(&format!("{}{}", s1, s2));
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "intern" => {
                    if let Some(r_id) = receiver {
                        let interned = heap.intern_existing_string(r_id);
                        return Ok(Some(JavaValue::Object(Some(interned))));
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "regionMatches" => {
                    let (ignore_case, toffset_raw, other_id, ooffset_raw, len_raw) =
                        if args.len() == 5 {
                            (
                                args[0].as_int().unwrap_or(0) != 0,
                                args[1].as_int().unwrap_or(0),
                                args[2].as_object().ok().flatten(),
                                args[3].as_int().unwrap_or(0),
                                args[4].as_int().unwrap_or(0),
                            )
                        } else if args.len() == 4 {
                            (
                                false,
                                args[0].as_int().unwrap_or(0),
                                args[1].as_object().ok().flatten(),
                                args[2].as_int().unwrap_or(0),
                                args[3].as_int().unwrap_or(0),
                            )
                        } else {
                            return Ok(Some(JavaValue::Int(0)));
                        };

                    if toffset_raw < 0 || ooffset_raw < 0 || len_raw < 0 {
                        return Ok(Some(JavaValue::Int(0)));
                    }

                    let this_str = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let other_str = other_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();

                    let this_chars: Vec<char> = this_str.chars().collect();
                    let other_chars: Vec<char> = other_str.chars().collect();

                    let toffset = toffset_raw as usize;
                    let ooffset = ooffset_raw as usize;
                    let len = len_raw as usize;

                    if toffset + len > this_chars.len() || ooffset + len > other_chars.len() {
                        return Ok(Some(JavaValue::Int(0)));
                    }

                    for i in 0..len {
                        let c1 = this_chars[toffset + i];
                        let c2 = other_chars[ooffset + i];
                        if c1 == c2 {
                            continue;
                        }
                        if ignore_case && c1.eq_ignore_ascii_case(&c2) {
                            continue;
                        }
                        return Ok(Some(JavaValue::Int(0)));
                    }
                    return Ok(Some(JavaValue::Int(1)));
                }
                "replace" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let old_c = args.first().and_then(|a| a.as_int().ok()).unwrap_or(0) as u16;
                    let new_c = args.get(1).and_then(|a| a.as_int().ok()).unwrap_or(0) as u16;
                    let s = heap.get_string_utf8(r_id).unwrap_or_default();
                    if let (Some(old_char), Some(new_char)) =
                        (char::from_u32(old_c as u32), char::from_u32(new_c as u32))
                    {
                        let replaced: String = s
                            .chars()
                            .map(|c| if c == old_char { new_char } else { c })
                            .collect();
                        let sid = heap.alloc_string(&replaced);
                        return Ok(Some(JavaValue::Object(Some(sid))));
                    } else {
                        return Ok(Some(JavaValue::Object(Some(r_id))));
                    }
                }
                _ => {}
            }
        }

        // 11. java/lang/StringBuffer
        if cls == "java/lang/StringBuffer" {
            match method_name {
                "<init>" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let init_s = if let Some(arg) = args.first() {
                        if let Ok(Some(sid)) = arg.as_object() {
                            heap.get_string_utf8(sid).unwrap_or_default()
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    };
                    let sid = heap.alloc_string(&init_s);
                    heap.set_field(r_id, "str", JavaValue::Object(Some(sid)));
                    return Ok(None);
                }
                "append" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cur_s = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let app = if let Some(first) = args.first() {
                        match first {
                            JavaValue::Int(i) => {
                                if descriptor.contains('C') {
                                    char::from_u32(*i as u32)
                                        .map(|c| c.to_string())
                                        .unwrap_or_default()
                                } else if descriptor.contains('Z') {
                                    if *i != 0 {
                                        "true".to_string()
                                    } else {
                                        "false".to_string()
                                    }
                                } else {
                                    i.to_string()
                                }
                            }
                            JavaValue::Long(l) => l.to_string(),
                            JavaValue::Float(f) => f.to_string(),
                            JavaValue::Double(d) => d.to_string(),
                            JavaValue::Object(Some(oid)) => {
                                if let Some(ObjectData::Array(ArrayData::Char(chars))) =
                                    heap.get(*oid)
                                {
                                    if args.len() >= 3 && descriptor.contains("[CII") {
                                        let offset = args[1].as_int().unwrap_or(0).max(0) as usize;
                                        let len = args[2].as_int().unwrap_or(0).max(0) as usize;
                                        let slice = if offset < chars.len() {
                                            let end = (offset + len).min(chars.len());
                                            &chars[offset..end]
                                        } else {
                                            &[]
                                        };
                                        slice
                                            .iter()
                                            .filter_map(|&c| char::from_u32(c as u32))
                                            .collect()
                                    } else {
                                        chars
                                            .iter()
                                            .filter_map(|&c| char::from_u32(c as u32))
                                            .collect()
                                    }
                                } else {
                                    Self::object_to_java_string(heap, *oid)
                                }
                            }
                            JavaValue::Object(None) => "null".to_string(),
                        }
                    } else {
                        String::new()
                    };
                    let new_sid = heap.alloc_string(&format!("{}{}", cur_s, app));
                    heap.set_field(r_id, "str", JavaValue::Object(Some(new_sid)));
                    return Ok(Some(JavaValue::Object(Some(r_id))));
                }
                "toString" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let sid = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .unwrap_or_else(|| heap.alloc_string(""));
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "length" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cur_s = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    return Ok(Some(JavaValue::Int(cur_s.chars().count() as i32)));
                }
                "setLength" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cur_s = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let new_len = args[0].as_int().unwrap_or(0).max(0) as usize;
                    let mut chars: Vec<char> = cur_s.chars().collect();
                    if new_len > chars.len() {
                        chars.resize(new_len, '\0');
                    } else {
                        chars.truncate(new_len);
                    }
                    let updated: String = chars.into_iter().collect();
                    let new_sid = heap.alloc_string(&updated);
                    heap.set_field(r_id, "str", JavaValue::Object(Some(new_sid)));
                    return Ok(None);
                }
                "charAt" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cur_s = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let idx = args[0].as_int().unwrap_or(0) as usize;
                    let c = cur_s.chars().nth(idx).unwrap_or('\0') as u32 as i32;
                    return Ok(Some(JavaValue::Int(c)));
                }
                "getChars" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let src_begin = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let src_end = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dst_arr_id = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let dst_begin = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let Some(aid) = dst_arr_id else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                    };
                    let cur_s = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let utf16_chars: Vec<u16> = cur_s.encode_utf16().collect();
                    let src_len = utf16_chars.len() as i32;

                    let dst_len = match heap.get(aid) {
                        Some(ObjectData::Array(ArrayData::Char(chars))) => chars.len() as i32,
                        _ => 0,
                    };

                    if src_begin < 0
                        || dst_begin < 0
                        || src_begin > src_end
                        || src_end > src_len
                        || (dst_begin + (src_end - src_begin)) > dst_len
                    {
                        let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                        return Err(format!(
                            "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                            exc.0
                        ));
                    }

                    if let Some(ObjectData::Array(ArrayData::Char(ref mut chars))) =
                        heap.get_mut(aid)
                    {
                        let count = (src_end - src_begin) as usize;
                        let src_slice = &utf16_chars[src_begin as usize..src_end as usize];
                        chars[dst_begin as usize..dst_begin as usize + count]
                            .copy_from_slice(src_slice);
                    }
                    return Ok(None);
                }
                "delete" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cur_s = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let start = args
                        .first()
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let end = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let chars: Vec<char> = cur_s.chars().collect();
                    let total = chars.len();
                    let real_start = start.min(total);
                    let real_end = end.min(total);
                    let mut new_chars = Vec::new();
                    if real_start < total {
                        new_chars.extend_from_slice(&chars[..real_start]);
                    }
                    if real_end < total {
                        new_chars.extend_from_slice(&chars[real_end..]);
                    }
                    let new_s: String = new_chars.into_iter().collect();
                    let new_sid = heap.alloc_string(&new_s);
                    heap.set_field(r_id, "str", JavaValue::Object(Some(new_sid)));
                    return Ok(Some(JavaValue::Object(Some(r_id))));
                }
                "deleteCharAt" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cur_s = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let idx = args
                        .first()
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let mut chars: Vec<char> = cur_s.chars().collect();
                    if idx < chars.len() {
                        chars.remove(idx);
                    }
                    let new_s: String = chars.into_iter().collect();
                    let new_sid = heap.alloc_string(&new_s);
                    heap.set_field(r_id, "str", JavaValue::Object(Some(new_sid)));
                    return Ok(Some(JavaValue::Object(Some(r_id))));
                }
                "insert" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cur_s = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let offset = args
                        .first()
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let insert_s = if let Some(val) = args.get(1) {
                        match val {
                            JavaValue::Int(i) => {
                                if descriptor.contains("C)") {
                                    char::from_u32(*i as u32)
                                        .map(|c| c.to_string())
                                        .unwrap_or_default()
                                } else if descriptor.contains("Z)") {
                                    if *i != 0 {
                                        "true".to_string()
                                    } else {
                                        "false".to_string()
                                    }
                                } else {
                                    i.to_string()
                                }
                            }
                            JavaValue::Long(l) => l.to_string(),
                            JavaValue::Float(f) => f.to_string(),
                            JavaValue::Double(d) => d.to_string(),
                            JavaValue::Object(Some(oid)) => {
                                if let Some(ObjectData::Array(ArrayData::Char(chars))) =
                                    heap.get(*oid)
                                {
                                    if args.len() >= 4 {
                                        let c_off = args
                                            .get(2)
                                            .and_then(|v| v.as_int().ok())
                                            .unwrap_or(0)
                                            .max(0) as usize;
                                        let c_len = args
                                            .get(3)
                                            .and_then(|v| v.as_int().ok())
                                            .unwrap_or(0)
                                            .max(0) as usize;
                                        let end = (c_off + c_len).min(chars.len());
                                        if c_off < chars.len() {
                                            String::from_utf16_lossy(&chars[c_off..end])
                                        } else {
                                            String::new()
                                        }
                                    } else {
                                        String::from_utf16_lossy(chars)
                                    }
                                } else if let Some(s) = heap.get_string_utf8(*oid) {
                                    s
                                } else {
                                    Self::object_to_java_string(heap, *oid)
                                }
                            }
                            JavaValue::Object(None) => "null".to_string(),
                        }
                    } else {
                        String::new()
                    };
                    let chars: Vec<char> = cur_s.chars().collect();
                    let real_offset = offset.min(chars.len());
                    let mut new_chars = Vec::new();
                    new_chars.extend_from_slice(&chars[..real_offset]);
                    new_chars.extend(insert_s.chars());
                    new_chars.extend_from_slice(&chars[real_offset..]);
                    let new_s: String = new_chars.into_iter().collect();
                    let new_sid = heap.alloc_string(&new_s);
                    heap.set_field(r_id, "str", JavaValue::Object(Some(new_sid)));
                    return Ok(Some(JavaValue::Object(Some(r_id))));
                }
                "reverse" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cur_s = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let rev: String = cur_s.chars().rev().collect();
                    let new_sid = heap.alloc_string(&rev);
                    heap.set_field(r_id, "str", JavaValue::Object(Some(new_sid)));
                    return Ok(Some(JavaValue::Object(Some(r_id))));
                }
                "setCharAt" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cur_s = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let idx_raw = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let ch_code = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let mut chars: Vec<char> = cur_s.chars().collect();
                    if idx_raw < 0 || (idx_raw as usize) >= chars.len() {
                        let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                        return Err(format!(
                            "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                            exc.0
                        ));
                    }
                    if let Some(ch) = char::from_u32(ch_code) {
                        chars[idx_raw as usize] = ch;
                    }
                    let updated: String = chars.into_iter().collect();
                    let new_sid = heap.alloc_string(&updated);
                    heap.set_field(r_id, "str", JavaValue::Object(Some(new_sid)));
                    return Ok(None);
                }
                "ensureCapacity" => {
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 12. java/lang/Integer, Long, Boolean, etc.
        if cls == "java/lang/Integer" {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let v = args.first().copied().unwrap_or(JavaValue::Int(0));
                        heap.set_field(r_id, "value", v);
                    }
                    return Ok(None);
                }
                "intValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "byteValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int((v as i8) as i32)));
                }
                "shortValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int((v as i16) as i32)));
                }
                "longValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Long(v as i64)));
                }
                "floatValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Float(v as f32)));
                }
                "doubleValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Double(v as f64)));
                }
                "valueOf" => {
                    let v = match args.first() {
                        Some(JavaValue::Int(i)) => *i,
                        Some(JavaValue::Object(Some(str_id))) => {
                            if let Some(s) = heap.get_string_utf8(*str_id) {
                                let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10) as u32;
                                i32::from_str_radix(s.trim(), radix).unwrap_or(0)
                            } else {
                                0
                            }
                        }
                        _ => 0,
                    };
                    let obj = heap.alloc_instance("java/lang/Integer");
                    heap.set_field(obj, "value", JavaValue::Int(v));
                    return Ok(Some(JavaValue::Object(Some(obj))));
                }
                "parseInt" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = str_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10) as u32;
                    let val = i32::from_str_radix(s.trim(), radix).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(val)));
                }
                "toString" => {
                    let i = if !args.is_empty() {
                        args[0].as_int().unwrap_or(0)
                    } else {
                        receiver
                            .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                            .unwrap_or(0)
                    };
                    let sid = heap.alloc_string(&i.to_string());
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "toHexString" => {
                    let i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = format!("{:x}", i as u32);
                    let sid = heap.alloc_string(&s);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "toOctalString" => {
                    let i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = format!("{:o}", i as u32);
                    let sid = heap.alloc_string(&s);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "toBinaryString" => {
                    let i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = format!("{:b}", i as u32);
                    let sid = heap.alloc_string(&s);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "equals" => {
                    let other = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let eq = if let (Some(r), Some(o)) = (receiver, other) {
                        heap.get_field(r, "value").as_int() == heap.get_field(o, "value").as_int()
                    } else {
                        false
                    };
                    return Ok(Some(JavaValue::Int(if eq { 1 } else { 0 })));
                }
                "hashCode" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(v)));
                }
                _ => {}
            }
        }

        if cls == "java/lang/Long" {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let v = args.first().copied().unwrap_or(JavaValue::Long(0));
                        heap.set_field(r_id, "value", v);
                    }
                    return Ok(None);
                }
                "longValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_long().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Long(v)));
                }
                "valueOf" => {
                    let v = match args.first() {
                        Some(JavaValue::Long(l)) => *l,
                        Some(JavaValue::Object(Some(str_id))) => {
                            if let Some(s) = heap.get_string_utf8(*str_id) {
                                let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10) as u32;
                                i64::from_str_radix(s.trim(), radix).unwrap_or(0)
                            } else {
                                0
                            }
                        }
                        _ => 0,
                    };
                    let obj = heap.alloc_instance("java/lang/Long");
                    heap.set_field(obj, "value", JavaValue::Long(v));
                    return Ok(Some(JavaValue::Object(Some(obj))));
                }
                "parseLong" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = str_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let val = s.trim().parse::<i64>().unwrap_or(0);
                    return Ok(Some(JavaValue::Long(val)));
                }
                "toString" => {
                    let l = if !args.is_empty() {
                        args[0].as_long().unwrap_or(0)
                    } else {
                        receiver
                            .map(|id| heap.get_field(id, "value").as_long().unwrap_or(0))
                            .unwrap_or(0)
                    };
                    let sid = heap.alloc_string(&l.to_string());
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "toHexString" => {
                    let l = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                    let s = format!("{:x}", l as u64);
                    let sid = heap.alloc_string(&s);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "toOctalString" => {
                    let l = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                    let s = format!("{:o}", l as u64);
                    let sid = heap.alloc_string(&s);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "toBinaryString" => {
                    let l = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                    let s = format!("{:b}", l as u64);
                    let sid = heap.alloc_string(&s);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                _ => {}
            }
        }

        if cls == "java/lang/Boolean" {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let v = args.first().copied().unwrap_or(JavaValue::Int(0));
                        heap.set_field(r_id, "value", v);
                    }
                    return Ok(None);
                }
                "booleanValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "valueOf" => {
                    let v = match args.first() {
                        Some(JavaValue::Int(b)) => *b,
                        Some(JavaValue::Object(Some(str_id))) => {
                            if let Some(s) = heap.get_string_utf8(*str_id) {
                                if s.eq_ignore_ascii_case("true") { 1 } else { 0 }
                            } else {
                                0
                            }
                        }
                        _ => 0,
                    };
                    let obj = heap.alloc_instance("java/lang/Boolean");
                    heap.set_field(obj, "value", JavaValue::Int(v));
                    return Ok(Some(JavaValue::Object(Some(obj))));
                }
                _ => {}
            }
        }

        if cls == "java/lang/Byte" || cls == "java/lang/Short" || cls == "java/lang/Character" {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let v = args.first().copied().unwrap_or(JavaValue::Int(0));
                        heap.set_field(r_id, "value", v);
                    }
                    return Ok(None);
                }
                "byteValue" | "shortValue" | "charValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "toLowerCase" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let low = std::char::from_u32(c)
                        .map(|ch| ch.to_ascii_lowercase() as i32)
                        .unwrap_or(c as i32);
                    return Ok(Some(JavaValue::Int(low)));
                }
                "toUpperCase" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let up = std::char::from_u32(c)
                        .map(|ch| ch.to_ascii_uppercase() as i32)
                        .unwrap_or(c as i32);
                    return Ok(Some(JavaValue::Int(up)));
                }
                "isDigit" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let d = std::char::from_u32(c)
                        .map(|ch| ch.is_ascii_digit())
                        .unwrap_or(false);
                    return Ok(Some(JavaValue::Int(if d { 1 } else { 0 })));
                }
                "isLowerCase" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let low = std::char::from_u32(c)
                        .map(|ch| ch.is_lowercase())
                        .unwrap_or(false);
                    return Ok(Some(JavaValue::Int(if low { 1 } else { 0 })));
                }
                "isUpperCase" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let up = std::char::from_u32(c)
                        .map(|ch| ch.is_uppercase())
                        .unwrap_or(false);
                    return Ok(Some(JavaValue::Int(if up { 1 } else { 0 })));
                }
                "digit" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10);
                    let res = if (2..=36).contains(&radix) {
                        std::char::from_u32(c)
                            .and_then(|ch| ch.to_digit(radix as u32))
                            .map(|d| d as i32)
                            .unwrap_or(-1)
                    } else {
                        -1
                    };
                    return Ok(Some(JavaValue::Int(res)));
                }
                "forDigit" => {
                    let digit = args.first().and_then(|v| v.as_int().ok()).unwrap_or(-1);
                    let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10);
                    let res = if (2..=36).contains(&radix) && (0..radix).contains(&digit) {
                        std::char::from_digit(digit as u32, radix as u32)
                            .map(|ch| ch as i32)
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    return Ok(Some(JavaValue::Int(res)));
                }
                "parseShort" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = str_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10) as u32;
                    let val = i16::from_str_radix(s.trim(), radix).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(val as i32)));
                }
                "parseByte" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = str_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10) as u32;
                    let val = i8::from_str_radix(s.trim(), radix).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(val as i32)));
                }
                _ => {}
            }
        }

        if cls == "java/lang/Float" {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let v = match args.first() {
                            Some(JavaValue::Float(f)) => *f,
                            Some(JavaValue::Double(d)) => *d as f32,
                            Some(JavaValue::Object(Some(sid))) => heap
                                .get_string_utf8(*sid)
                                .and_then(|s| s.trim().parse::<f32>().ok())
                                .unwrap_or(0.0),
                            _ => 0.0,
                        };
                        heap.set_field(r_id, "value", JavaValue::Float(v));
                    }
                    return Ok(None);
                }
                "floatValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Float(v)));
                }
                "doubleValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Double(v as f64)));
                }
                "intValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Int(v as i32)));
                }
                "longValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Long(v as i64)));
                }
                "byteValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Int(v as i32 as i8 as i32)));
                }
                "shortValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Int(v as i32 as i16 as i32)));
                }
                "parseFloat" => {
                    let sid = match args.first().and_then(|v| v.as_object().ok()).flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };
                    let s = heap.get_string_utf8(sid).unwrap_or_default();
                    let trimmed = s.trim().trim_end_matches(['f', 'F', 'd', 'D']);
                    match trimmed.parse::<f32>() {
                        Ok(f) => return Ok(Some(JavaValue::Float(f))),
                        Err(_) => {
                            let exc = heap.alloc_instance("java/lang/NumberFormatException");
                            return Err(format!(
                                "EXC:java/lang/NumberFormatException:{}",
                                exc.0
                            ));
                        }
                    }
                }
                "valueOf" => {
                    let f = match args.first() {
                        Some(JavaValue::Float(f)) => *f,
                        Some(JavaValue::Object(Some(sid))) => {
                            let s = heap.get_string_utf8(*sid).unwrap_or_default();
                            let trimmed = s.trim().trim_end_matches(['f', 'F', 'd', 'D']);
                            match trimmed.parse::<f32>() {
                                Ok(v) => v,
                                Err(_) => {
                                    let exc =
                                        heap.alloc_instance("java/lang/NumberFormatException");
                                    return Err(format!(
                                        "EXC:java/lang/NumberFormatException:{}",
                                        exc.0
                                    ));
                                }
                            }
                        }
                        _ => 0.0,
                    };
                    let obj = heap.alloc_instance("java/lang/Float");
                    heap.set_field(obj, "value", JavaValue::Float(f));
                    return Ok(Some(JavaValue::Object(Some(obj))));
                }
                "toString" => {
                    let f = if let Some(r_id) = receiver {
                        heap.get_field(r_id, "value").as_float().unwrap_or(0.0)
                    } else {
                        args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0)
                    };
                    let s = if f.fract() == 0.0 && f.is_finite() {
                        format!("{:.1}", f)
                    } else {
                        f.to_string()
                    };
                    let sid = heap.alloc_string(&s);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "floatToIntBits" => {
                    let f = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let bits = if f.is_nan() {
                        0x7fc00000u32 as i32
                    } else {
                        f.to_bits() as i32
                    };
                    return Ok(Some(JavaValue::Int(bits)));
                }
                "intBitsToFloat" => {
                    let bits = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    return Ok(Some(JavaValue::Float(f32::from_bits(bits))));
                }
                "isNaN" => {
                    let f = if let Some(r_id) = receiver {
                        heap.get_field(r_id, "value").as_float().unwrap_or(0.0)
                    } else {
                        args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0)
                    };
                    return Ok(Some(JavaValue::Int(if f.is_nan() { 1 } else { 0 })));
                }
                "isInfinite" => {
                    let f = if let Some(r_id) = receiver {
                        heap.get_field(r_id, "value").as_float().unwrap_or(0.0)
                    } else {
                        args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0)
                    };
                    return Ok(Some(JavaValue::Int(if f.is_infinite() { 1 } else { 0 })));
                }
                "hashCode" => {
                    let f = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Int(f.to_bits() as i32)));
                }
                "equals" => {
                    let f1 = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    let eq = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|oid| heap.get_field(oid, "value").as_float().ok())
                        .map(|f2| (f1.is_nan() && f2.is_nan()) || f1.to_bits() == f2.to_bits())
                        .unwrap_or(false);
                    return Ok(Some(JavaValue::Int(if eq { 1 } else { 0 })));
                }
                _ => {}
            }
        }

        if cls == "java/lang/Double" {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let v = match args.first() {
                            Some(JavaValue::Double(d)) => *d,
                            Some(JavaValue::Float(f)) => *f as f64,
                            Some(JavaValue::Object(Some(sid))) => heap
                                .get_string_utf8(*sid)
                                .and_then(|s| s.trim().parse::<f64>().ok())
                                .unwrap_or(0.0),
                            _ => 0.0,
                        };
                        heap.set_field(r_id, "value", JavaValue::Double(v));
                    }
                    return Ok(None);
                }
                "doubleValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Double(v)));
                }
                "floatValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Float(v as f32)));
                }
                "intValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Int(v as i32)));
                }
                "longValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Long(v as i64)));
                }
                "byteValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Int(v as i32 as i8 as i32)));
                }
                "shortValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Ok(Some(JavaValue::Int(v as i32 as i16 as i32)));
                }
                "parseDouble" => {
                    let sid = match args.first().and_then(|v| v.as_object().ok()).flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };
                    let s = heap.get_string_utf8(sid).unwrap_or_default();
                    let trimmed = s.trim().trim_end_matches(['f', 'F', 'd', 'D']);
                    match trimmed.parse::<f64>() {
                        Ok(d) => return Ok(Some(JavaValue::Double(d))),
                        Err(_) => {
                            let exc = heap.alloc_instance("java/lang/NumberFormatException");
                            return Err(format!(
                                "EXC:java/lang/NumberFormatException:{}",
                                exc.0
                            ));
                        }
                    }
                }
                "valueOf" => {
                    let d = match args.first() {
                        Some(JavaValue::Double(d)) => *d,
                        Some(JavaValue::Object(Some(sid))) => {
                            let s = heap.get_string_utf8(*sid).unwrap_or_default();
                            let trimmed = s.trim().trim_end_matches(['f', 'F', 'd', 'D']);
                            match trimmed.parse::<f64>() {
                                Ok(v) => v,
                                Err(_) => {
                                    let exc =
                                        heap.alloc_instance("java/lang/NumberFormatException");
                                    return Err(format!(
                                        "EXC:java/lang/NumberFormatException:{}",
                                        exc.0
                                    ));
                                }
                            }
                        }
                        _ => 0.0,
                    };
                    let obj = heap.alloc_instance("java/lang/Double");
                    heap.set_field(obj, "value", JavaValue::Double(d));
                    return Ok(Some(JavaValue::Object(Some(obj))));
                }
                "toString" => {
                    let d = if let Some(r_id) = receiver {
                        heap.get_field(r_id, "value").as_double().unwrap_or(0.0)
                    } else {
                        args.first().and_then(|v| v.as_double().ok()).unwrap_or(0.0)
                    };
                    let s = if d.fract() == 0.0 && d.is_finite() {
                        format!("{:.1}", d)
                    } else {
                        d.to_string()
                    };
                    let sid = heap.alloc_string(&s);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "doubleToLongBits" => {
                    let d = args.first().and_then(|v| v.as_double().ok()).unwrap_or(0.0);
                    let bits = if d.is_nan() {
                        0x7ff8000000000000u64 as i64
                    } else {
                        d.to_bits() as i64
                    };
                    return Ok(Some(JavaValue::Long(bits)));
                }
                "longBitsToDouble" => {
                    let bits = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0) as u64;
                    return Ok(Some(JavaValue::Double(f64::from_bits(bits))));
                }
                "isNaN" => {
                    let d = if let Some(r_id) = receiver {
                        heap.get_field(r_id, "value").as_double().unwrap_or(0.0)
                    } else {
                        args.first().and_then(|v| v.as_double().ok()).unwrap_or(0.0)
                    };
                    return Ok(Some(JavaValue::Int(if d.is_nan() { 1 } else { 0 })));
                }
                "isInfinite" => {
                    let d = if let Some(r_id) = receiver {
                        heap.get_field(r_id, "value").as_double().unwrap_or(0.0)
                    } else {
                        args.first().and_then(|v| v.as_double().ok()).unwrap_or(0.0)
                    };
                    return Ok(Some(JavaValue::Int(if d.is_infinite() { 1 } else { 0 })));
                }
                "hashCode" => {
                    let d = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    let bits = d.to_bits();
                    return Ok(Some(JavaValue::Int((bits ^ (bits >> 32)) as i32)));
                }
                "equals" => {
                    let d1 = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    let eq = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|oid| heap.get_field(oid, "value").as_double().ok())
                        .map(|d2| (d1.is_nan() && d2.is_nan()) || d1.to_bits() == d2.to_bits())
                        .unwrap_or(false);
                    return Ok(Some(JavaValue::Int(if eq { 1 } else { 0 })));
                }
                _ => {}
            }
        }

        // 12b. java/util/Calendar
        if cls == "java/util/Calendar" || class_loader.is_instance_of(&cls, "java/util/Calendar") {
            match method_name {
                "getInstance" => {
                    let cal = heap.alloc_instance("java/util/Calendar");
                    return Ok(Some(JavaValue::Object(Some(cal))));
                }
                "get" => {
                    let field = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    // Standard Calendar fields in CLDC:
                    // YEAR = 1, MONTH = 2 (0-based), DATE = 5, HOUR = 10, HOUR_OF_DAY = 11,
                    // MINUTE = 12, SECOND = 13, MILLISECOND = 14, DAY_OF_WEEK = 7
                    let val = match field {
                        1 => 2026,
                        2 => 9,   // October (0-indexed)
                        5 => 25,  // 25th
                        7 => 1,   // Sunday
                        11 => 12, // 12h
                        12 => 0,
                        13 => 0,
                        14 => 0,
                        _ => 0,
                    };
                    return Ok(Some(JavaValue::Int(val)));
                }
                "setTime" | "setTimeZone" | "set" | "setTimeInMillis" => {
                    return Ok(None);
                }
                "getTime" => {
                    let date_id = heap.alloc_instance("java/util/Date");
                    let now = if scheduler.current_time_ms > 0 {
                        scheduler.current_time_ms as i64
                    } else {
                        1792940000000i64
                    };
                    heap.set_field(date_id, "fastTime", JavaValue::Long(now));
                    context.dates.insert(date_id, now);
                    return Ok(Some(JavaValue::Object(Some(date_id))));
                }
                "getTimeInMillis" => {
                    return Ok(Some(JavaValue::Long(1792940000000i64)));
                }
                _ => {}
            }
        }

        // 12b2. java/util/TimeZone
        if cls == "java/util/TimeZone" || class_loader.is_instance_of(&cls, "java/util/TimeZone") {
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Ok(None);
                    }
                }
                "getDefault" | "getTimeZone" => {
                    let tz_id = heap.alloc_instance("java/util/TimeZone");
                    let id_str = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_else(|| "UTC".to_string());
                    let s_obj = heap.alloc_string(&id_str);
                    heap.set_field(tz_id, "ID", JavaValue::Object(Some(s_obj)));
                    return Ok(Some(JavaValue::Object(Some(tz_id))));
                }
                "getID" => {
                    if let Some(r_id) = receiver {
                        let id_val = heap.get_field(r_id, "ID");
                        if matches!(id_val, JavaValue::Object(Some(_))) {
                            return Ok(Some(id_val));
                        }
                    }
                    let s_obj = heap.alloc_string("UTC");
                    return Ok(Some(JavaValue::Object(Some(s_obj))));
                }
                "getRawOffset" | "getOffset" => return Ok(Some(JavaValue::Int(0))),
                "useDaylightTime" => return Ok(Some(JavaValue::Int(0))),
                "getAvailableIDs" => {
                    let utc = heap.alloc_string("UTC");
                    let arr = heap.alloc_array(ArrayData::Reference(vec![Some(utc)]));
                    return Ok(Some(JavaValue::Object(Some(arr))));
                }
                _ => {}
            }
        }

        // 12c. java/util/Date
        if cls == "java/util/Date" || class_loader.is_instance_of(&cls, "java/util/Date") {
            let r_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let default_now = if scheduler.current_time_ms > 0 {
                        scheduler.current_time_ms as i64
                    } else {
                        1792940000000i64
                    };
                    let time = args
                        .first()
                        .and_then(|first| first.as_long().ok())
                        .unwrap_or(default_now);
                    heap.set_field(r_id, "fastTime", JavaValue::Long(time));
                    context.dates.insert(r_id, time);
                    return Ok(None);
                }
                "getTime" => {
                    let default_now = if scheduler.current_time_ms > 0 {
                        scheduler.current_time_ms as i64
                    } else {
                        1792940000000i64
                    };
                    let time = context.dates.get(&r_id).copied().unwrap_or_else(|| {
                        heap.get_field(r_id, "fastTime")
                            .as_long()
                            .unwrap_or(default_now)
                    });
                    return Ok(Some(JavaValue::Long(time)));
                }
                "setTime" => {
                    let time = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                    heap.set_field(r_id, "fastTime", JavaValue::Long(time));
                    context.dates.insert(r_id, time);
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 12d. java/security/MessageDigest
        if cls == "java/security/MessageDigest"
            || class_loader.is_instance_of(&cls, "java/security/MessageDigest")
        {
            let r_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "getInstance" => {
                    let algo_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let algo = algo_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_else(|| "MD5".to_string())
                        .to_uppercase();
                    let md_id = heap.alloc_instance("java/security/MessageDigest");
                    context.message_digests.insert(
                        md_id,
                        crate::bridge::context::MessageDigestState {
                            algorithm: algo,
                            buffer: Vec::new(),
                        },
                    );
                    return Ok(Some(JavaValue::Object(Some(md_id))));
                }
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Ok(None);
                    }
                }
                "update" => {
                    let state = context.message_digests.entry(r_id).or_default();
                    if args.len() == 1 {
                        if let Ok(v) = args[0].as_int() {
                            state.buffer.push(v as u8);
                            return Ok(None);
                        } else if let Ok(arr_opt) = args[0].as_object() {
                            let arr_id = match arr_opt {
                                Some(id) => id,
                                None => {
                                    let exc = heap.alloc_instance("java/lang/NullPointerException");
                                    return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                                }
                            };
                            if let Some(ObjectData::Array(ArrayData::Byte(bytes))) = heap.get(arr_id) {
                                state.buffer.extend(bytes.iter().map(|&b| b as u8));
                            }
                            return Ok(None);
                        }
                    } else if args.len() >= 3 {
                        let arr_id = match args[0].as_object().ok().flatten() {
                            Some(id) => id,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                            }
                        };
                        let offset = args[1].as_int().unwrap_or(0);
                        let len = args[2].as_int().unwrap_or(0);
                        if offset < 0 || len < 0 {
                            let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                            return Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0));
                        }
                        if let Some(ObjectData::Array(ArrayData::Byte(bytes))) = heap.get(arr_id) {
                            let u_offset = offset as usize;
                            let u_len = len as usize;
                            if u_offset + u_len > bytes.len() {
                                let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0));
                            }
                            state
                                .buffer
                                .extend(bytes[u_offset..u_offset + u_len].iter().map(|&b| b as u8));
                        }
                        return Ok(None);
                    }
                    return Ok(None);
                }
                "digest" => {
                    let state = context.message_digests.entry(r_id).or_default();
                    if let Some(first) = args.first() {
                        if args.len() == 1 {
                            // digest(byte[] input)
                            let arr_id = match first.as_object().ok().flatten() {
                                Some(id) => id,
                                None => {
                                    let exc = heap.alloc_instance("java/lang/NullPointerException");
                                    return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                                }
                            };
                            if let Some(ObjectData::Array(ArrayData::Byte(bytes))) = heap.get(arr_id) {
                                state.buffer.extend(bytes.iter().map(|&b| b as u8));
                            }
                        } else if args.len() >= 3 {
                            // digest(byte[] buf, int offset, int len) -> int
                            let arr_id = match first.as_object().ok().flatten() {
                                Some(id) => id,
                                None => {
                                    let exc = heap.alloc_instance("java/lang/NullPointerException");
                                    return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                                }
                            };
                            let offset = args[1].as_int().unwrap_or(0);
                            let len = args[2].as_int().unwrap_or(0);
                            let digest_bytes = if state.algorithm.contains("SHA") {
                                crate::cldc::sha1_digest(&state.buffer).to_vec()
                            } else {
                                crate::cldc::md5_digest(&state.buffer).to_vec()
                            };
                            state.buffer.clear();

                            if offset < 0
                                || len < 0
                                || (offset as usize + digest_bytes.len())
                                    > (offset as usize + len as usize)
                            {
                                let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0));
                            }
                            if let Some(dst_obj) = heap.get_mut(arr_id) {
                                if let Some(ArrayData::Byte(target_bytes)) = dst_obj.as_array_mut() {
                                    let u_offset = offset as usize;
                                    if u_offset + digest_bytes.len() > target_bytes.len() {
                                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                        return Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0));
                                    }
                                    for (i, &b) in digest_bytes.iter().enumerate() {
                                        target_bytes[u_offset + i] = b as i8;
                                    }
                                    return Ok(Some(JavaValue::Int(digest_bytes.len() as i32)));
                                }
                            }
                            return Ok(Some(JavaValue::Int(0)));
                        }
                    }
                    // digest() -> byte[]
                    let digest_bytes = if state.algorithm.contains("SHA") {
                        crate::cldc::sha1_digest(&state.buffer).to_vec()
                    } else {
                        crate::cldc::md5_digest(&state.buffer).to_vec()
                    };
                    state.buffer.clear();
                    let out_arr = heap.alloc_array(ArrayData::Byte(
                        digest_bytes.into_iter().map(|b| b as i8).collect(),
                    ));
                    return Ok(Some(JavaValue::Object(Some(out_arr))));
                }
                "reset" => {
                    if let Some(state) = context.message_digests.get_mut(&r_id) {
                        state.buffer.clear();
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 13. java/util/Vector & java/util/Stack
        if cls == "java/util/Vector"
            || cls == "java/util/Stack"
            || class_loader.is_instance_of(&cls, "java/util/Vector")
            || class_loader.is_instance_of(&cls, "java/util/Stack")
        {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let elements_id =
                            heap.alloc_array(ArrayData::Reference(Vec::with_capacity(16)));
                        heap.set_field(r_id, "elementData", JavaValue::Object(Some(elements_id)));
                        heap.set_field(r_id, "elementCount", JavaValue::Int(0));
                    }
                    return Ok(None);
                }
                "addElement" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let elem = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get_mut(eid)
                        {
                            v.push(elem);
                            let count = v.len() as i32;
                            heap.set_field(r_id, "elementCount", JavaValue::Int(count));
                        }
                    }
                    return Ok(None);
                }
                "elementAt" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let idx = args[0].as_int().unwrap_or(0) as usize;
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(eid) {
                            let elem = v.get(idx).copied().flatten();
                            return Ok(Some(JavaValue::Object(elem)));
                        }
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "setElementAt" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let elem = args[0].as_object().ok().flatten();
                    let idx = args[1].as_int().unwrap_or(0) as usize;
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get_mut(eid)
                        {
                            if idx < v.len() {
                                v[idx] = elem;
                            }
                        }
                    }
                    return Ok(None);
                }
                "size" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let count = heap.get_field(r_id, "elementCount").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(count)));
                }
                "isEmpty" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let count = heap.get_field(r_id, "elementCount").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(if count == 0 { 1 } else { 0 })));
                }
                "removeAllElements" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get_mut(eid)
                        {
                            v.clear();
                            heap.set_field(r_id, "elementCount", JavaValue::Int(0));
                        }
                    }
                    return Ok(None);
                }
                "removeElementAt" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let idx = args[0].as_int().unwrap_or(0) as usize;
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get_mut(eid)
                        {
                            if idx < v.len() {
                                v.remove(idx);
                                let count = v.len() as i32;
                                heap.set_field(r_id, "elementCount", JavaValue::Int(count));
                            }
                        }
                    }
                    return Ok(None);
                }
                "insertElementAt" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let elem = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let idx = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get_mut(eid)
                        {
                            let insert_pos = idx.min(v.len());
                            v.insert(insert_pos, elem);
                            let count = v.len() as i32;
                            heap.set_field(r_id, "elementCount", JavaValue::Int(count));
                        }
                    }
                    return Ok(None);
                }
                "removeElement" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let elem = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        let pos = if let Some(ObjectData::Array(ArrayData::Reference(v))) =
                            heap.get(eid)
                        {
                            v.iter()
                                .position(|&x| Self::java_objects_equal(heap, x, elem))
                        } else {
                            None
                        };
                        if let Some(p) = pos {
                            if let Some(ObjectData::Array(ArrayData::Reference(v))) =
                                heap.get_mut(eid)
                            {
                                v.remove(p);
                                let count = v.len() as i32;
                                heap.set_field(r_id, "elementCount", JavaValue::Int(count));
                                return Ok(Some(JavaValue::Int(1)));
                            }
                        }
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "contains" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let elem = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(eid) {
                            let found = v.iter().any(|&x| Self::java_objects_equal(heap, x, elem));
                            return Ok(Some(JavaValue::Int(if found { 1 } else { 0 })));
                        }
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "indexOf" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let elem = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let start_from = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(eid) {
                            for (i, &item) in v.iter().enumerate().skip(start_from) {
                                if Self::java_objects_equal(heap, item, elem) {
                                    return Ok(Some(JavaValue::Int(i as i32)));
                                }
                            }
                        }
                    }
                    return Ok(Some(JavaValue::Int(-1)));
                }
                "lastIndexOf" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let elem = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(eid) {
                            if let Some(pos) = v
                                .iter()
                                .rposition(|&x| Self::java_objects_equal(heap, x, elem))
                            {
                                return Ok(Some(JavaValue::Int(pos as i32)));
                            }
                        }
                    }
                    return Ok(Some(JavaValue::Int(-1)));
                }
                "firstElement" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(eid) {
                            if let Some(&first) = v.first() {
                                return Ok(Some(JavaValue::Object(first)));
                            }
                        }
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "lastElement" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(eid) {
                            if let Some(&last) = v.last() {
                                return Ok(Some(JavaValue::Object(last)));
                            }
                        }
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "copyInto" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let dst_arr_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let (Some(eid), Some(did)) = (ed_id, dst_arr_id) {
                        let src_vec = if let Some(ObjectData::Array(ArrayData::Reference(v))) =
                            heap.get(eid)
                        {
                            v.clone()
                        } else {
                            Vec::new()
                        };
                        if let Some(ObjectData::Array(ArrayData::Reference(dst))) =
                            heap.get_mut(did)
                        {
                            for (i, elem) in src_vec.iter().enumerate() {
                                if i < dst.len() {
                                    dst[i] = *elem;
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                "elements" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let enum_obj = heap.alloc_instance("java/util/VectorEnumerator");
                    heap.set_field(enum_obj, "target", JavaValue::Object(Some(r_id)));
                    heap.set_field(enum_obj, "cursor", JavaValue::Int(0));
                    return Ok(Some(JavaValue::Object(Some(enum_obj))));
                }
                "capacity" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    let cap = ed_id
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_array())
                        .map(|a| a.len())
                        .unwrap_or(16);
                    return Ok(Some(JavaValue::Int(cap as i32)));
                }
                "ensureCapacity" | "trimToSize" => {
                    return Ok(None);
                }
                "setSize" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let new_size = args
                        .first()
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get_mut(eid)
                        {
                            v.resize(new_size, None);
                            heap.set_field(r_id, "elementCount", JavaValue::Int(new_size as i32));
                        }
                    }
                    return Ok(None);
                }
                "push" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let elem = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get_mut(eid)
                        {
                            v.push(elem);
                            let count = v.len() as i32;
                            heap.set_field(r_id, "elementCount", JavaValue::Int(count));
                        }
                    }
                    return Ok(Some(JavaValue::Object(elem)));
                }
                "pop" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get_mut(eid)
                        {
                            if let Some(item) = v.pop() {
                                let count = v.len() as i32;
                                heap.set_field(r_id, "elementCount", JavaValue::Int(count));
                                return Ok(Some(JavaValue::Object(item)));
                            }
                        }
                    }
                    let exc = heap.alloc_instance("java/util/EmptyStackException");
                    return Err(format!("EXC:java/util/EmptyStackException:{}", exc.0));
                }
                "peek" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(eid) {
                            if let Some(&item) = v.last() {
                                return Ok(Some(JavaValue::Object(item)));
                            }
                        }
                    }
                    let exc = heap.alloc_instance("java/util/EmptyStackException");
                    return Err(format!("EXC:java/util/EmptyStackException:{}", exc.0));
                }
                "empty" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(eid) {
                            return Ok(Some(JavaValue::Int(if v.is_empty() { 1 } else { 0 })));
                        }
                    }
                    return Ok(Some(JavaValue::Int(1)));
                }
                "search" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let target = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(eid) {
                            for (idx, &item) in v.iter().rev().enumerate() {
                                if item == target {
                                    return Ok(Some(JavaValue::Int((idx + 1) as i32)));
                                }
                            }
                        }
                    }
                    return Ok(Some(JavaValue::Int(-1)));
                }
                _ => {}
            }
        }

        // 14. java/util/Hashtable
        if cls == "java/util/Hashtable" || class_loader.is_instance_of(&cls, "java/util/Hashtable") {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let keys_id = heap.alloc_array(ArrayData::Reference(Vec::new()));
                        let vals_id = heap.alloc_array(ArrayData::Reference(Vec::new()));
                        heap.set_field(r_id, "keys", JavaValue::Object(Some(keys_id)));
                        heap.set_field(r_id, "vals", JavaValue::Object(Some(vals_id)));
                    }
                    return Ok(None);
                }
                "put" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let key = args[0].as_object().ok().flatten();
                    let val = args[1].as_object().ok().flatten();
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();

                    if let (Some(kid), Some(vid)) = (keys_id, vals_id) {
                        let found_idx =
                            if let Some(ObjectData::Array(ArrayData::Reference(k_vec))) =
                                heap.get(kid)
                            {
                                k_vec
                                    .iter()
                                    .position(|&k| Self::java_objects_equal(heap, k, key))
                            } else {
                                None
                            };

                        let mut replaced = None;
                        if let Some(idx) = found_idx {
                            if let Some(ObjectData::Array(ArrayData::Reference(v_vec))) =
                                heap.get_mut(vid)
                            {
                                replaced = v_vec.get(idx).copied().flatten();
                                v_vec[idx] = val;
                            }
                        } else {
                            if let Some(ObjectData::Array(ArrayData::Reference(k_vec))) =
                                heap.get_mut(kid)
                            {
                                k_vec.push(key);
                            }
                            if let Some(ObjectData::Array(ArrayData::Reference(v_vec))) =
                                heap.get_mut(vid)
                            {
                                v_vec.push(val);
                            }
                        }
                        return Ok(Some(JavaValue::Object(replaced)));
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "get" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let key = args[0].as_object().ok().flatten();
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();

                    if let (Some(kid), Some(vid)) = (keys_id, vals_id) {
                        if let (
                            Some(ObjectData::Array(ArrayData::Reference(k_vec))),
                            Some(ObjectData::Array(ArrayData::Reference(v_vec))),
                        ) = (heap.get(kid), heap.get(vid))
                        {
                            for (i, &k) in k_vec.iter().enumerate() {
                                if Self::java_objects_equal(heap, k, key) {
                                    return Ok(Some(JavaValue::Object(
                                        v_vec.get(i).copied().flatten(),
                                    )));
                                }
                            }
                        }
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "containsKey" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let key = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    if let Some(kid) = keys_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(k_vec))) = heap.get(kid)
                        {
                            let found = k_vec
                                .iter()
                                .any(|&k| Self::java_objects_equal(heap, k, key));
                            return Ok(Some(JavaValue::Int(if found { 1 } else { 0 })));
                        }
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "contains" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let val = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();
                    if let Some(vid) = vals_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v_vec))) = heap.get(vid)
                        {
                            let found = v_vec
                                .iter()
                                .any(|&v| Self::java_objects_equal(heap, v, val));
                            return Ok(Some(JavaValue::Int(if found { 1 } else { 0 })));
                        }
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "remove" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let key = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();

                    if let (Some(kid), Some(vid)) = (keys_id, vals_id) {
                        let found_idx =
                            if let Some(ObjectData::Array(ArrayData::Reference(k_vec))) =
                                heap.get(kid)
                            {
                                k_vec
                                    .iter()
                                    .position(|&k| Self::java_objects_equal(heap, k, key))
                            } else {
                                None
                            };

                        if let Some(idx) = found_idx {
                            if let Some(ObjectData::Array(ArrayData::Reference(k_vec))) =
                                heap.get_mut(kid)
                            {
                                k_vec.remove(idx);
                            }
                            let removed_val =
                                if let Some(ObjectData::Array(ArrayData::Reference(v_vec))) =
                                    heap.get_mut(vid)
                                {
                                    if idx < v_vec.len() {
                                        v_vec.remove(idx)
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };
                            return Ok(Some(JavaValue::Object(removed_val)));
                        }
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "size" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let len = keys_id
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(len as i32)));
                }
                "isEmpty" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let len = keys_id
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(if len == 0 { 1 } else { 0 })));
                }
                "clear" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();
                    if let Some(kid) = keys_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(k))) = heap.get_mut(kid)
                        {
                            k.clear();
                        }
                    }
                    if let Some(vid) = vals_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get_mut(vid)
                        {
                            v.clear();
                        }
                    }
                    return Ok(None);
                }
                "keys" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let enum_obj = heap.alloc_instance("java/util/HashtableEnumerator");
                    heap.set_field(enum_obj, "array", JavaValue::Object(keys_id));
                    heap.set_field(enum_obj, "cursor", JavaValue::Int(0));
                    return Ok(Some(JavaValue::Object(Some(enum_obj))));
                }
                "elements" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();
                    let enum_obj = heap.alloc_instance("java/util/HashtableEnumerator");
                    heap.set_field(enum_obj, "array", JavaValue::Object(vals_id));
                    heap.set_field(enum_obj, "cursor", JavaValue::Int(0));
                    return Ok(Some(JavaValue::Object(Some(enum_obj))));
                }
                _ => {}
            }
        }

        // 14.1 java/util/Enumeration
        if cls.ends_with("Enumerator") || cls == "java/util/Enumeration" {
            match method_name {
                "hasMoreElements" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cursor = heap.get_field(r_id, "cursor").as_int().unwrap_or(0);
                    let arr_id = heap
                        .get_field(r_id, "array")
                        .as_object()
                        .ok()
                        .flatten()
                        .or_else(|| {
                            let target =
                                heap.get_field(r_id, "target").as_object().ok().flatten()?;
                            heap.get_field(target, "elementData")
                                .as_object()
                                .ok()
                                .flatten()
                        });
                    let len = arr_id
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(if (cursor as usize) < len {
                        1
                    } else {
                        0
                    })));
                }
                "nextElement" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cursor = heap.get_field(r_id, "cursor").as_int().unwrap_or(0);
                    heap.set_field(r_id, "cursor", JavaValue::Int(cursor + 1));
                    let arr_id = heap
                        .get_field(r_id, "array")
                        .as_object()
                        .ok()
                        .flatten()
                        .or_else(|| {
                            let target =
                                heap.get_field(r_id, "target").as_object().ok().flatten()?;
                            heap.get_field(target, "elementData")
                                .as_object()
                                .ok()
                                .flatten()
                        });
                    if let Some(aid) = arr_id {
                        if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(aid) {
                            if let Some(elem) = v.get(cursor as usize).copied().flatten() {
                                return Ok(Some(JavaValue::Object(Some(elem))));
                            }
                        }
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                _ => {}
            }
        }

        // 15. java/util/Random
        if cls == "java/util/Random" || class_loader.is_instance_of(&cls, "java/util/Random") {
            let next_bits = |bits: u32,
                             heap: &mut Heap,
                             receiver: Option<ObjectId>,
                             context: &mut VmContext|
             -> i32 {
                let r_id = receiver.unwrap_or(ObjectId(0));
                let mut seed = heap
                    .get_field(r_id, "seed")
                    .as_long()
                    .unwrap_or(context.rng_seed as i64) as u64;
                seed = (seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & ((1u64 << 48) - 1);
                heap.set_field(r_id, "seed", JavaValue::Long(seed as i64));
                context.rng_seed = seed;
                (seed >> (48 - bits.clamp(1, 32))) as i32
            };
            match method_name {
                "<init>" => {
                    let seed = args
                        .first()
                        .and_then(|v| v.as_long().ok())
                        .map(|l| l as u64)
                        .unwrap_or(context.rng_seed);
                    if let Some(r_id) = receiver {
                        heap.set_field(r_id, "seed", JavaValue::Long(seed as i64));
                    }
                    return Ok(None);
                }
                "setSeed" => {
                    let seed = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0) as u64;
                    if let Some(r_id) = receiver {
                        heap.set_field(r_id, "seed", JavaValue::Long(seed as i64));
                    }
                    return Ok(None);
                }
                "next" => {
                    let bits = args.first().and_then(|v| v.as_int().ok()).unwrap_or(32) as u32;
                    return Ok(Some(JavaValue::Int(next_bits(bits, heap, receiver, context))));
                }
                "nextInt" => {
                    if let Some(first) = args.first() {
                        let n = first.as_int().unwrap_or(1);
                        if n <= 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            ));
                        }
                        let raw_val = next_bits(31, heap, receiver, context);
                        return Ok(Some(JavaValue::Int((raw_val % n).abs())));
                    }
                    return Ok(Some(JavaValue::Int(next_bits(32, heap, receiver, context))));
                }
                "nextLong" => {
                    let hi = next_bits(32, heap, receiver, context) as i64;
                    let lo = next_bits(32, heap, receiver, context) as i64;
                    return Ok(Some(JavaValue::Long((hi << 32) | (lo & 0xFFFF_FFFF))));
                }
                "nextFloat" => {
                    let v = (next_bits(24, heap, receiver, context) as u32) as f32 / ((1u32 << 24) as f32);
                    return Ok(Some(JavaValue::Float(v)));
                }
                "nextDouble" => {
                    let hi = (next_bits(26, heap, receiver, context) as u64) << 27;
                    let lo = next_bits(27, heap, receiver, context) as u64;
                    let v = (hi + lo) as f64 / ((1u64 << 53) as f64);
                    return Ok(Some(JavaValue::Double(v)));
                }
                "nextBoolean" => {
                    let b = next_bits(1, heap, receiver, context) != 0;
                    return Ok(Some(JavaValue::Int(if b { 1 } else { 0 })));
                }
                "nextBytes" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let len = match heap.get(arr_id) {
                            Some(ObjectData::Array(ArrayData::Byte(v))) => v.len(),
                            _ => 0,
                        };
                        let mut bytes = Vec::with_capacity(len);
                        for _ in 0..len {
                            bytes.push(next_bits(8, heap, receiver, context) as i8);
                        }
                        if let Some(ObjectData::Array(ArrayData::Byte(v))) = heap.get_mut(arr_id) {
                            v.copy_from_slice(&bytes);
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 16. java/util/Timer & TimerTask
        if cls == "java/util/Timer" || cls.ends_with("/Timer") {
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Ok(None);
                    }
                }
                "schedule" | "scheduleAtFixedRate" => {
                    if let Some(task_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let delay_ms = if args.len() >= 2 {
                            if let Ok(l) = args[1].as_long() {
                                l.max(0) as u64
                            } else if let Ok(i) = args[1].as_int() {
                                i.max(0) as u64
                            } else {
                                0
                            }
                        } else {
                            0
                        };
                        let period_ms = if args.len() >= 3 {
                            if let Ok(l) = args[2].as_long() {
                                if l > 0 {
                                    Some(l as u64)
                                } else {
                                    None
                                }
                            } else if let Ok(i) = args[2].as_int() {
                                if i > 0 {
                                    Some(i as u64)
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        let is_fixed_rate = method_name == "scheduleAtFixedRate";
                        let timer_id = receiver.unwrap_or(ObjectId(1));
                        if let Some(ObjectData::Instance(inst)) = heap.get(task_id) {
                            if let Some(JavaValue::Int(state)) = inst.fields.get("__task_state") {
                                if *state != 0 {
                                    let exc_id = heap.alloc_instance("java/lang/IllegalStateException");
                                    return Err(format!(
                                        "EXC:java/lang/IllegalStateException:{}",
                                        exc_id.0
                                    ));
                                }
                            }
                        }
                        if let Err(_e) = context.timers.schedule(
                            timer_id,
                            task_id,
                            delay_ms,
                            period_ms,
                            is_fixed_rate,
                            scheduler.current_time_ms,
                        ) {
                            let exc_id = heap.alloc_instance("java/lang/IllegalStateException");
                            return Err(format!(
                                "EXC:java/lang/IllegalStateException:{}",
                                exc_id.0
                            ));
                        }
                        if let Some(ObjectData::Instance(inst)) = heap.get_mut(task_id) {
                            inst.fields.insert("__task_state".to_string(), JavaValue::Int(1));
                        }
                    }
                    return Ok(None);
                }
                "cancel" => {
                    if let Some(timer_id) = receiver {
                        context.timers.cancel_timer(timer_id);
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "java/util/TimerTask"
            || cls.ends_with("/TimerTask")
            || class_loader.is_instance_of(&cls, "java/util/TimerTask")
        {
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Ok(None);
                    }
                }
                "cancel" => {
                    let mut res = receiver
                        .map(|id| context.timers.cancel_task(id))
                        .unwrap_or(false);
                    if let Some(task_id) = receiver {
                        if let Some(ObjectData::Instance(inst)) = heap.get_mut(task_id) {
                            let old_state = inst.fields.get("__task_state").and_then(|v| v.as_int().ok()).unwrap_or(0);
                            if old_state == 1 {
                                res = true;
                            }
                            inst.fields.insert("__task_state".to_string(), JavaValue::Int(3));
                        }
                    }
                    return Ok(Some(JavaValue::Int(if res { 1 } else { 0 })));
                }
                "scheduledExecutionTime" => {
                    let t = receiver
                        .and_then(|id| context.timers.scheduled_execution_time(id))
                        .unwrap_or(scheduler.current_time_ms);
                    return Ok(Some(JavaValue::Long(t as i64)));
                }
                "run" => return Ok(None),
                _ => {}
            }
        }

        // 17. MIDlet
        if cls.ends_with("MIDlet")
            || cls == "javax/microedition/midlet/MIDlet"
            || class_loader.is_instance_of(&cls, "javax/microedition/midlet/MIDlet")
        {
            match method_name {
                "getAppProperty" => {
                    let key_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let key = key_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    if let Some(ref jar) = context.jar {
                        if let Some(ref manifest) = jar.manifest {
                            if let Some(val) = manifest.get(&key) {
                                let val_id = heap.alloc_string(val);
                                return Ok(Some(JavaValue::Object(Some(val_id))));
                            }
                        }
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "platformRequest" => {
                    return Ok(Some(JavaValue::Int(1)));
                }
                "checkPermission" => {
                    return Ok(Some(JavaValue::Int(1)));
                }
                "notifyDestroyed" => {
                    context.is_destroyed = true;
                    context.ui_queue.clear();
                    context.deferred_call_serially.clear();
                    for player in context.players.values_mut() {
                        player.stop();
                    }
                    return Ok(None);
                }
                "notifyPaused" => {
                    context.is_app_paused = true;
                    return Ok(None);
                }
                "resumeRequest" => return Ok(None),
                _ => {}
            }
        }

        // 18. Display & Displayable
        if cls == "javax/microedition/lcdui/Display" {
            match method_name {
                "getDisplay" => {
                    let disp_id = heap.alloc_instance("javax/microedition/lcdui/Display");
                    return Ok(Some(JavaValue::Object(Some(disp_id))));
                }
                "setCurrent" => {
                    let dispable = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if args.len() >= 2 {
                        let next_disp = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                        if let Some(alert_id) = dispable {
                            heap.set_field(alert_id, "__next_displayable", JavaValue::Object(next_disp));
                        }
                    } else if let Some(alert_id) = dispable {
                        let is_alert = heap
                            .get(alert_id)
                            .and_then(|o| match o {
                                ObjectData::Instance(i) => Some(
                                    i.class_name == "javax/microedition/lcdui/Alert"
                                        || class_loader.is_instance_of(
                                            &i.class_name,
                                            "javax/microedition/lcdui/Alert",
                                        ),
                                ),
                                _ => None,
                            })
                            .unwrap_or(false);
                        if is_alert {
                            heap.set_field(
                                alert_id,
                                "__next_displayable",
                                JavaValue::Object(context.current_displayable),
                            );
                        }
                    }
                    let prev_dispable = context.current_displayable;
                    let was_paused = context.is_app_paused;
                    context.is_app_paused = false;
                    context.current_displayable = dispable;
                    context.screen_dirty = true;
                    context.repaint_requested = true;

                    if prev_dispable != dispable || was_paused {
                        if prev_dispable != dispable {
                            if let Some(wb) = context.whitebox.as_mut() {
                                wb.clear_frame_texts();
                            }
                            context.ui_queue.canvas_changed(prev_dispable, dispable);
                            context.key_states = 0;
                            context.latched_key_states = 0;
                        } else if was_paused {
                            if let Some(new_id) = dispable {
                                context.ui_queue.post_show_notify(new_id);
                            }
                        }

                        if thread_idx < scheduler.threads.len() {
                            // 1. Prepare showNotify on new displayable (pushed first, executes last)
                            if let Some(new_id) = dispable {
                                context.ui_queue.cancel_show_notify_for(new_id);
                                if let Some(ObjectData::Instance(inst)) = heap.get(new_id) {
                                    let cls = inst.class_name.clone();
                                    if let Some(show_m) = class_loader.find_method(&cls, "showNotify", "()V") {
                                        let mut show_frame = Frame::new(
                                            cls.clone(),
                                            "showNotify".to_string(),
                                            "()V".to_string(),
                                            Arc::clone(&show_m.instructions),
                                            show_m.max_locals,
                                            show_m.max_stack,
                                            show_m.exception_table.clone(),
                                            Arc::clone(&show_m.pc_map),
                                        )
                                        .with_method_id(show_m.method_id);
                                        show_frame.set_local(0, JavaValue::Object(Some(new_id)));
                                        if show_m.is_synchronized() {
                                            show_frame.sync_monitor = Some(new_id);
                                            let tid = scheduler.threads[thread_idx].id;
                                            if !scheduler.try_acquire_monitor(tid, new_id) {
                                                scheduler.block_on_monitor(tid, new_id, 1);
                                            }
                                        }
                                        scheduler.threads[thread_idx].call_stack.push(show_frame);
                                    }
                                }
                            }

                            // 2. Prepare hideNotify on old displayable (only if displayable actually changed)
                            if prev_dispable != dispable {
                                if let Some(old_id) = prev_dispable {
                                    context.ui_queue.cancel_hide_notify_for(old_id);
                                    if let Some(ObjectData::Instance(inst)) = heap.get(old_id) {
                                        let cls = inst.class_name.clone();
                                        if let Some(hide_m) = class_loader.find_method(&cls, "hideNotify", "()V") {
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
                                            hide_frame.set_local(0, JavaValue::Object(Some(old_id)));
                                            if hide_m.is_synchronized() {
                                                hide_frame.sync_monitor = Some(old_id);
                                                let tid = scheduler.threads[thread_idx].id;
                                                if !scheduler.try_acquire_monitor(tid, old_id) {
                                                    scheduler.block_on_monitor(tid, old_id, 1);
                                                }
                                            }
                                            scheduler.threads[thread_idx].call_stack.push(hide_frame);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(disp_id) = dispable {
                        context.request_repaint(disp_id);
                    }
                    return Ok(None);
                }
                "setCurrentItem" => {
                    if let Some(item_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some((&form_id, _)) = context
                            .forms
                            .iter()
                            .find(|(_, f)| f.items.contains(&item_id))
                        {
                            context.is_app_paused = false;
                            context.current_displayable = Some(form_id);
                            context.request_repaint(form_id);
                        }
                    }
                    return Ok(None);
                }
                "getCurrent" => {
                    return Ok(Some(JavaValue::Object(context.current_displayable)));
                }
                "isColor" => return Ok(Some(JavaValue::Int(1))),
                "numColors" => return Ok(Some(JavaValue::Int(65536))),
                "numAlphaLevels" => return Ok(Some(JavaValue::Int(256))),
                "flashBacklight" => return Ok(Some(JavaValue::Int(1))),
                "getColor" => return Ok(Some(JavaValue::Int(0x00FFFFFF))),
                "getBorderStyle" => return Ok(Some(JavaValue::Int(0))),
                "getBestImageWidth" | "getBestImageHeight" => return Ok(Some(JavaValue::Int(16))),
                "vibrate" => {
                    let dur = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    context.vibration_active = dur > 0;
                    return Ok(Some(JavaValue::Int(1)));
                }
                "callSerially" => {
                    if let Some(r_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        context.post_call_serially(r_id);
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        if method_name == "addCommand" {
            if let (Some(disp_id), Some(cmd_id)) = (
                receiver,
                args.first().and_then(|v| v.as_object().ok().flatten()),
            ) {
                context.add_command(disp_id, cmd_id, heap);
            }
            return Ok(None);
        }

        if method_name == "removeCommand" {
            if let (Some(disp_id), Some(cmd_id)) = (
                receiver,
                args.first().and_then(|v| v.as_object().ok().flatten()),
            ) {
                context.remove_command(disp_id, cmd_id);
            }
            return Ok(None);
        }

        if method_name == "setCommandListener" {
            if let Some(disp_id) = receiver {
                let listener = args.first().and_then(|v| v.as_object().ok().flatten());
                context.set_command_listener(disp_id, listener);
            }
            return Ok(None);
        }

        let is_displayable = cls.ends_with("Canvas")
            || cls.ends_with("FullCanvas")
            || cls == "javax/microedition/lcdui/Displayable"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Displayable")
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Canvas")
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/GameCanvas");

        if is_displayable {
            match method_name {
                "getWidth" => return Ok(Some(JavaValue::Int(context.screen_width as i32))),
                "getHeight" => {
                    let disp_id = receiver.or(context.current_displayable);
                    let is_full = if let Some(id) = disp_id {
                        let is_full_canvas = if let Some(ObjectData::Instance(inst)) = heap.get(id)
                        {
                            class_loader
                                .is_instance_of(&inst.class_name, "com/nokia/mid/ui/FullCanvas")
                        } else {
                            false
                        };
                        context
                            .displayable_commands
                            .get(&id)
                            .map(|e| e.is_full_screen)
                            .unwrap_or(is_full_canvas)
                    } else {
                        false
                    };
                    let h = if is_full {
                        context.screen_height as i32
                    } else {
                        (context.screen_height as i32) - (context.softkey_bar_height() as i32)
                    };
                    return Ok(Some(JavaValue::Int(h)));
                }
                "isShown" => {
                    let is_current = (receiver.is_none() || receiver == context.current_displayable) && !context.is_app_paused;
                    return Ok(Some(JavaValue::Int(if is_current { 1 } else { 0 })));
                }
                "repaint" => {
                    context.repaint_requested = true;
                    context.screen_dirty = true;
                    if let Some(disp_id) = receiver.or(context.current_displayable) {
                        context.request_repaint(disp_id);
                    }
                    return Ok(None);
                }
                "paint" => {
                    if let (Some(canvas_id), Some(g_id)) = (
                        receiver,
                        args.first().and_then(|v| v.as_object().ok()).flatten(),
                    ) {
                        if let Some(buf) = context.game_canvas_buffers.get(&canvas_id).cloned() {
                            let w = context.screen_width as usize;
                            let h = context.screen_height as usize;
                            if buf.len() == w * h {
                                if let Some(gc) = context.graphics_contexts.get(&g_id) {
                                    if matches!(gc.target, GraphicsTarget::Display) {
                                        context.framebuffer.copy_from_slice(&buf);
                                        context.screen_dirty = true;
                                    }
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                "serviceRepaints" => {
                    context.repaint_requested = false;
                    if context.repaints_this_tick >= context.max_repaints_per_tick {
                        context.tick_budget_exhausted = true;
                    }
                    context.repaints_this_tick += 1;
                    context.paint_calls_count += 1;
                    let target_disp = receiver.or(context.current_displayable);
                    if let Some(disp_id) = target_disp {
                        context.ui_queue.cancel_repaints_for(disp_id);
                        if let Some(ObjectData::Instance(inst)) = heap.get(disp_id) {
                            let cls = inst.class_name.clone();
                            if let Some(paint_m) = class_loader.find_method(
                                &cls,
                                "paint",
                                "(Ljavax/microedition/lcdui/Graphics;)V",
                            ) {
                                let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
                                context.get_or_create_graphics(g_id, GraphicsTarget::Display);
                                let mut paint_frame = Frame::new(
                                    cls.clone(),
                                    "paint".to_string(),
                                    "(Ljavax/microedition/lcdui/Graphics;)V".to_string(),
                                    Arc::clone(&paint_m.instructions),
                                    paint_m.max_locals,
                                    paint_m.max_stack,
                                    paint_m.exception_table.clone(),
                                    Arc::clone(&paint_m.pc_map),
                                )
                                .with_method_id(paint_m.method_id);
                                paint_frame.set_local(0, JavaValue::Object(Some(disp_id)));
                                paint_frame.set_local(1, JavaValue::Object(Some(g_id)));
                                if paint_m.is_synchronized() {
                                    paint_frame.sync_monitor = Some(disp_id);
                                    let tid = scheduler.threads[thread_idx].id;
                                    if !scheduler.try_acquire_monitor(tid, disp_id) {
                                        scheduler.block_on_monitor(tid, disp_id, 1);
                                    }
                                }
                                if thread_idx < scheduler.threads.len() {
                                    scheduler.threads[thread_idx].call_stack.push(paint_frame);

                                    // If showNotify is still pending in ui_queue, push it ON TOP so it runs BEFORE paint
                                    let has_pending_show = context.ui_queue.has_pending_show_notify(disp_id);
                                    if has_pending_show {
                                        context.ui_queue.cancel_show_notify_for(disp_id);
                                        if let Some(show_m) = class_loader.find_method(&cls, "showNotify", "()V") {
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
                                            show_frame.set_local(0, JavaValue::Object(Some(disp_id)));
                                            if show_m.is_synchronized() {
                                                show_frame.sync_monitor = Some(disp_id);
                                                let tid = scheduler.threads[thread_idx].id;
                                                if !scheduler.try_acquire_monitor(tid, disp_id) {
                                                    scheduler.block_on_monitor(tid, disp_id, 1);
                                                }
                                            }
                                            scheduler.threads[thread_idx].call_stack.push(show_frame);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    context.screen_dirty = true;
                    return Ok(None);
                }
                "isDoubleBuffered" => return Ok(Some(JavaValue::Int(1))),
                "setFullScreenMode" => {
                    let mode = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                    if let Some(disp_id) = receiver.or(context.current_displayable) {
                        let prev_mode = context.displayable_commands.get(&disp_id).map(|e| e.is_full_screen).unwrap_or(false);
                        let entry = context.displayable_commands.entry(disp_id).or_default();
                        entry.is_full_screen = mode;

                        let w = context.screen_width as i32;
                        let h = if mode {
                            context.screen_height as i32
                        } else {
                            (context.screen_height as i32) - (context.softkey_bar_height() as i32)
                        };

                        if prev_mode != mode && context.current_displayable == Some(disp_id) {
                            if let Some(ObjectData::Instance(inst)) = heap.get(disp_id) {
                                let cls = inst.class_name.clone();
                                if let Some(m) = class_loader.find_method(&cls, "sizeChanged", "(II)V") {
                                    let mut frame = Frame::new(
                                        cls,
                                        "sizeChanged".to_string(),
                                        "(II)V".to_string(),
                                        Arc::clone(&m.instructions),
                                        m.max_locals,
                                        m.max_stack,
                                        m.exception_table.clone(),
                                        Arc::clone(&m.pc_map),
                                    )
                                    .with_method_id(m.method_id);
                                    frame.set_local(0, JavaValue::Object(Some(disp_id)));
                                    frame.set_local(1, JavaValue::Int(w));
                                    frame.set_local(2, JavaValue::Int(h));
                                    if m.is_synchronized() {
                                        frame.sync_monitor = Some(disp_id);
                                        if thread_idx < scheduler.threads.len() {
                                            let tid = scheduler.threads[thread_idx].id;
                                            if !scheduler.try_acquire_monitor(tid, disp_id) {
                                                scheduler.block_on_monitor(tid, disp_id, 1);
                                            }
                                        }
                                    }
                                    if thread_idx < scheduler.threads.len() {
                                        scheduler.threads[thread_idx].call_stack.push(frame);
                                    }
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                "flushGraphics" => {
                    let canvas_id = receiver.unwrap_or(ObjectId(0));
                    if context.current_displayable == Some(canvas_id) {
                        if let Some(src_buf) = context.game_canvas_buffers.get(&canvas_id) {
                            if src_buf.len() == context.framebuffer.len() {
                                if context.repaints_this_tick >= context.max_repaints_per_tick {
                                    context.tick_budget_exhausted = true;
                                }
                                context.repaints_this_tick += 1;
                                if args.len() >= 4 {
                                    let x = args[0].as_int().unwrap_or(0);
                                    let y = args[1].as_int().unwrap_or(0);
                                    let w = args[2].as_int().unwrap_or(0);
                                    let h = args[3].as_int().unwrap_or(0);
                                    if w > 0 && h > 0 {
                                        let sw = context.screen_width as i32;
                                        let sh = context.screen_height as i32;
                                        let x1 = x.max(0).min(sw);
                                        let y1 = y.max(0).min(sh);
                                        let x2 = (x + w).max(0).min(sw);
                                        let y2 = (y + h).max(0).min(sh);
                                        if x2 > x1 && y2 > y1 {
                                            let copy_w = (x2 - x1) as usize;
                                            for row in y1..y2 {
                                                let row_src = (row * sw + x1) as usize;
                                                let row_dst = (row * sw + x1) as usize;
                                                context.framebuffer[row_dst..row_dst + copy_w]
                                                    .copy_from_slice(
                                                        &src_buf[row_src..row_src + copy_w],
                                                    );
                                            }
                                            context.screen_dirty = true;
                                            if let Some(wb) = context.whitebox.as_mut() {
                                                wb.commit_frame_texts();
                                            }
                                            context.fb_publishes_count += 1;
                                            let new_hash = crate::bridge::context::hash_framebuffer(&context.framebuffer);
                                            if new_hash != context.last_framebuffer_hash {
                                                context.last_framebuffer_hash = new_hash;
                                                context.framebuffer_changes_count += 1;
                                            }
                                        }
                                    }
                                } else {
                                    context.framebuffer.copy_from_slice(src_buf);
                                    context.screen_dirty = true;
                                    if let Some(wb) = context.whitebox.as_mut() {
                                        wb.commit_frame_texts();
                                    }
                                    context.fb_publishes_count += 1;
                                    let new_hash = crate::bridge::context::hash_framebuffer(&context.framebuffer);
                                    if new_hash != context.last_framebuffer_hash {
                                        context.last_framebuffer_hash = new_hash;
                                        context.framebuffer_changes_count += 1;
                                    }
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                "getGraphics" => {
                    let canvas_id = receiver.unwrap_or(ObjectId(0));
                    context.get_or_create_game_canvas_buffer(canvas_id);
                    let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
                    let sw = context.screen_width as i32;
                    let sh = context.screen_height as i32;
                    let gc =
                        context.get_or_create_graphics(g_id, GraphicsTarget::GameCanvas(canvas_id));
                    gc.target = GraphicsTarget::GameCanvas(canvas_id);
                    gc.graphics.reset_state(sw, sh);
                    return Ok(Some(JavaValue::Object(Some(g_id))));
                }
                "getKeyStates" => {
                    let states = context.get_and_clear_key_states();
                    if states != 0 {
                        context.input_affected_game_state = true;
                    }
                    return Ok(Some(JavaValue::Int(states)));
                }
                "getGameAction" => {
                    let key = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let action = match key {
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
                    };
                    return Ok(Some(JavaValue::Int(action)));
                }
                "getKeyCode" => {
                    let action = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let key = match action {
                        1 => -1,  // UP
                        2 => -3,  // LEFT
                        5 => -4,  // RIGHT
                        6 => -2,  // DOWN
                        8 => -5,  // FIRE
                        9 => -6,  // GAME_A (SOFT1)
                        10 => -7, // GAME_B (SOFT2)
                        11 => 55, // GAME_C
                        12 => 57, // GAME_D
                        _ => 0,
                    };
                    return Ok(Some(JavaValue::Int(key)));
                }
                "getKeyName" => {
                    let key = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let name = match key {
                        -1 => "UP",
                        -2 => "DOWN",
                        -3 => "LEFT",
                        -4 => "RIGHT",
                        -5 => "FIRE",
                        -6 | -21 => "SOFT1",
                        -7 | -22 => "SOFT2",
                        -8 => "CLEAR",
                        48..=57 => {
                            let ch = (b'0' + (key - 48) as u8) as char;
                            let s_id = heap.alloc_string(&ch.to_string());
                            return Ok(Some(JavaValue::Object(Some(s_id))));
                        }
                        42 => "*",
                        35 => "#",
                        _ => "KEY",
                    };
                    let s_id = heap.alloc_string(name);
                    return Ok(Some(JavaValue::Object(Some(s_id))));
                }
                "hasRepeatEvents" => return Ok(Some(JavaValue::Int(1))),
                "hasPointerEvents" => return Ok(Some(JavaValue::Int(1))),
                "hasPointerMotionEvents" => return Ok(Some(JavaValue::Int(1))),
                "keyPressed" | "keyReleased" | "keyRepeated" | "pointerPressed"
                | "pointerReleased" | "pointerDragged" | "showNotify" | "hideNotify"
                | "sizeChanged" => return Ok(None),
                "setTitle" => {
                    let is_screen_subclass = class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Form")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/List")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/TextBox")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Alert");
                    if !is_screen_subclass {
                        if let Some(r_id) = receiver {
                            let title_val = args.first().copied().unwrap_or(JavaValue::NULL);
                            heap.set_field(r_id, "title", title_val);
                            context.screen_dirty = true;
                        }
                        return Ok(None);
                    }
                }
                "getTitle" => {
                    let is_screen_subclass = class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Form")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/List")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/TextBox")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Alert");
                    if !is_screen_subclass {
                        let title_val = receiver
                            .map(|r_id| heap.get_field(r_id, "title"))
                            .unwrap_or(JavaValue::NULL);
                        return Ok(Some(title_val));
                    }
                }
                "setTicker" => {
                    if let Some(r_id) = receiver {
                        let ticker_val = args.first().copied().unwrap_or(JavaValue::NULL);
                        heap.set_field(r_id, "ticker", ticker_val);
                    }
                    return Ok(None);
                }
                "getTicker" => {
                    let ticker_val = receiver
                        .map(|r_id| heap.get_field(r_id, "ticker"))
                        .unwrap_or(JavaValue::NULL);
                    return Ok(Some(ticker_val));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/Ticker"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Ticker")
        {
            let r_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" | "setString" => {
                    let s_val = args.first().copied().unwrap_or(JavaValue::NULL);
                    heap.set_field(r_id, "string", s_val);
                    return Ok(None);
                }
                "getString" => return Ok(Some(heap.get_field(r_id, "string"))),
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/Alert"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Alert")
        {
            let r_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(r_id, "title", *arg);
                    }
                    if let Some(str_arg) = args.get(1) {
                        heap.set_field(r_id, "text", *str_arg);
                    }
                    if let Some(img_arg) = args.get(2) {
                        heap.set_field(r_id, "image", *img_arg);
                    }
                    if let Some(type_arg) = args.get(3) {
                        heap.set_field(r_id, "type", *type_arg);
                    }
                    heap.set_field(r_id, "timeout", JavaValue::Int(2000));
                    return Ok(None);
                }
                "setString" => {
                    if let Some(str_arg) = args.first() {
                        heap.set_field(r_id, "text", *str_arg);
                        context.screen_dirty = true;
                    }
                    return Ok(None);
                }
                "getString" => {
                    let t = heap.get_field(r_id, "text");
                    if matches!(t, JavaValue::Object(Some(_))) {
                        return Ok(Some(t));
                    }
                    return Ok(Some(heap.get_field(r_id, "title")));
                }
                "setTitle" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(r_id, "title", *arg);
                        context.screen_dirty = true;
                    }
                    return Ok(None);
                }
                "getTitle" => {
                    return Ok(Some(heap.get_field(r_id, "title")));
                }
                "setTimeout" => {
                    let t = args.first().and_then(|v| v.as_int().ok()).unwrap_or(2000);
                    heap.set_field(r_id, "timeout", JavaValue::Int(t));
                    return Ok(None);
                }
                "getTimeout" => {
                    let t = heap.get_field(r_id, "timeout").as_int().unwrap_or(2000);
                    return Ok(Some(JavaValue::Int(t)));
                }
                "getDefaultTimeout" => {
                    return Ok(Some(JavaValue::Int(2000)));
                }
                "setImage" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(r_id, "image", *arg);
                    }
                    return Ok(None);
                }
                "getImage" => {
                    return Ok(Some(heap.get_field(r_id, "image")));
                }
                "setIndicator" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(r_id, "indicator", *arg);
                    }
                    return Ok(None);
                }
                "getIndicator" => {
                    return Ok(Some(heap.get_field(r_id, "indicator")));
                }
                "setType" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(r_id, "type", *arg);
                    }
                    return Ok(None);
                }
                "getType" => {
                    return Ok(Some(heap.get_field(r_id, "type")));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/AlertType" {
            match method_name {
                "playSound" => return Ok(Some(JavaValue::Int(1))),
                _ => return Ok(Some(JavaValue::Object(receiver))),
            }
        }

        if cls == "javax/microedition/lcdui/Command"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Command")
        {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        if let Some(label_arg) = args.first() {
                            heap.set_field(r_id, "label", *label_arg);
                        }
                        if let Some(type_arg) = args.get(1) {
                            heap.set_field(r_id, "commandType", *type_arg);
                        }
                        if let Some(prio_arg) = args.get(2) {
                            heap.set_field(r_id, "priority", *prio_arg);
                        }
                    }
                    return Ok(None);
                }
                "getLabel" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    return Ok(Some(heap.get_field(r_id, "label")));
                }
                "getCommandType" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    return Ok(Some(heap.get_field(r_id, "commandType")));
                }
                "getPriority" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    return Ok(Some(heap.get_field(r_id, "priority")));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/Gauge"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Gauge")
        {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let label = args.first().copied().unwrap_or(JavaValue::Object(None));
                        let interactive = args.get(1).copied().unwrap_or(JavaValue::Int(0));
                        let max_val = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(100);
                        let init_val = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                        heap.set_field(r_id, "label", label);
                        heap.set_field(r_id, "interactive", interactive);
                        heap.set_field(r_id, "maxValue", JavaValue::Int(max_val));
                        heap.set_field(r_id, "value", JavaValue::Int(init_val));
                    }
                    return Ok(None);
                }
                "getValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "setValue" => {
                    if let Some(r_id) = receiver {
                        let v = args.first().copied().unwrap_or(JavaValue::Int(0));
                        heap.set_field(r_id, "value", v);
                    }
                    return Ok(None);
                }
                "getMaxValue" => {
                    let v = receiver
                        .map(|id| {
                            let mv = heap.get_field(id, "maxValue").as_int().unwrap_or(100);
                            if mv <= 0 {
                                100
                            } else {
                                mv
                            }
                        })
                        .unwrap_or(100);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "setMaxValue" => {
                    if let Some(r_id) = receiver {
                        let v = args.first().copied().unwrap_or(JavaValue::Int(100));
                        heap.set_field(r_id, "maxValue", v);
                    }
                    return Ok(None);
                }
                "isInteractive" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "interactive").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(v)));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/Form"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Form")
        {
            let form_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mut form_state = FormState::default();
                    if let Some(t_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(t_id) {
                            form_state.title = s;
                        }
                        heap.set_field(form_id, "title", JavaValue::Object(Some(t_id)));
                    }
                    context.forms.insert(form_id, form_state);
                    return Ok(None);
                }
                "append" => {
                    let arg_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let form_state = context.forms.entry(form_id).or_default();
                    if let Some(aid) = arg_id {
                        // Check if it's already an item or a plain string
                        let is_item = context.string_items.contains_key(&aid)
                            || heap
                                .get(aid)
                                .map(|o| {
                                    if let ObjectData::Instance(ref inst) = o {
                                        inst.class_name.contains("Item")
                                    } else {
                                        false
                                    }
                                })
                                .unwrap_or(false);

                        let final_item_id = if !is_item {
                            // If passed a String, auto-create a StringItem
                            if let Some(s) = heap.get_string_utf8(aid) {
                                let si_id =
                                    heap.alloc_instance("javax/microedition/lcdui/StringItem");
                                heap.set_field(si_id, "text", JavaValue::Object(Some(aid)));
                                context.string_items.insert(
                                    si_id,
                                    StringItemState {
                                        label: None,
                                        text: Some(s),
                                        appearance_mode: 0,
                                        font: None,
                                    },
                                );
                                si_id
                            } else {
                                aid
                            }
                        } else {
                            aid
                        };

                        form_state.items.push(final_item_id);
                        let idx = (form_state.items.len() - 1) as i32;
                        context.screen_dirty = true;
                        return Ok(Some(JavaValue::Int(idx)));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "delete" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(form_state) = context.forms.get_mut(&form_id) {
                        if idx >= 0 && (idx as usize) < form_state.items.len() {
                            form_state.items.remove(idx as usize);
                            context.screen_dirty = true;
                        }
                    }
                    return Ok(None);
                }
                "deleteAll" => {
                    if let Some(form_state) = context.forms.get_mut(&form_id) {
                        form_state.items.clear();
                        context.screen_dirty = true;
                    }
                    return Ok(None);
                }
                "insert" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let item_id = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    if let (Some(form_state), Some(iid)) =
                        (context.forms.get_mut(&form_id), item_id)
                    {
                        let i = (idx.max(0) as usize).min(form_state.items.len());
                        form_state.items.insert(i, iid);
                        context.screen_dirty = true;
                    }
                    return Ok(None);
                }
                "set" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let item_id = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    if let (Some(form_state), Some(iid)) =
                        (context.forms.get_mut(&form_id), item_id)
                    {
                        if idx >= 0 && (idx as usize) < form_state.items.len() {
                            form_state.items[idx as usize] = iid;
                            context.screen_dirty = true;
                        }
                    }
                    return Ok(None);
                }
                "get" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(form_state) = context.forms.get(&form_id) {
                        if idx >= 0 && (idx as usize) < form_state.items.len() {
                            return Ok(Some(JavaValue::Object(Some(
                                form_state.items[idx as usize],
                            ))));
                        }
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "size" => {
                    let s = context
                        .forms
                        .get(&form_id)
                        .map(|f| f.items.len() as i32)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(s)));
                }
                "getTitle" => {
                    let t_val = heap.get_field(form_id, "title");
                    return Ok(Some(t_val));
                }
                "setTitle" => {
                    let t_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    heap.set_field(form_id, "title", JavaValue::Object(t_id));
                    if let (Some(form_state), Some(tid)) = (context.forms.get_mut(&form_id), t_id) {
                        if let Some(s) = heap.get_string_utf8(tid) {
                            form_state.title = s;
                        }
                    }
                    context.screen_dirty = true;
                    return Ok(None);
                }
                "setItemStateListener" => {
                    let l_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    heap.set_field(form_id, "itemStateListener", JavaValue::Object(l_id));
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/List"
            || cls == "javax/microedition/lcdui/ChoiceGroup"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/List")
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/ChoiceGroup")
        {
            let list_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mut list_state = ListState::default();
                    if let Some(t_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(t_id) {
                            list_state.title = s;
                        }
                    }
                    if let Some(lt) = args.get(1).and_then(|v| v.as_int().ok()) {
                        list_state.list_type = lt;
                    }
                    if args.len() >= 4 {
                        if let Some(str_arr_id) =
                            args.get(2).and_then(|v| v.as_object().ok()).flatten()
                        {
                            if let Some(ObjectData::Array(ArrayData::Reference(ref str_ids))) =
                                heap.get(str_arr_id).cloned()
                            {
                                let img_ids = args
                                    .get(3)
                                    .and_then(|v| v.as_object().ok())
                                    .flatten()
                                    .and_then(|aid| {
                                        if let Some(ObjectData::Array(ArrayData::Reference(
                                            ref imgs,
                                        ))) = heap.get(aid)
                                        {
                                            Some(imgs.clone())
                                        } else {
                                            None
                                        }
                                    });
                                for (i, &s_opt) in str_ids.iter().enumerate() {
                                    let s_text = s_opt
                                        .and_then(|sid| heap.get_string_utf8(sid))
                                        .unwrap_or_default();
                                    let img_opt = img_ids
                                        .as_ref()
                                        .and_then(|imgs| imgs.get(i).copied().flatten());
                                    list_state.elements.push(ListElement {
                                        string_part: s_text,
                                        image_part: img_opt,
                                        selected: i == 0,
                                    });
                                }
                            }
                        }
                    }
                    context.lists.insert(list_id, list_state);
                    return Ok(None);
                }
                "append" => {
                    let s_text = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let img_part = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    let list = context.lists.entry(list_id).or_default();
                    let idx = list.elements.len() as i32;
                    let is_first = list.elements.is_empty();
                    list.elements.push(ListElement {
                        string_part: s_text,
                        image_part: img_part,
                        selected: is_first,
                    });
                    return Ok(Some(JavaValue::Int(idx)));
                }
                "insert" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s_text = args
                        .get(1)
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let img_part = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let list = context.lists.entry(list_id).or_default();
                    let pos = (idx as usize).min(list.elements.len());
                    list.elements.insert(
                        pos,
                        ListElement {
                            string_part: s_text,
                            image_part: img_part,
                            selected: false,
                        },
                    );
                    return Ok(None);
                }
                "delete" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        list.elements.remove(idx as usize);
                        if list.selected_index >= list.elements.len() as i32 {
                            list.selected_index = (list.elements.len() as i32 - 1).max(0);
                        }
                    }
                    return Ok(None);
                }
                "deleteAll" => {
                    let list = context.lists.entry(list_id).or_default();
                    list.elements.clear();
                    list.selected_index = 0;
                    return Ok(None);
                }
                "set" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s_text = args
                        .get(1)
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let img_part = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        list.elements[idx as usize].string_part = s_text;
                        list.elements[idx as usize].image_part = img_part;
                    }
                    return Ok(None);
                }
                "getString" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        let text = list.elements[idx as usize].string_part.clone();
                        let s_id = heap.alloc_string(&text);
                        return Ok(Some(JavaValue::Object(Some(s_id))));
                    }
                    let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                    return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                }
                "getImage" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        return Ok(Some(JavaValue::Object(
                            list.elements[idx as usize].image_part,
                        )));
                    }
                    return Ok(Some(JavaValue::Object(None)));
                }
                "size" => {
                    let list = context.lists.entry(list_id).or_default();
                    return Ok(Some(JavaValue::Int(list.elements.len() as i32)));
                }
                "getSelectedIndex" => {
                    let list = context.lists.entry(list_id).or_default();
                    if list.elements.is_empty() {
                        return Ok(Some(JavaValue::Int(-1)));
                    }
                    return Ok(Some(JavaValue::Int(list.selected_index)));
                }
                "setSelectedIndex" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let sel = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(1) != 0;
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        list.selected_index = idx;
                        if list.list_type == 1 {
                            for (i, elem) in list.elements.iter_mut().enumerate() {
                                elem.selected = i == idx as usize && sel;
                            }
                        } else {
                            list.elements[idx as usize].selected = sel;
                        }
                    }
                    return Ok(None);
                }
                "setSelectedFlags" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Byte(flags))) = heap.get(arr_id) {
                            let flags_copy = flags.clone();
                            let list = context.lists.entry(list_id).or_default();
                            let mut first_sel: Option<i32> = None;
                            for (i, elem) in list.elements.iter_mut().enumerate() {
                                if i < flags_copy.len() {
                                    let s = flags_copy[i] != 0;
                                    elem.selected = s;
                                    if s && first_sel.is_none() {
                                        first_sel = Some(i as i32);
                                    }
                                }
                            }
                            if let Some(idx) = first_sel {
                                list.selected_index = idx;
                            }
                        }
                    }
                    return Ok(None);
                }
                "getSelectedFlags" => {
                    let mut selected_count = 0i32;
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let list = context.lists.entry(list_id).or_default();
                        let len = list.elements.len();
                        let mut flags_out = vec![0i8; len];
                        for (i, elem) in list.elements.iter().enumerate() {
                            let is_sel = if list.list_type == 3 {
                                list.selected_index == i as i32
                            } else {
                                elem.selected
                            };
                            if is_sel {
                                flags_out[i] = 1;
                                selected_count += 1;
                            }
                        }
                        if let Some(ObjectData::Array(ArrayData::Byte(ref mut arr))) =
                            heap.get_mut(arr_id)
                        {
                            let copy_len = arr.len().min(flags_out.len());
                            arr[..copy_len].copy_from_slice(&flags_out[..copy_len]);
                        }
                    }
                    return Ok(Some(JavaValue::Int(selected_count)));
                }
                "isSelected" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        let is_sel = if list.list_type == 3 {
                            list.selected_index == idx
                        } else {
                            list.elements[idx as usize].selected
                        };
                        return Ok(Some(JavaValue::Int(if is_sel { 1 } else { 0 })));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "setSelectCommand" => {
                    let cmd_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let list = context.lists.entry(list_id).or_default();
                    list.select_command = cmd_id;
                    return Ok(None);
                }
                "setFont" => return Ok(None),
                "setFitPolicy" => {
                    let fp = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.lists.entry(list_id).or_default();
                    list.fit_policy = fp;
                    return Ok(None);
                }
                "getFitPolicy" => {
                    let list = context.lists.entry(list_id).or_default();
                    return Ok(Some(JavaValue::Int(list.fit_policy)));
                }
                "getTitle" | "getLabel" => {
                    let list = context.lists.entry(list_id).or_default();
                    let s_id = heap.alloc_string(&list.title);
                    return Ok(Some(JavaValue::Object(Some(s_id))));
                }
                "setTitle" | "setLabel" => {
                    let s_opt = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid));
                    let list = context.lists.entry(list_id).or_default();
                    list.title = s_opt.unwrap_or_default();
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/ImageItem"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/ImageItem")
        {
            let item_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let label = args.first().copied().unwrap_or(JavaValue::NULL);
                    let img = args.get(1).copied().unwrap_or(JavaValue::NULL);
                    let layout = args.get(2).copied().unwrap_or(JavaValue::Int(0));
                    let alt_text = args.get(3).copied().unwrap_or(JavaValue::NULL);
                    heap.set_field(item_id, "label", label);
                    heap.set_field(item_id, "image", img);
                    heap.set_field(item_id, "layout", layout);
                    heap.set_field(item_id, "altText", alt_text);
                    return Ok(None);
                }
                "getImage" => return Ok(Some(heap.get_field(item_id, "image"))),
                "setImage" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(item_id, "image", *arg);
                        context.screen_dirty = true;
                    }
                    return Ok(None);
                }
                "getAltText" => return Ok(Some(heap.get_field(item_id, "altText"))),
                "setAltText" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(item_id, "altText", *arg);
                    }
                    return Ok(None);
                }
                "getLayout" => {
                    let l = heap.get_field(item_id, "layout").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(l)));
                }
                "setLayout" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(item_id, "layout", *arg);
                    }
                    return Ok(None);
                }
                "getLabel" => return Ok(Some(heap.get_field(item_id, "label"))),
                "setLabel" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(item_id, "label", *arg);
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/TextBox"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/TextBox")
        {
            let tb_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mut tb_state = TextBoxState::default();
                    if let Some(t_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(t_id) {
                            tb_state.title = s;
                        }
                    }
                    if let Some(txt_id) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(txt_id) {
                            tb_state.text = s;
                        }
                    }
                    if let Some(ms) = args.get(2).and_then(|v| v.as_int().ok()) {
                        tb_state.max_size = ms;
                    }
                    if let Some(c) = args.get(3).and_then(|v| v.as_int().ok()) {
                        tb_state.constraints = c;
                    }
                    tb_state.caret_position = tb_state.text.len() as i32;
                    context.text_boxes.insert(tb_id, tb_state);
                    return Ok(None);
                }
                "getString" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    let s_id = heap.alloc_string(&tb.text);
                    return Ok(Some(JavaValue::Object(Some(s_id))));
                }
                "setString" => {
                    let s = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    tb.text = s;
                    tb.caret_position = tb.text.len() as i32;
                    return Ok(None);
                }
                "size" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    return Ok(Some(JavaValue::Int(tb.text.len() as i32)));
                }
                "getMaxSize" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    return Ok(Some(JavaValue::Int(tb.max_size.max(256))));
                }
                "setMaxSize" => {
                    let ms = args.first().and_then(|v| v.as_int().ok()).unwrap_or(256);
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    tb.max_size = ms;
                    return Ok(Some(JavaValue::Int(ms)));
                }
                "getCaretPosition" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    return Ok(Some(JavaValue::Int(tb.caret_position)));
                }
                "getConstraints" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    return Ok(Some(JavaValue::Int(tb.constraints)));
                }
                "setConstraints" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    tb.constraints = c;
                    return Ok(None);
                }
                "getTitle" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    let s_id = heap.alloc_string(&tb.title);
                    return Ok(Some(JavaValue::Object(Some(s_id))));
                }
                "setTitle" => {
                    let s = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    tb.title = s;
                    return Ok(None);
                }
                "getChars" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    let utf16: Vec<u16> = tb.text.encode_utf16().collect();
                    let mut copied = 0i32;
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Char(dst))) = heap.get_mut(arr_id) {
                            let n = dst.len().min(utf16.len());
                            dst[..n].copy_from_slice(&utf16[..n]);
                            copied = n as i32;
                        }
                    }
                    return Ok(Some(JavaValue::Int(copied)));
                }
                "setChars" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let chars = match heap.get(arr_id) {
                            Some(ObjectData::Array(ArrayData::Char(v))) => v.clone(),
                            _ => Vec::new(),
                        };
                        let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                        let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(chars.len() as i32).max(0) as usize;
                        let start = off.min(chars.len());
                        let end = start.saturating_add(len).min(chars.len());
                        let text = String::from_utf16_lossy(&chars[start..end]);
                        let tb = context.text_boxes.entry(tb_id).or_default();
                        tb.text = text;
                        tb.caret_position = tb.text.len() as i32;
                    }
                    return Ok(None);
                }
                "insert" => {
                    let ins = if let Some(sid) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        heap.get_string_utf8(sid).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let pos = args.last().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    let byte_idx = tb.text.char_indices().nth(pos).map(|(i, _)| i).unwrap_or(tb.text.len());
                    tb.text.insert_str(byte_idx, &ins);
                    tb.caret_position = tb.text.len() as i32;
                    return Ok(None);
                }
                "delete" => {
                    let off = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let len = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    let chars: Vec<char> = tb.text.chars().collect();
                    let start = off.min(chars.len());
                    let end = start.saturating_add(len).min(chars.len());
                    tb.text = chars[..start].iter().chain(chars[end..].iter()).collect();
                    tb.caret_position = tb.text.len() as i32;
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/TextField"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/TextField")
        {
            let tf_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mut tb_state = TextBoxState::default();
                    if let Some(t_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(t_id) {
                            tb_state.title = s;
                        }
                    }
                    if let Some(txt_id) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(txt_id) {
                            tb_state.text = s;
                        }
                    }
                    if let Some(ms) = args.get(2).and_then(|v| v.as_int().ok()) {
                        tb_state.max_size = ms;
                    }
                    if let Some(c) = args.get(3).and_then(|v| v.as_int().ok()) {
                        tb_state.constraints = c;
                    }
                    tb_state.caret_position = tb_state.text.len() as i32;
                    context.text_boxes.insert(tf_id, tb_state);
                    return Ok(None);
                }
                "getString" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    let s_id = heap.alloc_string(&tb.text);
                    return Ok(Some(JavaValue::Object(Some(s_id))));
                }
                "setString" => {
                    let s = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    tb.text = s;
                    tb.caret_position = tb.text.len() as i32;
                    return Ok(None);
                }
                "size" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    return Ok(Some(JavaValue::Int(tb.text.len() as i32)));
                }
                "getMaxSize" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    return Ok(Some(JavaValue::Int(tb.max_size.max(256))));
                }
                "setMaxSize" => {
                    let ms = args.first().and_then(|v| v.as_int().ok()).unwrap_or(256);
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    tb.max_size = ms;
                    return Ok(Some(JavaValue::Int(ms)));
                }
                "getCaretPosition" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    return Ok(Some(JavaValue::Int(tb.caret_position)));
                }
                "getConstraints" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    return Ok(Some(JavaValue::Int(tb.constraints)));
                }
                "setConstraints" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    tb.constraints = c;
                    return Ok(None);
                }
                "getLabel" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    let s_id = heap.alloc_string(&tb.title);
                    return Ok(Some(JavaValue::Object(Some(s_id))));
                }
                "setLabel" => {
                    let s = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    tb.title = s;
                    return Ok(None);
                }
                "getChars" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    let utf16: Vec<u16> = tb.text.encode_utf16().collect();
                    let mut copied = 0i32;
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Char(dst))) = heap.get_mut(arr_id) {
                            let n = dst.len().min(utf16.len());
                            dst[..n].copy_from_slice(&utf16[..n]);
                            copied = n as i32;
                        }
                    }
                    return Ok(Some(JavaValue::Int(copied)));
                }
                "setChars" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let chars = match heap.get(arr_id) {
                            Some(ObjectData::Array(ArrayData::Char(v))) => v.clone(),
                            _ => Vec::new(),
                        };
                        let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                        let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(chars.len() as i32).max(0) as usize;
                        let start = off.min(chars.len());
                        let end = start.saturating_add(len).min(chars.len());
                        let text = String::from_utf16_lossy(&chars[start..end]);
                        let tb = context.text_boxes.entry(tf_id).or_default();
                        tb.text = text;
                        tb.caret_position = tb.text.len() as i32;
                    }
                    return Ok(None);
                }
                "insert" => {
                    let ins = if let Some(sid) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        heap.get_string_utf8(sid).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let pos = args.last().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    let byte_idx = tb.text.char_indices().nth(pos).map(|(i, _)| i).unwrap_or(tb.text.len());
                    tb.text.insert_str(byte_idx, &ins);
                    tb.caret_position = tb.text.len() as i32;
                    return Ok(None);
                }
                "delete" => {
                    let off = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let len = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    let chars: Vec<char> = tb.text.chars().collect();
                    let start = off.min(chars.len());
                    let end = start.saturating_add(len).min(chars.len());
                    tb.text = chars[..start].iter().chain(chars[end..].iter()).collect();
                    tb.caret_position = tb.text.len() as i32;
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/Spacer"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Spacer")
        {
            let item_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" | "setMinimumSize" => {
                    let mw = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let mh = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(item_id, "minWidth", JavaValue::Int(mw));
                    heap.set_field(item_id, "minHeight", JavaValue::Int(mh));
                    return Ok(None);
                }
                "getPreferredWidth" | "getMinimumWidth" => {
                    let mw = heap.get_field(item_id, "minWidth").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(mw)));
                }
                "getPreferredHeight" | "getMinimumHeight" => {
                    let mh = heap.get_field(item_id, "minHeight").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(mh)));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/DateField"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/DateField")
        {
            let item_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(label) = args.first() {
                        heap.set_field(item_id, "label", *label);
                    }
                    if let Some(mode) = args.get(1) {
                        heap.set_field(item_id, "inputMode", *mode);
                    }
                    return Ok(None);
                }
                "setDate" => {
                    if let Some(d) = args.first() {
                        heap.set_field(item_id, "date", *d);
                    }
                    context.screen_dirty = true;
                    return Ok(None);
                }
                "getDate" => return Ok(Some(heap.get_field(item_id, "date"))),
                "setInputMode" => {
                    if let Some(m) = args.first() {
                        heap.set_field(item_id, "inputMode", *m);
                    }
                    return Ok(None);
                }
                "getInputMode" => {
                    let m = heap.get_field(item_id, "inputMode").as_int().unwrap_or(3);
                    return Ok(Some(JavaValue::Int(m)));
                }
                _ => {}
            }
        }

        // javax/microedition/lcdui/StringItem & Item (placed AFTER all specific Item subclasses)
        if cls == "javax/microedition/lcdui/StringItem"
            || cls == "javax/microedition/lcdui/Item"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/StringItem")
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Item")
        {
            let item_id = receiver.unwrap_or(ObjectId(0));
            let is_string_item = cls == "javax/microedition/lcdui/StringItem"
                || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/StringItem");
            match method_name {
                "<init>" => {
                    let label_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let text_opt = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    let mode = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let label_str = label_opt.and_then(|id| heap.get_string_utf8(id));
                    let text_str = text_opt.and_then(|id| heap.get_string_utf8(id));

                    heap.set_field(item_id, "label", JavaValue::Object(label_opt));
                    if is_string_item {
                        heap.set_field(item_id, "text", JavaValue::Object(text_opt));
                        heap.set_field(item_id, "appearanceMode", JavaValue::Int(mode));
                        context.string_items.insert(
                            item_id,
                            StringItemState {
                                label: label_str,
                                text: text_str,
                                appearance_mode: mode,
                                font: None,
                            },
                        );
                    }
                    return Ok(None);
                }
                "getText" if is_string_item => {
                    let text_val = heap.get_field(item_id, "text");
                    return Ok(Some(text_val));
                }
                "setText" if is_string_item => {
                    let text_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let text_str = text_opt.and_then(|id| heap.get_string_utf8(id));
                    heap.set_field(item_id, "text", JavaValue::Object(text_opt));
                    if let Some(state) = context.string_items.get_mut(&item_id) {
                        state.text = text_str;
                    }
                    context.screen_dirty = true;
                    return Ok(None);
                }
                "getLabel" => {
                    let label_val = heap.get_field(item_id, "label");
                    return Ok(Some(label_val));
                }
                "setLabel" => {
                    let label_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let label_str = label_opt.and_then(|id| heap.get_string_utf8(id));
                    heap.set_field(item_id, "label", JavaValue::Object(label_opt));
                    if let Some(state) = context.string_items.get_mut(&item_id) {
                        state.label = label_str;
                    }
                    context.screen_dirty = true;
                    return Ok(None);
                }
                "getAppearanceMode" => {
                    let mode = context
                        .string_items
                        .get(&item_id)
                        .map(|s| s.appearance_mode)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(mode)));
                }
                "setFont" => {
                    let font_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let Some(state) = context.string_items.get_mut(&item_id) {
                        state.font = font_opt;
                    }
                    return Ok(None);
                }
                "getFont" => {
                    let font_opt = context.string_items.get(&item_id).and_then(|s| s.font);
                    return Ok(Some(JavaValue::Object(font_opt)));
                }
                "setPreferredSize" | "setLayout" | "addCommand" | "setItemCommandListener"
                | "setDefaultCommand" | "notifyStateChanged" => return Ok(None),
                "getLayout" => return Ok(Some(JavaValue::Int(0))),
                "getPreferredWidth" | "getMinimumWidth" => {
                    return Ok(Some(JavaValue::Int(context.screen_width as i32)));
                }
                "getPreferredHeight" | "getMinimumHeight" => {
                    return Ok(Some(JavaValue::Int(20)));
                }
                _ => {}
            }
        }

        // 20. Image
        if cls == "javax/microedition/lcdui/Image" {
            match method_name {
                "createImage" => {
                    if args.len() == 2 {
                        // createImage(width, height) -> mutable off-screen (clamp 0 dimensions to >= 1, reject negative)
                        let raw_w = args[0].as_int().unwrap_or(1);
                        let raw_h = args[1].as_int().unwrap_or(1);
                        if raw_w < 0 || raw_h < 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                        }
                        let w = raw_w.max(1);
                        let h = raw_h.max(1);
                        let img = Image::new_mutable(w, h);
                        let id = heap.alloc_instance("javax/microedition/lcdui/Image");
                        context.images.insert(id, img);
                        return Ok(Some(JavaValue::Object(Some(id))));
                    } else if args.len() == 3 {
                        // createImage(byte[] data, int offset, int len) -> Non-strict PNG
                        let byte_arr_id = args[0].as_object().ok().flatten();
                        let offset_i = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                        let len_i = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);

                        if let Some(id) = byte_arr_id {
                            if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(id) {
                                if offset_i < 0
                                    || len_i < 0
                                    || (offset_i as usize) + (len_i as usize) > b.len()
                                {
                                    return Err(
                                        "EXC:java/lang/ArrayIndexOutOfBoundsException: array index out of bounds"
                                            .to_string(),
                                    );
                                }
                                let offset = offset_i as usize;
                                let len = len_i as usize;
                                let raw_slice: Vec<u8> =
                                    b[offset..offset + len].iter().map(|&x| x as u8).collect();
                                if let Ok(img) = Image::from_bytes(&raw_slice) {
                                    let img_id =
                                        heap.alloc_instance("javax/microedition/lcdui/Image");
                                    context.images.insert(img_id, img);
                                    return Ok(Some(JavaValue::Object(Some(img_id))));
                                }
                            }
                        }
                    } else if args.len() == 6 {
                        // createImage(Image image, int x, int y, int width, int height, int transform)
                        let src_id = match args[0].as_object().ok().flatten() {
                            Some(id) => id,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                            }
                        };
                        let sx = args[1].as_int().unwrap_or(0);
                        let sy = args[2].as_int().unwrap_or(0);
                        let sw = args[3].as_int().unwrap_or(1);
                        let sh = args[4].as_int().unwrap_or(1);
                        let transform = args[5].as_int().unwrap_or(0);
                        if sw <= 0 || sh <= 0 || !(0..=7).contains(&transform) {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                        }
                        if let Some(src) = context.images.get(&src_id) {
                            if sx < 0 || sy < 0 || sx + sw > src.width || sy + sh > src.height {
                                let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                                return Err(format!(
                                    "EXC:java/lang/IllegalArgumentException:{}",
                                    exc.0
                                ));
                            }
                            if sx == 0
                                && sy == 0
                                && sw == src.width
                                && sh == src.height
                                && transform == 0
                                && !src.is_mutable
                            {
                                return Ok(Some(JavaValue::Object(Some(src_id))));
                            }
                            if let Ok(img) = src.create_region(sx, sy, sw, sh, transform) {
                                let img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
                                context.images.insert(img_id, img);
                                return Ok(Some(JavaValue::Object(Some(img_id))));
                            }
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                        }
                    } else if args.len() == 1 {
                        // createImage(String name) or createImage(InputStream stream) or createImage(Image source)
                        let arg_id = match args[0].as_object().ok().flatten() {
                            Some(id) => id,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                            }
                        };
                        if let Some(path) = heap.get_string_utf8(arg_id) {
                            if let Some(ref jar) = context.jar {
                                if let Some(bytes) = jar.get_entry(&path) {
                                    if let Ok(img) = Image::from_bytes(bytes) {
                                        let img_id =
                                            heap.alloc_instance("javax/microedition/lcdui/Image");
                                        context.images.insert(img_id, img);
                                        return Ok(Some(JavaValue::Object(Some(img_id))));
                                    }
                                }
                            }
                            let exc = heap.alloc_instance("java/io/IOException");
                            return Err(format!("EXC:java/io/IOException:{}", exc.0));
                        } else if let Some(src_img) = context.images.get(&arg_id).cloned() {
                            if !src_img.is_mutable {
                                return Ok(Some(JavaValue::Object(Some(arg_id))));
                            }
                            let mut copy_img = src_img;
                            copy_img.is_mutable = false;
                            let img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
                            context.images.insert(img_id, copy_img);
                            return Ok(Some(JavaValue::Object(Some(img_id))));
                        } else {
                            // InputStream (or DataInputStream wrapping an inner InputStream): read remaining bytes
                            let stream_id = heap
                                .get_field(arg_id, "in")
                                .as_object()
                                .ok()
                                .flatten()
                                .unwrap_or(arg_id);
                            let buf_id = heap
                                .get_field(stream_id, "buf")
                                .as_object()
                                .ok()
                                .flatten();
                            let pos = heap
                                .get_field(stream_id, "pos")
                                .as_int()
                                .unwrap_or(0)
                                .max(0) as usize;
                            let count_opt = heap.get_field(stream_id, "count").as_int().ok();
                            if let Some(bid) = buf_id {
                                let raw_opt: Option<Vec<u8>> =
                                    if let Some(ObjectData::Array(ArrayData::Byte(b))) =
                                        heap.get(bid)
                                    {
                                        let end = count_opt
                                            .map(|c| (c.max(0) as usize).min(b.len()))
                                            .unwrap_or(b.len());
                                        let start = pos.min(end);
                                        Some(b[start..end].iter().map(|&x| x as u8).collect())
                                    } else {
                                        None
                                    };
                                if let Some(raw) = raw_opt {
                                    heap.set_field(
                                        stream_id,
                                        "pos",
                                        JavaValue::Int((pos + raw.len()) as i32),
                                    );
                                    if let Ok(img) = Image::from_bytes(&raw) {
                                        let img_id =
                                            heap.alloc_instance("javax/microedition/lcdui/Image");
                                        context.images.insert(img_id, img);
                                        return Ok(Some(JavaValue::Object(Some(img_id))));
                                    }
                                }
                            }
                        }
                    }
                    // Fallback empty image
                    let img = Image::new_mutable(1, 1);
                    let id = heap.alloc_instance("javax/microedition/lcdui/Image");
                    context.images.insert(id, img);
                    return Ok(Some(JavaValue::Object(Some(id))));
                }
                "createRGBImage" => {
                    let rgb_arr_id = args[0].as_object().ok().flatten();
                    let w = args[1].as_int().unwrap_or(1);
                    let h = args[2].as_int().unwrap_or(1);
                    let process_alpha = args[3].as_int().unwrap_or(0) != 0;

                    let mut pixels = vec![0u32; (w * h) as usize];
                    if let Some(aid) = rgb_arr_id {
                        if let Some(ObjectData::Array(ArrayData::Int(data))) = heap.get(aid) {
                            for (i, &argb) in data.iter().take(pixels.len()).enumerate() {
                                let a = if process_alpha {
                                    ((argb >> 24) & 0xFF) as u8
                                } else {
                                    255
                                };
                                let r = ((argb >> 16) & 0xFF) as u8;
                                let g = ((argb >> 8) & 0xFF) as u8;
                                let b = (argb & 0xFF) as u8;
                                pixels[i] = make_rgba(r, g, b, a);
                            }
                        }
                    }
                    let img = Image::new_immutable(w, h, pixels);
                    let id = heap.alloc_instance("javax/microedition/lcdui/Image");
                    context.images.insert(id, img);
                    return Ok(Some(JavaValue::Object(Some(id))));
                }
                "getGraphics" => {
                    let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
                    let target = receiver
                        .map(GraphicsTarget::Image)
                        .unwrap_or(GraphicsTarget::Display);
                    context.get_or_create_graphics(g_id, target);
                    return Ok(Some(JavaValue::Object(Some(g_id))));
                }
                "getWidth" => {
                    let w = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.width)
                        .unwrap_or(1);
                    return Ok(Some(JavaValue::Int(w)));
                }
                "getHeight" => {
                    let h = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.height)
                        .unwrap_or(1);
                    return Ok(Some(JavaValue::Int(h)));
                }
                "isMutable" => {
                    let m = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.is_mutable)
                        .unwrap_or(false);
                    return Ok(Some(JavaValue::Int(if m { 1 } else { 0 })));
                }
                "getRGB" => {
                    let rgb_arr_id = args[0].as_object().ok().flatten();
                    let offset = args[1].as_int().unwrap_or(0) as usize;
                    let scan = args[2].as_int().unwrap_or(0) as usize;
                    let x = args[3].as_int().unwrap_or(0);
                    let y = args[4].as_int().unwrap_or(0);
                    let w = args[5].as_int().unwrap_or(0);
                    let h = args[6].as_int().unwrap_or(0);

                    if let (Some(r_id), Some(aid)) = (receiver, rgb_arr_id) {
                        if let Some(img) = context.images.get(&r_id) {
                            if let Some(ObjectData::Array(ArrayData::Int(dst))) = heap.get_mut(aid)
                            {
                                img.get_rgb(dst, offset, scan, x, y, w, h);
                            }
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 21. Font
        if cls == "javax/microedition/lcdui/Font" {
            let get_font_spec = |r: Option<ObjectId>, h: &Heap| -> FontSpec {
                if let Some(fid) = r {
                    let face = h.get_field(fid, "face").as_int().unwrap_or(0);
                    let style = h.get_field(fid, "style").as_int().unwrap_or(0);
                    let size = h.get_field(fid, "size").as_int().unwrap_or(0);
                    FontSpec::new(face, style, size)
                } else {
                    FontSpec::default()
                }
            };

            match method_name {
                "getFont" => {
                    let face = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let style = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let size = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let font_id = heap.alloc_instance("javax/microedition/lcdui/Font");
                    heap.set_field(font_id, "face", JavaValue::Int(face));
                    heap.set_field(font_id, "style", JavaValue::Int(style));
                    heap.set_field(font_id, "size", JavaValue::Int(size));
                    return Ok(Some(JavaValue::Object(Some(font_id))));
                }
                "getDefaultFont" => {
                    let font_id = heap.alloc_instance("javax/microedition/lcdui/Font");
                    heap.set_field(font_id, "face", JavaValue::Int(0));
                    heap.set_field(font_id, "style", JavaValue::Int(0));
                    heap.set_field(font_id, "size", JavaValue::Int(0));
                    return Ok(Some(JavaValue::Object(Some(font_id))));
                }
                "stringWidth" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = str_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let font = get_font_spec(receiver, heap);
                    return Ok(Some(JavaValue::Int(font.string_width(&s))));
                }
                "substringWidth" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = str_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let offset = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let len = args
                        .get(2)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let font = get_font_spec(receiver, heap);
                    let sub: String = s.chars().skip(offset).take(len).collect();
                    return Ok(Some(JavaValue::Int(font.string_width(&sub))));
                }
                "charsWidth" => {
                    let arr_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let offset = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let len = args
                        .get(2)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let font = get_font_spec(receiver, heap);
                    if let Some(aid) = arr_id {
                        if let Some(ObjectData::Array(ArrayData::Char(c))) = heap.get(aid) {
                            let s: String = c
                                .iter()
                                .skip(offset)
                                .take(len)
                                .filter_map(|&ch| char::from_u32(ch as u32))
                                .collect();
                            return Ok(Some(JavaValue::Int(font.string_width(&s))));
                        }
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "charWidth" => {
                    let code = args.first().and_then(|v| v.as_int().ok()).unwrap_or(32) as u32 & 0xFFFF;
                    let c = char::from_u32(code).unwrap_or('?');
                    let font = get_font_spec(receiver, heap);
                    return Ok(Some(JavaValue::Int(font.char_width(c))));
                }
                "getHeight" => {
                    let font = get_font_spec(receiver, heap);
                    return Ok(Some(JavaValue::Int(font.get_height())));
                }
                "getBaselinePosition" => {
                    let font = get_font_spec(receiver, heap);
                    return Ok(Some(JavaValue::Int(font.get_baseline_position())));
                }
                "getStyle" => {
                    let style = receiver.map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0)).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(style)));
                }
                "getSize" => {
                    let size = receiver.map(|fid| heap.get_field(fid, "size").as_int().unwrap_or(0)).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(size)));
                }
                "getFace" => {
                    let face = receiver.map(|fid| heap.get_field(fid, "face").as_int().unwrap_or(0)).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(face)));
                }
                "isPlain" => {
                    let style = receiver.map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0)).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(if style == 0 { 1 } else { 0 })));
                }
                "isBold" => {
                    let style = receiver.map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0)).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(if style & 1 != 0 { 1 } else { 0 })));
                }
                "isItalic" => {
                    let style = receiver.map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0)).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(if style & 2 != 0 { 1 } else { 0 })));
                }
                "isUnderlined" => {
                    let style = receiver.map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0)).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(if style & 4 != 0 { 1 } else { 0 })));
                }
                _ => {}
            }
        }

        // 21b. javax/microedition/lcdui/game/Sprite & Layer (excluding TiledLayer, which is handled in 21d)
        let is_tiled_layer = cls == "javax/microedition/lcdui/game/TiledLayer"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/TiledLayer");
        let is_sprite_or_layer = !is_tiled_layer
            && (cls == "javax/microedition/lcdui/game/Sprite"
                || cls == "javax/microedition/lcdui/game/Layer"
                || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/Sprite")
                || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/Layer"));
        if is_sprite_or_layer {
            match method_name {
                "<init>" => {
                    if let Some(r) = receiver {
                        let first_obj = args.first().and_then(|v| v.as_object().ok()).flatten();
                        if descriptor == "(Ljavax/microedition/lcdui/game/Sprite;)V" {
                            if let Some(src_spr) = first_obj {
                                let img_id = heap.get_field(src_spr, "image").as_object().ok().flatten();
                                let fw = heap.get_field(src_spr, "frameWidth").as_int().unwrap_or(16).max(1);
                                let fh = heap.get_field(src_spr, "frameHeight").as_int().unwrap_or(16).max(1);
                                let x = heap.get_field(src_spr, "x").as_int().unwrap_or(0);
                                let y = heap.get_field(src_spr, "y").as_int().unwrap_or(0);
                                let vis = heap.get_field(src_spr, "visible").as_int().unwrap_or(1);
                                let frm = heap.get_field(src_spr, "frame").as_int().unwrap_or(0);
                                let trn = heap.get_field(src_spr, "transform").as_int().unwrap_or(0);
                                heap.set_field(r, "image", JavaValue::Object(img_id));
                                heap.set_field(r, "frameWidth", JavaValue::Int(fw));
                                heap.set_field(r, "frameHeight", JavaValue::Int(fh));
                                heap.set_field(r, "x", JavaValue::Int(x));
                                heap.set_field(r, "y", JavaValue::Int(y));
                                heap.set_field(r, "visible", JavaValue::Int(vis));
                                heap.set_field(r, "frame", JavaValue::Int(frm));
                                heap.set_field(r, "transform", JavaValue::Int(trn));
                                if let Some(st) = context.sprites.get(&src_spr).cloned() {
                                    context.sprites.insert(r, st);
                                }
                            } else {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                            }
                            return Ok(None);
                        }
                        let img_id = first_obj;
                        let (w, h) = if let Some(id) = img_id {
                            context
                                .images
                                .get(&id)
                                .map(|img| (img.width, img.height))
                                .unwrap_or((16, 16))
                        } else {
                            (16, 16)
                        };
                        let fw = args
                            .get(1)
                            .and_then(|v| v.as_int().ok())
                            .unwrap_or(w)
                            .max(1);
                        let fh = args
                            .get(2)
                            .and_then(|v| v.as_int().ok())
                            .unwrap_or(h)
                            .max(1);
                        heap.set_field(r, "image", JavaValue::Object(img_id));
                        heap.set_field(r, "frameWidth", JavaValue::Int(fw));
                        heap.set_field(r, "frameHeight", JavaValue::Int(fh));
                        heap.set_field(r, "x", JavaValue::Int(0));
                        heap.set_field(r, "y", JavaValue::Int(0));
                        heap.set_field(r, "visible", JavaValue::Int(1));
                        heap.set_field(r, "frame", JavaValue::Int(0));
                        heap.set_field(r, "transform", JavaValue::Int(0));
                    }
                    return Ok(None);
                }
                "getWidth" => {
                    let w = receiver
                        .map(|r| {
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);
                            if matches!(transform, 4..=7) {
                                fh
                            } else {
                                fw
                            }
                        })
                        .unwrap_or(16);
                    return Ok(Some(JavaValue::Int(w)));
                }
                "getHeight" => {
                    let h = receiver
                        .map(|r| {
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);
                            if matches!(transform, 4..=7) {
                                fw
                            } else {
                                fh
                            }
                        })
                        .unwrap_or(16);
                    return Ok(Some(JavaValue::Int(h)));
                }
                "getX" => {
                    let x = receiver
                        .and_then(|r| heap.get_field(r, "x").as_int().ok())
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(x)));
                }
                "getY" => {
                    let y = receiver
                        .and_then(|r| heap.get_field(r, "y").as_int().ok())
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(y)));
                }
                "setPosition" => {
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        heap.set_field(r, "x", JavaValue::Int(x));
                        heap.set_field(r, "y", JavaValue::Int(y));
                    }
                    return Ok(None);
                }
                "move" => {
                    let dx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dy = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        let x = heap.get_field(r, "x").as_int().unwrap_or(0);
                        let y = heap.get_field(r, "y").as_int().unwrap_or(0);
                        heap.set_field(r, "x", JavaValue::Int(x + dx));
                        heap.set_field(r, "y", JavaValue::Int(y + dy));
                    }
                    return Ok(None);
                }
                "setVisible" => {
                    let v = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    if let Some(r) = receiver {
                        heap.set_field(r, "visible", JavaValue::Int(v));
                    }
                    return Ok(None);
                }
                "isVisible" => {
                    let v = receiver
                        .and_then(|r| heap.get_field(r, "visible").as_int().ok())
                        .unwrap_or(1);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "defineReferencePixel" => {
                    let rx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let ry = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        heap.set_field(r, "refX", JavaValue::Int(rx));
                        heap.set_field(r, "refY", JavaValue::Int(ry));
                        let spr = context.sprites.entry(r).or_default();
                        spr.ref_x = rx;
                        spr.ref_y = ry;
                    }
                    return Ok(None);
                }
                "setRefPixelPosition" => {
                    let target_x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let target_y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        let spr = context.sprites.entry(r).or_default();
                        let ref_x = spr.ref_x;
                        let ref_y = spr.ref_y;
                        let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                        let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                        let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);

                        let (dx, dy) = match transform {
                            0 /* TRANS_NONE */ => (ref_x, ref_y),
                            1 /* TRANS_MIRROR_ROT180 */ => (ref_x, fh - 1 - ref_y),
                            2 /* TRANS_MIRROR */ => (fw - 1 - ref_x, ref_y),
                            3 /* TRANS_ROT180 */ => (fw - 1 - ref_x, fh - 1 - ref_y),
                            4 /* TRANS_MIRROR_ROT270 */ => (ref_y, ref_x),
                            5 /* TRANS_ROT90 */ => (fh - 1 - ref_y, ref_x),
                            6 /* TRANS_ROT270 */ => (ref_y, fw - 1 - ref_x),
                            7 /* TRANS_MIRROR_ROT90 */ => (fh - 1 - ref_y, fw - 1 - ref_x),
                            _ => (ref_x, ref_y),
                        };

                        let new_x = target_x - dx;
                        let new_y = target_y - dy;
                        heap.set_field(r, "x", JavaValue::Int(new_x));
                        heap.set_field(r, "y", JavaValue::Int(new_y));
                    }
                    return Ok(None);
                }
                "getRefPixelX" => {
                    if let Some(r) = receiver {
                        let sx = heap.get_field(r, "x").as_int().unwrap_or(0);
                        let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                        let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                        let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);
                        let spr = context.sprites.entry(r).or_default();
                        let ref_x = spr.ref_x;
                        let ref_y = spr.ref_y;

                        let dx = match transform {
                            0 => ref_x,
                            1 => ref_x,
                            2 => fw - 1 - ref_x,
                            3 => fw - 1 - ref_x,
                            4 => ref_y,
                            5 => fh - 1 - ref_y,
                            6 => ref_y,
                            7 => fh - 1 - ref_y,
                            _ => ref_x,
                        };
                        return Ok(Some(JavaValue::Int(sx + dx)));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "getRefPixelY" => {
                    if let Some(r) = receiver {
                        let sy = heap.get_field(r, "y").as_int().unwrap_or(0);
                        let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                        let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                        let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);
                        let spr = context.sprites.entry(r).or_default();
                        let ref_x = spr.ref_x;
                        let ref_y = spr.ref_y;

                        let dy = match transform {
                            0 => ref_y,
                            1 => fh - 1 - ref_y,
                            2 => ref_y,
                            3 => fh - 1 - ref_y,
                            4 => ref_x,
                            5 => ref_x,
                            6 => fw - 1 - ref_x,
                            7 => fw - 1 - ref_x,
                            _ => ref_y,
                        };
                        return Ok(Some(JavaValue::Int(sy + dy)));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "setFrameSequence" => {
                    let r = match receiver {
                        Some(r) => r,
                        None => return Ok(None),
                    };
                    let raw_frames = {
                        let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                        let img = img_id.and_then(|id| context.images.get(&id));
                        let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                        let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                        img.map(|im| (im.width / fw) * (im.height / fh))
                            .unwrap_or(1)
                            .max(1)
                    };

                    let seq_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let spr = context.sprites.entry(r).or_default();
                    if let Some(arr_id) = seq_opt {
                        let ints: Vec<i32> = match heap.get(arr_id) {
                            Some(ObjectData::Array(ArrayData::Int(arr))) => arr.clone(),
                            _ => Vec::new(),
                        };
                        if ints.is_empty() {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                        }
                        for &frame_idx in &ints {
                            if frame_idx < 0 || frame_idx >= raw_frames {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                ));
                            }
                        }
                        spr.frame_sequence = Some(ints.clone());
                        spr.sequence_index = 0;
                        heap.set_field(r, "frame", JavaValue::Int(ints[0]));
                    } else {
                        spr.frame_sequence = None;
                        spr.sequence_index = 0;
                        heap.set_field(r, "frame", JavaValue::Int(0));
                    }
                    return Ok(None);
                }
                "getFrameSequenceLength" => {
                    let r = receiver.unwrap_or(ObjectId(0));
                    let spr = context.sprites.entry(r).or_default();
                    if let Some(ref seq) = spr.frame_sequence {
                        return Ok(Some(JavaValue::Int(seq.len() as i32)));
                    } else {
                        let raw_frames = {
                            let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                            let img = img_id.and_then(|id| context.images.get(&id));
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            img.map(|im| (im.width / fw) * (im.height / fh))
                                .unwrap_or(1)
                                .max(1)
                        };
                        return Ok(Some(JavaValue::Int(raw_frames)));
                    }
                }
                "setFrame" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        let spr = context.sprites.entry(r).or_default();
                        let seq_len = if let Some(ref seq) = spr.frame_sequence {
                            seq.len() as i32
                        } else {
                            let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                            let img = img_id.and_then(|id| context.images.get(&id));
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            img.map(|im| (im.width / fw) * (im.height / fh))
                                .unwrap_or(1)
                                .max(1)
                        };
                        if idx < 0 || idx >= seq_len {
                            let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                            return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                        }
                        spr.sequence_index = idx as usize;
                        let real_frame = if let Some(ref seq) = spr.frame_sequence {
                            seq[spr.sequence_index]
                        } else {
                            idx
                        };
                        heap.set_field(r, "frame", JavaValue::Int(real_frame));
                    }
                    return Ok(None);
                }
                "getFrame" => {
                    let r = receiver.unwrap_or(ObjectId(0));
                    let spr = context.sprites.entry(r).or_default();
                    return Ok(Some(JavaValue::Int(spr.sequence_index as i32)));
                }
                "nextFrame" => {
                    if let Some(r) = receiver {
                        let spr = context.sprites.entry(r).or_default();
                        let seq_len = if let Some(ref seq) = spr.frame_sequence {
                            seq.len()
                        } else {
                            let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                            let img = img_id.and_then(|id| context.images.get(&id));
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            img.map(|im| ((im.width / fw) * (im.height / fh)) as usize)
                                .unwrap_or(1)
                                .max(1)
                        };
                        spr.sequence_index = (spr.sequence_index + 1) % seq_len;
                        let real_frame = if let Some(ref seq) = spr.frame_sequence {
                            seq[spr.sequence_index]
                        } else {
                            spr.sequence_index as i32
                        };
                        heap.set_field(r, "frame", JavaValue::Int(real_frame));
                    }
                    return Ok(None);
                }
                "prevFrame" => {
                    if let Some(r) = receiver {
                        let spr = context.sprites.entry(r).or_default();
                        let seq_len = if let Some(ref seq) = spr.frame_sequence {
                            seq.len()
                        } else {
                            let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                            let img = img_id.and_then(|id| context.images.get(&id));
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            img.map(|im| ((im.width / fw) * (im.height / fh)) as usize)
                                .unwrap_or(1)
                                .max(1)
                        };
                        spr.sequence_index = if spr.sequence_index == 0 {
                            seq_len - 1
                        } else {
                            spr.sequence_index - 1
                        };
                        let real_frame = if let Some(ref seq) = spr.frame_sequence {
                            seq[spr.sequence_index]
                        } else {
                            spr.sequence_index as i32
                        };
                        heap.set_field(r, "frame", JavaValue::Int(real_frame));
                    }
                    return Ok(None);
                }
                "getRawFrameCount" => {
                    let total = receiver
                        .and_then(|r| {
                            let img_id = heap.get_field(r, "image").as_object().ok().flatten()?;
                            let img = context.images.get(&img_id)?;
                            let fw = heap
                                .get_field(r, "frameWidth")
                                .as_int()
                                .ok()
                                .unwrap_or(16)
                                .max(1);
                            let fh = heap
                                .get_field(r, "frameHeight")
                                .as_int()
                                .ok()
                                .unwrap_or(16)
                                .max(1);
                            Some((img.width / fw) * (img.height / fh))
                        })
                        .unwrap_or(1);
                    return Ok(Some(JavaValue::Int(total.max(1))));
                }
                "setImage" => {
                    let img_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let fw = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(16)
                        .max(1);
                    let fh = args
                        .get(2)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(16)
                        .max(1);
                    if let Some(r) = receiver {
                        heap.set_field(r, "image", JavaValue::Object(img_id));
                        heap.set_field(r, "frameWidth", JavaValue::Int(fw));
                        heap.set_field(r, "frameHeight", JavaValue::Int(fh));
                    }
                    return Ok(None);
                }
                "setTransform" => {
                    let new_t = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        let old_t = heap.get_field(r, "transform").as_int().unwrap_or(0);
                        if old_t != new_t {
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            let spr = context.sprites.entry(r).or_default();
                            let ref_x = spr.ref_x;
                            let ref_y = spr.ref_y;

                            let calc_d = |t: i32| -> (i32, i32) {
                                match t {
                                    0 /* TRANS_NONE */ => (ref_x, ref_y),
                                    1 /* TRANS_MIRROR_ROT180 */ => (ref_x, fh - 1 - ref_y),
                                    2 /* TRANS_MIRROR */ => (fw - 1 - ref_x, ref_y),
                                    3 /* TRANS_ROT180 */ => (fw - 1 - ref_x, fh - 1 - ref_y),
                                    4 /* TRANS_MIRROR_ROT270 */ => (ref_y, ref_x),
                                    5 /* TRANS_ROT90 */ => (fh - 1 - ref_y, ref_x),
                                    6 /* TRANS_ROT270 */ => (ref_y, fw - 1 - ref_x),
                                    7 /* TRANS_MIRROR_ROT90 */ => (fh - 1 - ref_y, fw - 1 - ref_x),
                                    _ => (ref_x, ref_y),
                                }
                            };

                            let (dx_old, dy_old) = calc_d(old_t);
                            let (dx_new, dy_new) = calc_d(new_t);

                            let cur_x = heap.get_field(r, "x").as_int().unwrap_or(0);
                            let cur_y = heap.get_field(r, "y").as_int().unwrap_or(0);

                            let new_x = cur_x + dx_old - dx_new;
                            let new_y = cur_y + dy_old - dy_new;

                            heap.set_field(r, "x", JavaValue::Int(new_x));
                            heap.set_field(r, "y", JavaValue::Int(new_y));
                            heap.set_field(r, "transform", JavaValue::Int(new_t));
                        }
                    }
                    return Ok(None);
                }
                "paint" => {
                    let g_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let (Some(r), Some(gid)) = (receiver, g_id) {
                        let visible = heap.get_field(r, "visible").as_int().unwrap_or(1) != 0;
                        let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                        if let (true, Some(iid)) = (visible, img_id) {
                            let sx = heap.get_field(r, "x").as_int().unwrap_or(0);
                            let sy = heap.get_field(r, "y").as_int().unwrap_or(0);
                            let fw = heap
                                .get_field(r, "frameWidth")
                                .as_int()
                                .ok()
                                .unwrap_or(16)
                                .max(1);
                            let fh = heap
                                .get_field(r, "frameHeight")
                                .as_int()
                                .ok()
                                .unwrap_or(16)
                                .max(1);
                            let frame = heap.get_field(r, "frame").as_int().unwrap_or(0);
                            let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);
                            if let Some(img) = context.images.get(&iid).cloned() {
                                let cols = (img.width / fw).max(1);
                                let col = frame % cols;
                                let row = frame / cols;
                                let src_x = col * fw;
                                let src_y = row * fh;
                                if let Some(gc) = context.graphics_contexts.get(&gid) {
                                    let target = gc.target;
                                    let g_clone = gc.graphics.clone();
                                    with_graphics_target_mut(context, target, |target_pixels| {
                                        g_clone.draw_region(
                                            target_pixels,
                                            &img,
                                            src_x,
                                            src_y,
                                            fw,
                                            fh,
                                            transform,
                                            sx,
                                            sy,
                                            0,
                                        );
                                    });
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                "defineCollisionRectangle" => {
                    let cx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let cy = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let cw = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let ch = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if cw < 0 || ch < 0 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                    }
                    if let Some(r) = receiver {
                        let spr = context.sprites.entry(r).or_default();
                        spr.col_x = cx;
                        spr.col_y = cy;
                        spr.col_w = Some(cw);
                        spr.col_h = Some(ch);
                    }
                    return Ok(None);
                }
                "collidesWith" => {
                    let r = match receiver {
                        Some(r) => r,
                        None => return Ok(Some(JavaValue::Int(0))),
                    };
                    let self_vis = heap.get_field(r, "visible").as_int().unwrap_or(1) != 0;
                    if !self_vis {
                        return Ok(Some(JavaValue::Int(0)));
                    }

                    // Helper to compute transformed collision rectangle and pixel sampling for a Sprite ObjectId
                    let get_sprite_info = |spr_id: ObjectId,
                                           heap: &Heap,
                                           context: &VmContext|
                     -> (i32, i32, i32, i32, i32, i32, i32, i32, Option<Image>) {
                        let sx = heap.get_field(spr_id, "x").as_int().unwrap_or(0);
                        let sy = heap.get_field(spr_id, "y").as_int().unwrap_or(0);
                        let fw = heap.get_field(spr_id, "frameWidth").as_int().unwrap_or(16).max(1);
                        let fh = heap.get_field(spr_id, "frameHeight").as_int().unwrap_or(16).max(1);
                        let transform = heap.get_field(spr_id, "transform").as_int().unwrap_or(0);
                        let img = heap
                            .get_field(spr_id, "image")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|id| context.images.get(&id).cloned());
                        let (cx, cy, cw, ch) = if let Some(st) = context.sprites.get(&spr_id) {
                            (
                                st.col_x,
                                st.col_y,
                                st.col_w.unwrap_or(fw),
                                st.col_h.unwrap_or(fh),
                            )
                        } else {
                            (0, 0, fw, fh)
                        };
                        let (tx, ty, tw, th) = match transform {
                            0 /* TRANS_NONE */ => (cx, cy, cw, ch),
                            1 /* TRANS_MIRROR_ROT180 */ => (cx, fh - cy - ch, cw, ch),
                            2 /* TRANS_MIRROR */ => (fw - cx - cw, cy, cw, ch),
                            3 /* TRANS_ROT180 */ => (fw - cx - cw, fh - cy - ch, cw, ch),
                            4 /* TRANS_MIRROR_ROT270 */ => (cy, cx, ch, cw),
                            5 /* TRANS_ROT90 */ => (fh - cy - ch, cx, ch, cw),
                            6 /* TRANS_ROT270 */ => (cy, fw - cx - cw, ch, cw),
                            7 /* TRANS_MIRROR_ROT90 */ => (fh - cy - ch, fw - cx - cw, ch, cw),
                            _ => (cx, cy, cw, ch),
                        };
                        (sx + tx, sy + ty, tw, th, sx, sy, fw, fh, img)
                    };

                    let sample_sprite_alpha = |spr_id: ObjectId,
                                               screen_x: i32,
                                               screen_y: i32,
                                               sx: i32,
                                               sy: i32,
                                               fw: i32,
                                               fh: i32,
                                               img: &Option<Image>,
                                               heap: &Heap|
                     -> u8 {
                        let img = match img {
                            Some(im) => im,
                            None => return 255,
                        };
                        let frame = heap.get_field(spr_id, "frame").as_int().unwrap_or(0);
                        let transform = heap.get_field(spr_id, "transform").as_int().unwrap_or(0);
                        let (bw, bh) = if matches!(transform, 4..=7) {
                            (fh, fw)
                        } else {
                            (fw, fh)
                        };
                        let lx = screen_x - sx;
                        let ly = screen_y - sy;
                        if lx < 0 || lx >= bw || ly < 0 || ly >= bh {
                            return 0;
                        }
                        let (ux, uy) = match transform {
                            0 => (lx, ly),
                            1 => (lx, fh - 1 - ly),
                            2 => (fw - 1 - lx, ly),
                            3 => (fw - 1 - lx, fh - 1 - ly),
                            4 => (ly, lx),
                            5 => (ly, fh - 1 - lx),
                            6 => (fw - 1 - ly, lx),
                            7 => (fw - 1 - ly, fh - 1 - lx),
                            _ => (lx, ly),
                        };
                        let cols = (img.width / fw).max(1);
                        let src_x = (frame % cols) * fw + ux;
                        let src_y = (frame / cols) * fh + uy;
                        if src_x >= 0 && src_x < img.width && src_y >= 0 && src_y < img.height {
                            ((img.pixels[(src_y * img.width + src_x) as usize] >> 24) & 0xFF) as u8
                        } else {
                            0
                        }
                    };

                    let (x1, y1, w1, h1, sx1, sy1, fw1, fh1, img1) =
                        get_sprite_info(r, heap, context);
                    if w1 <= 0 || h1 <= 0 {
                        return Ok(Some(JavaValue::Int(0)));
                    }

                    let target_obj = match args.first().and_then(|v| v.as_object().ok()).flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };

                    if descriptor == "(Ljavax/microedition/lcdui/game/Sprite;Z)Z" {
                        let pixel_level =
                            args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                        let other_vis =
                            heap.get_field(target_obj, "visible").as_int().unwrap_or(1) != 0;
                        if !other_vis {
                            return Ok(Some(JavaValue::Int(0)));
                        }
                        let (x2, y2, w2, h2, sx2, sy2, fw2, fh2, img2) =
                            get_sprite_info(target_obj, heap, context);
                        if w2 <= 0 || h2 <= 0 {
                            return Ok(Some(JavaValue::Int(0)));
                        }
                        let ix1 = x1.max(x2);
                        let iy1 = y1.max(y2);
                        let ix2 = (x1 + w1).min(x2 + w2);
                        let iy2 = (y1 + h1).min(y2 + h2);
                        if ix2 <= ix1 || iy2 <= iy1 {
                            return Ok(Some(JavaValue::Int(0)));
                        }
                        if !pixel_level {
                            return Ok(Some(JavaValue::Int(1)));
                        }
                        for py in iy1..iy2 {
                            for px in ix1..ix2 {
                                if sample_sprite_alpha(r, px, py, sx1, sy1, fw1, fh1, &img1, heap)
                                    > 0
                                    && sample_sprite_alpha(
                                        target_obj, px, py, sx2, sy2, fw2, fh2, &img2, heap,
                                    ) > 0
                                {
                                    return Ok(Some(JavaValue::Int(1)));
                                }
                            }
                        }
                        return Ok(Some(JavaValue::Int(0)));
                    } else if descriptor == "(Ljavax/microedition/lcdui/game/TiledLayer;Z)Z" {
                        let pixel_level =
                            args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                        let tl_vis =
                            heap.get_field(target_obj, "visible").as_int().unwrap_or(1) != 0;
                        if !tl_vis {
                            return Ok(Some(JavaValue::Int(0)));
                        }
                        let tl = match context.tiled_layers.get(&target_obj) {
                            Some(t) => t,
                            None => return Ok(Some(JavaValue::Int(0))),
                        };
                        let tl_x = heap.get_field(target_obj, "x").as_int().unwrap_or(0);
                        let tl_y = heap.get_field(target_obj, "y").as_int().unwrap_or(0);
                        let tl_w = tl.columns * tl.tile_width;
                        let tl_h = tl.rows * tl.tile_height;
                        let ix1 = x1.max(tl_x);
                        let iy1 = y1.max(tl_y);
                        let ix2 = (x1 + w1).min(tl_x + tl_w);
                        let iy2 = (y1 + h1).min(tl_y + tl_h);
                        if ix2 <= ix1 || iy2 <= iy1 {
                            return Ok(Some(JavaValue::Int(0)));
                        }
                        let tl_img = tl.image_id.and_then(|id| context.images.get(&id));
                        let tiles_per_row = tl_img
                            .map(|im| (im.width / tl.tile_width).max(1))
                            .unwrap_or(1);

                        let min_col = ((ix1 - tl_x) / tl.tile_width).max(0);
                        let max_col = ((ix2 - 1 - tl_x) / tl.tile_width).min(tl.columns - 1);
                        let min_row = ((iy1 - tl_y) / tl.tile_height).max(0);
                        let max_row = ((iy2 - 1 - tl_y) / tl.tile_height).min(tl.rows - 1);

                        for row in min_row..=max_row {
                            for col in min_col..=max_col {
                                let cell_val = tl.cells[(row * tl.columns + col) as usize];
                                let static_idx = if cell_val < 0 {
                                    let slot = (-cell_val - 1) as usize;
                                    tl.animated_tiles.get(slot).copied().unwrap_or(0)
                                } else {
                                    cell_val
                                };
                                if static_idx <= 0 {
                                    continue;
                                }
                                if !pixel_level {
                                    return Ok(Some(JavaValue::Int(1)));
                                }
                                let cell_x1 = (tl_x + col * tl.tile_width).max(ix1);
                                let cell_y1 = (tl_y + row * tl.tile_height).max(iy1);
                                let cell_x2 = (tl_x + (col + 1) * tl.tile_width).min(ix2);
                                let cell_y2 = (tl_y + (row + 1) * tl.tile_height).min(iy2);
                                let tile_src_x =
                                    ((static_idx - 1) % tiles_per_row) * tl.tile_width;
                                let tile_src_y =
                                    ((static_idx - 1) / tiles_per_row) * tl.tile_height;
                                for py in cell_y1..cell_y2 {
                                    for px in cell_x1..cell_x2 {
                                        if sample_sprite_alpha(
                                            r, px, py, sx1, sy1, fw1, fh1, &img1, heap,
                                        ) == 0
                                        {
                                            continue;
                                        }
                                        let tl_alpha = if let Some(im) = tl_img {
                                            let tx =
                                                tile_src_x + (px - (tl_x + col * tl.tile_width));
                                            let ty =
                                                tile_src_y + (py - (tl_y + row * tl.tile_height));
                                            if tx >= 0
                                                && tx < im.width
                                                && ty >= 0
                                                && ty < im.height
                                            {
                                                ((im.pixels[(ty * im.width + tx) as usize] >> 24)
                                                    & 0xFF)
                                                    as u8
                                            } else {
                                                0
                                            }
                                        } else {
                                            255
                                        };
                                        if tl_alpha > 0 {
                                            return Ok(Some(JavaValue::Int(1)));
                                        }
                                    }
                                }
                            }
                        }
                        return Ok(Some(JavaValue::Int(0)));
                    } else if descriptor == "(Ljavax/microedition/lcdui/Image;IIZ)Z" {
                        let img_x = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                        let img_y = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                        let pixel_level =
                            args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                        let other_img = match context.images.get(&target_obj) {
                            Some(im) => im,
                            None => return Ok(Some(JavaValue::Int(0))),
                        };
                        let ix1 = x1.max(img_x);
                        let iy1 = y1.max(img_y);
                        let ix2 = (x1 + w1).min(img_x + other_img.width);
                        let iy2 = (y1 + h1).min(img_y + other_img.height);
                        if ix2 <= ix1 || iy2 <= iy1 {
                            return Ok(Some(JavaValue::Int(0)));
                        }
                        if !pixel_level {
                            return Ok(Some(JavaValue::Int(1)));
                        }
                        for py in iy1..iy2 {
                            for px in ix1..ix2 {
                                if sample_sprite_alpha(r, px, py, sx1, sy1, fw1, fh1, &img1, heap)
                                    == 0
                                {
                                    continue;
                                }
                                let ox = px - img_x;
                                let oy = py - img_y;
                                if ox >= 0
                                    && ox < other_img.width
                                    && oy >= 0
                                    && oy < other_img.height
                                {
                                    let a = (other_img.pixels[(oy * other_img.width + ox) as usize]
                                        >> 24)
                                        & 0xFF;
                                    if a > 0 {
                                        return Ok(Some(JavaValue::Int(1)));
                                    }
                                }
                            }
                        }
                        return Ok(Some(JavaValue::Int(0)));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                _ => {}
            }
        }

        // 21c. javax/microedition/lcdui/game/LayerManager
        if cls == "javax/microedition/lcdui/game/LayerManager"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/LayerManager")
        {
            let lm_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    context.layer_managers.entry(lm_id).or_default();
                    return Ok(None);
                }
                "append" => {
                    if let Some(layer_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let lm = context.layer_managers.entry(lm_id).or_default();
                        lm.layers.retain(|&id| id != layer_id);
                        lm.layers.push(layer_id);
                    }
                    return Ok(None);
                }
                "insert" => {
                    let layer_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let idx = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(lid) = layer_id {
                        let lm = context.layer_managers.entry(lm_id).or_default();
                        lm.layers.retain(|&id| id != lid);
                        let pos = (idx as usize).min(lm.layers.len());
                        lm.layers.insert(pos, lid);
                    }
                    return Ok(None);
                }
                "getLayerAt" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let lm = context.layer_managers.entry(lm_id).or_default();
                    if idx >= 0 && (idx as usize) < lm.layers.len() {
                        return Ok(Some(JavaValue::Object(Some(lm.layers[idx as usize]))));
                    }
                    let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                    return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                }
                "getSize" => {
                    let lm = context.layer_managers.entry(lm_id).or_default();
                    return Ok(Some(JavaValue::Int(lm.layers.len() as i32)));
                }
                "remove" => {
                    if let Some(layer_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let lm = context.layer_managers.entry(lm_id).or_default();
                        lm.layers.retain(|&id| id != layer_id);
                    }
                    return Ok(None);
                }
                "setViewWindow" => {
                    let vx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let vy = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let vw = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let vh = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let lm = context.layer_managers.entry(lm_id).or_default();
                    lm.view_x = vx;
                    lm.view_y = vy;
                    lm.view_w = vw;
                    lm.view_h = vh;
                    return Ok(None);
                }
                "paint" => {
                    let g_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let px = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let py = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(gid) = g_id {
                        let lm_state = context.layer_managers.entry(lm_id).or_default().clone();
                        let layers_to_paint: Vec<ObjectId> =
                            lm_state.layers.into_iter().rev().collect();

                        for layer_id in layers_to_paint {
                            let visible =
                                heap.get_field(layer_id, "visible").as_int().unwrap_or(1) != 0;
                            if !visible {
                                continue;
                            }
                            let lx = heap.get_field(layer_id, "x").as_int().unwrap_or(0);
                            let ly = heap.get_field(layer_id, "y").as_int().unwrap_or(0);
                            let draw_x = px + (lx - lm_state.view_x);
                            let draw_y = py + (ly - lm_state.view_y);

                            // Check if this layer is a TiledLayer
                            if let Some(tl) = context.tiled_layers.get(&layer_id).cloned() {
                                if let Some(iid) = tl.image_id {
                                    if let Some(img) = context.images.get(&iid).cloned() {
                                        let tiles_per_row = (img.width / tl.tile_width).max(1);
                                        if let Some(gc) = context.graphics_contexts.get_mut(&gid) {
                                            let target = gc.target;
                                            let orig_clip_x = gc.graphics.clip_x;
                                            let orig_clip_y = gc.graphics.clip_y;
                                            let orig_clip_w = gc.graphics.clip_w;
                                            let orig_clip_h = gc.graphics.clip_h;

                                            if lm_state.view_w > 0 && lm_state.view_h > 0 {
                                                gc.graphics.clip_rect(
                                                    px,
                                                    py,
                                                    lm_state.view_w,
                                                    lm_state.view_h,
                                                );
                                            }

                                            let g_clone = gc.graphics.clone();
                                            with_graphics_target_mut(context, target, |buf| {
                                                for r in 0..tl.rows {
                                                    for c in 0..tl.columns {
                                                        let cell_val =
                                                            tl.cells[(r * tl.columns + c) as usize];
                                                        let static_idx = if cell_val < 0 {
                                                            let anim_slot =
                                                                (-cell_val - 1) as usize;
                                                            tl.animated_tiles
                                                                .get(anim_slot)
                                                                .copied()
                                                                .unwrap_or(0)
                                                        } else {
                                                            cell_val
                                                        };
                                                        if static_idx <= 0 {
                                                            continue;
                                                        }
                                                        let src_col =
                                                            (static_idx - 1) % tiles_per_row;
                                                        let src_row =
                                                            (static_idx - 1) / tiles_per_row;
                                                        let src_x = src_col * tl.tile_width;
                                                        let src_y = src_row * tl.tile_height;
                                                        let dest_x = draw_x + c * tl.tile_width;
                                                        let dest_y = draw_y + r * tl.tile_height;

                                                        g_clone.draw_region(
                                                            buf,
                                                            &img,
                                                            src_x,
                                                            src_y,
                                                            tl.tile_width,
                                                            tl.tile_height,
                                                            0,
                                                            dest_x,
                                                            dest_y,
                                                            0,
                                                        );
                                                    }
                                                }
                                            });

                                            if let Some(gc_rest) =
                                                context.graphics_contexts.get_mut(&gid)
                                            {
                                                gc_rest.graphics.clip_x = orig_clip_x;
                                                gc_rest.graphics.clip_y = orig_clip_y;
                                                gc_rest.graphics.clip_w = orig_clip_w;
                                                gc_rest.graphics.clip_h = orig_clip_h;
                                            }
                                        }
                                    }
                                }
                                continue;
                            }

                            let img_id =
                                heap.get_field(layer_id, "image").as_object().ok().flatten();
                            if let Some(iid) = img_id {
                                let fw = heap
                                    .get_field(layer_id, "frameWidth")
                                    .as_int()
                                    .ok()
                                    .unwrap_or(16)
                                    .max(1);
                                let fh = heap
                                    .get_field(layer_id, "frameHeight")
                                    .as_int()
                                    .ok()
                                    .unwrap_or(16)
                                    .max(1);
                                let frame =
                                    heap.get_field(layer_id, "frame").as_int().unwrap_or(0);
                                let transform = heap
                                    .get_field(layer_id, "transform")
                                    .as_int()
                                    .unwrap_or(0);

                                if let Some(img) = context.images.get(&iid).cloned() {
                                    let cols = (img.width / fw).max(1);
                                    let col = frame % cols;
                                    let row = frame / cols;
                                    let src_x = col * fw;
                                    let src_y = row * fh;

                                    if let Some(gc) = context.graphics_contexts.get_mut(&gid) {
                                        let target = gc.target;
                                        let orig_clip_x = gc.graphics.clip_x;
                                        let orig_clip_y = gc.graphics.clip_y;
                                        let orig_clip_w = gc.graphics.clip_w;
                                        let orig_clip_h = gc.graphics.clip_h;

                                        if lm_state.view_w > 0 && lm_state.view_h > 0 {
                                            gc.graphics.clip_rect(
                                                px,
                                                py,
                                                lm_state.view_w,
                                                lm_state.view_h,
                                            );
                                        }

                                        let g_clone = gc.graphics.clone();
                                        with_graphics_target_mut(context, target, |buf| {
                                            g_clone.draw_region(
                                                buf, &img, src_x, src_y, fw, fh, transform,
                                                draw_x, draw_y, 0,
                                            );
                                        });

                                        if let Some(gc_rest) =
                                            context.graphics_contexts.get_mut(&gid)
                                        {
                                            gc_rest.graphics.clip_x = orig_clip_x;
                                            gc_rest.graphics.clip_y = orig_clip_y;
                                            gc_rest.graphics.clip_w = orig_clip_w;
                                            gc_rest.graphics.clip_h = orig_clip_h;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 21d. javax/microedition/lcdui/game/TiledLayer
        if cls == "javax/microedition/lcdui/game/TiledLayer"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/TiledLayer")
        {
            let tl_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let cols = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let rows = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let img_id = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let tw = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let th = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let Some(img_obj_id) = img_id else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                    };
                    if cols <= 0 || rows <= 0 || tw <= 0 || th <= 0 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                    }

                    if let Some(img) = context.images.get(&img_obj_id) {
                        if img.width % tw != 0 || img.height % th != 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                        }
                    }

                    heap.set_field(tl_id, "columns", JavaValue::Int(cols));
                    heap.set_field(tl_id, "rows", JavaValue::Int(rows));
                    heap.set_field(tl_id, "tileWidth", JavaValue::Int(tw));
                    heap.set_field(tl_id, "tileHeight", JavaValue::Int(th));
                    heap.set_field(tl_id, "width", JavaValue::Int(cols * tw));
                    heap.set_field(tl_id, "height", JavaValue::Int(rows * th));
                    heap.set_field(tl_id, "x", JavaValue::Int(0));
                    heap.set_field(tl_id, "y", JavaValue::Int(0));
                    heap.set_field(tl_id, "visible", JavaValue::Int(1));
                    heap.set_field(tl_id, "image", JavaValue::Object(img_id));

                    context.tiled_layers.insert(
                        tl_id,
                        TiledLayerState {
                            columns: cols,
                            rows,
                            tile_width: tw,
                            tile_height: th,
                            image_id: img_id,
                            cells: vec![0; (cols * rows) as usize],
                            animated_tiles: Vec::new(),
                        },
                    );
                    return Ok(None);
                }
                "setCell" => {
                    let col = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let row = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let tile_idx = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let (cols, rows, num_static, anim_count) = {
                        let tl = match context.tiled_layers.get(&tl_id) {
                            Some(t) => t,
                            None => return Ok(None),
                        };
                        let img_w = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.width)
                            .unwrap_or(16);
                        let img_h = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.height)
                            .unwrap_or(16);
                        let n_stat = (img_w / tl.tile_width) * (img_h / tl.tile_height);
                        (tl.columns, tl.rows, n_stat, tl.animated_tiles.len())
                    };

                    if col < 0 || col >= cols || row < 0 || row >= rows {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                    }

                    if tile_idx < 0 {
                        let anim_idx = (-tile_idx - 1) as usize;
                        if anim_idx >= anim_count {
                            let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                            return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                        }
                    } else if tile_idx > num_static {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                    }

                    if let Some(tl) = context.tiled_layers.get_mut(&tl_id) {
                        tl.cells[(row * cols + col) as usize] = tile_idx;
                    }
                    return Ok(None);
                }
                "getCell" => {
                    let col = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let row = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(tl) = context.tiled_layers.get(&tl_id) {
                        if col < 0 || col >= tl.columns || row < 0 || row >= tl.rows {
                            let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                            return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                        }
                        let val = tl.cells[(row * tl.columns + col) as usize];
                        return Ok(Some(JavaValue::Int(val)));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "fillCells" => {
                    let col = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let row = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let num_cols = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let num_rows = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let tile_idx = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let (cols, rows, num_static, anim_count) = {
                        let tl = match context.tiled_layers.get(&tl_id) {
                            Some(t) => t,
                            None => return Ok(None),
                        };
                        let img_w = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.width)
                            .unwrap_or(16);
                        let img_h = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.height)
                            .unwrap_or(16);
                        let n_stat = (img_w / tl.tile_width) * (img_h / tl.tile_height);
                        (tl.columns, tl.rows, n_stat, tl.animated_tiles.len())
                    };

                    if num_cols < 0
                        || num_rows < 0
                        || col < 0
                        || col + num_cols > cols
                        || row < 0
                        || row + num_rows > rows
                    {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                    }

                    if tile_idx < 0 {
                        let anim_idx = (-tile_idx - 1) as usize;
                        if anim_idx >= anim_count {
                            let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                            return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                        }
                    } else if tile_idx > num_static {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                    }

                    if let Some(tl) = context.tiled_layers.get_mut(&tl_id) {
                        for r in row..row + num_rows {
                            for c in col..col + num_cols {
                                tl.cells[(r * cols + c) as usize] = tile_idx;
                            }
                        }
                    }
                    return Ok(None);
                }
                "createAnimatedTile" => {
                    let static_idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let num_static = {
                        let tl = match context.tiled_layers.get(&tl_id) {
                            Some(t) => t,
                            None => return Ok(Some(JavaValue::Int(-1))),
                        };
                        let img_w = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.width)
                            .unwrap_or(16);
                        let img_h = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.height)
                            .unwrap_or(16);
                        (img_w / tl.tile_width) * (img_h / tl.tile_height)
                    };

                    if static_idx < 0 || static_idx > num_static {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                    }

                    if let Some(tl) = context.tiled_layers.get_mut(&tl_id) {
                        tl.animated_tiles.push(static_idx);
                        let anim_id = -(tl.animated_tiles.len() as i32);
                        return Ok(Some(JavaValue::Int(anim_id)));
                    }
                    return Ok(Some(JavaValue::Int(-1)));
                }
                "setAnimatedTile" => {
                    let anim_idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let static_idx = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let (num_static, anim_count) = {
                        let tl = match context.tiled_layers.get(&tl_id) {
                            Some(t) => t,
                            None => return Ok(None),
                        };
                        let img_w = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.width)
                            .unwrap_or(16);
                        let img_h = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.height)
                            .unwrap_or(16);
                        (
                            (img_w / tl.tile_width) * (img_h / tl.tile_height),
                            tl.animated_tiles.len(),
                        )
                    };

                    if anim_idx >= 0 {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                    }
                    let slot = (-anim_idx - 1) as usize;
                    if slot >= anim_count || static_idx < 0 || static_idx > num_static {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                    }

                    if let Some(tl) = context.tiled_layers.get_mut(&tl_id) {
                        tl.animated_tiles[slot] = static_idx;
                    }
                    return Ok(None);
                }
                "getAnimatedTile" => {
                    let anim_idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if anim_idx >= 0 {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                    }
                    let slot = (-anim_idx - 1) as usize;
                    if let Some(tl) = context.tiled_layers.get(&tl_id) {
                        if slot >= tl.animated_tiles.len() {
                            let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                            return Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0));
                        }
                        return Ok(Some(JavaValue::Int(tl.animated_tiles[slot])));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "setStaticTileSet" => {
                    let img_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let tw = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let th = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let Some(img_obj_id) = img_id else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                    };
                    if tw <= 0 || th <= 0 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                    }
                    let new_num_static = if let Some(img) = context.images.get(&img_obj_id) {
                        if img.width % tw != 0 || img.height % th != 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                        }
                        (img.width / tw) * (img.height / th)
                    } else {
                        1
                    };

                    if let Some(tl) = context.tiled_layers.get_mut(&tl_id) {
                        let old_num_static = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|im| (im.width / tl.tile_width.max(1)) * (im.height / tl.tile_height.max(1)))
                            .unwrap_or(0);
                        tl.image_id = img_id;
                        tl.tile_width = tw;
                        tl.tile_height = th;
                        if new_num_static < old_num_static {
                            tl.cells.fill(0);
                            tl.animated_tiles.clear();
                        }
                        heap.set_field(tl_id, "tileWidth", JavaValue::Int(tw));
                        heap.set_field(tl_id, "tileHeight", JavaValue::Int(th));
                        heap.set_field(tl_id, "width", JavaValue::Int(tl.columns * tw));
                        heap.set_field(tl_id, "height", JavaValue::Int(tl.rows * th));
                        heap.set_field(tl_id, "image", JavaValue::Object(img_id));
                    }
                    return Ok(None);
                }
                "getColumns" => {
                    let cols = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.columns)
                        .unwrap_or_else(|| heap.get_field(tl_id, "columns").as_int().unwrap_or(0));
                    return Ok(Some(JavaValue::Int(cols)));
                }
                "getRows" => {
                    let rows = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.rows)
                        .unwrap_or_else(|| heap.get_field(tl_id, "rows").as_int().unwrap_or(0));
                    return Ok(Some(JavaValue::Int(rows)));
                }
                "getCellWidth" => {
                    let tw = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.tile_width)
                        .unwrap_or_else(|| heap.get_field(tl_id, "tileWidth").as_int().unwrap_or(16));
                    return Ok(Some(JavaValue::Int(tw)));
                }
                "getCellHeight" => {
                    let th = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.tile_height)
                        .unwrap_or_else(|| heap.get_field(tl_id, "tileHeight").as_int().unwrap_or(16));
                    return Ok(Some(JavaValue::Int(th)));
                }
                "getWidth" => {
                    let w = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.columns * tl.tile_width)
                        .unwrap_or_else(|| heap.get_field(tl_id, "width").as_int().unwrap_or(16));
                    return Ok(Some(JavaValue::Int(w)));
                }
                "getHeight" => {
                    let h = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.rows * tl.tile_height)
                        .unwrap_or_else(|| heap.get_field(tl_id, "height").as_int().unwrap_or(16));
                    return Ok(Some(JavaValue::Int(h)));
                }
                "getX" => {
                    let x = heap.get_field(tl_id, "x").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(x)));
                }
                "getY" => {
                    let y = heap.get_field(tl_id, "y").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(y)));
                }
                "setPosition" => {
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(tl_id, "x", JavaValue::Int(x));
                    heap.set_field(tl_id, "y", JavaValue::Int(y));
                    return Ok(None);
                }
                "move" => {
                    let dx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dy = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let x = heap.get_field(tl_id, "x").as_int().unwrap_or(0);
                    let y = heap.get_field(tl_id, "y").as_int().unwrap_or(0);
                    heap.set_field(tl_id, "x", JavaValue::Int(x + dx));
                    heap.set_field(tl_id, "y", JavaValue::Int(y + dy));
                    return Ok(None);
                }
                "setVisible" => {
                    let v = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    heap.set_field(tl_id, "visible", JavaValue::Int(v));
                    return Ok(None);
                }
                "isVisible" => {
                    let v = heap.get_field(tl_id, "visible").as_int().unwrap_or(1);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "paint" => {
                    let g_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let (Some(gid), Some(tl)) =
                        (g_id, context.tiled_layers.get(&tl_id).cloned())
                    {
                        let visible = heap.get_field(tl_id, "visible").as_int().unwrap_or(1) != 0;
                        if !visible {
                            return Ok(None);
                        }
                        let lx = heap.get_field(tl_id, "x").as_int().unwrap_or(0);
                        let ly = heap.get_field(tl_id, "y").as_int().unwrap_or(0);

                        if let Some(iid) = tl.image_id {
                            if let Some(img) = context.images.get(&iid).cloned() {
                                let tiles_per_row = (img.width / tl.tile_width).max(1);
                                if let Some(gc) = context.graphics_contexts.get(&gid) {
                                    let target = gc.target;
                                    let g_clone = gc.graphics.clone();

                                    with_graphics_target_mut(context, target, |target_pixels| {
                                        for r in 0..tl.rows {
                                            for c in 0..tl.columns {
                                                let cell_val =
                                                    tl.cells[(r * tl.columns + c) as usize];
                                                let static_idx = if cell_val < 0 {
                                                    let anim_slot =
                                                        (-cell_val - 1) as usize;
                                                    tl.animated_tiles
                                                        .get(anim_slot)
                                                        .copied()
                                                        .unwrap_or(0)
                                                } else {
                                                    cell_val
                                                };
                                                if static_idx <= 0 {
                                                    continue;
                                                }
                                                let src_col =
                                                    (static_idx - 1) % tiles_per_row;
                                                let src_row =
                                                    (static_idx - 1) / tiles_per_row;
                                                let src_x = src_col * tl.tile_width;
                                                let src_y = src_row * tl.tile_height;
                                                let dest_x = lx + c * tl.tile_width;
                                                let dest_y = ly + r * tl.tile_height;

                                                g_clone.draw_region(
                                                    target_pixels,
                                                    &img,
                                                    src_x,
                                                    src_y,
                                                    tl.tile_width,
                                                    tl.tile_height,
                                                    0,
                                                    dest_x,
                                                    dest_y,
                                                    0,
                                                );
                                            }
                                        }
                                    });
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 22. Graphics
        if cls == "javax/microedition/lcdui/Graphics" {
            let g_id = receiver.unwrap_or(ObjectId(0));
            context.get_or_create_graphics(g_id, GraphicsTarget::Display);
            let target = context
                .graphics_contexts
                .get(&g_id)
                .map(|gc| gc.target)
                .unwrap_or(GraphicsTarget::Display);

            match method_name {
                "setColor" => {
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        if args.len() == 1 {
                            let rgb = args[0].as_int().unwrap_or(0);
                            gc.graphics.set_color_rgb(rgb);
                        } else if args.len() >= 3 {
                            let r = args[0].as_int().unwrap_or(0) as u8;
                            let g = args[1].as_int().unwrap_or(0) as u8;
                            let b = args[2].as_int().unwrap_or(0) as u8;
                            gc.graphics.current_color = make_rgba(r, g, b, 255);
                        }
                    }
                    return Ok(None);
                }
                "getColor" => {
                    if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let (r, g, b, _) = unpack_rgba(gc.graphics.current_color);
                        let rgb = ((r as i32) << 16) | ((g as i32) << 8) | (b as i32);
                        return Ok(Some(JavaValue::Int(rgb)));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "getRedComponent" => {
                    let r = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| unpack_rgba(gc.graphics.current_color).0 as i32)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(r)));
                }
                "getGreenComponent" => {
                    let g = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| unpack_rgba(gc.graphics.current_color).1 as i32)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(g)));
                }
                "getBlueComponent" => {
                    let b = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| unpack_rgba(gc.graphics.current_color).2 as i32)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(b)));
                }
                "getDisplayColor" => {
                    let color = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(color & 0x00FF_FFFF)));
                }
                "setGrayScale" => {
                    let gray = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).clamp(0, 255) as u8;
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.current_color = make_rgba(gray, gray, gray, 255);
                    }
                    return Ok(None);
                }
                "getGrayScale" => {
                    let gray = if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let (r, g, b, _) = unpack_rgba(gc.graphics.current_color);
                        (0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32)).round() as i32
                    } else {
                        0
                    };
                    return Ok(Some(JavaValue::Int(gray.clamp(0, 255))));
                }
                "setStrokeStyle" => {
                    let style = args.first().and_then(|v| v.as_int().ok()).unwrap_or(-1);
                    if style != 0 && style != 1 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Err(format!(
                            "EXC:java/lang/IllegalArgumentException:{}",
                            exc.0
                        ));
                    }
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.stroke_style = style;
                    }
                    return Ok(None);
                }
                "getStrokeStyle" => {
                    let style = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.stroke_style)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(style)));
                }
                "translate" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.translate(x, y);
                    }
                    return Ok(None);
                }
                "getTranslateX" => {
                    let tx = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.trans_x)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(tx)));
                }
                "getTranslateY" => {
                    let ty = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.trans_y)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(ty)));
                }
                "setClip" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.set_clip(x, y, w, h);
                    }
                    return Ok(None);
                }
                "clipRect" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.clip_rect(x, y, w, h);
                    }
                    return Ok(None);
                }
                "getClipX" => {
                    let cx = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clip_x - gc.graphics.trans_x)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(cx)));
                }
                "getClipY" => {
                    let cy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clip_y - gc.graphics.trans_y)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(cy)));
                }
                "getClipWidth" => {
                    let cw = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clip_w)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(cw)));
                }
                "getClipHeight" => {
                    let ch = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clip_h)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(ch)));
                }
                "fillRect" => {
                    context.fill_rect_count = context.fill_rect_count.wrapping_add(1);
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let w = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let h = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let g_copy = gc.graphics.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.fill_rect(buf, x, y, w, h);
                        });
                    }
                    return Ok(None);
                }
                "drawRect" => {
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let w = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let h = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let g_copy = gc.graphics.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.draw_rect(buf, x, y, w, h);
                        });
                    }
                    return Ok(None);
                }
                "drawLine" => {
                    let x1 = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y1 = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let x2 = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y2 = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let g_copy = gc.graphics.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.draw_line(buf, x1, y1, x2, y2);
                        });
                    }
                    return Ok(None);
                }
                "drawImage" => {
                    context.draw_image_count = context.draw_image_count.wrapping_add(1);
                    let img_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let x = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let anchor = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(src_id) = img_id {
                        let src_img = if let Some(img) = context.images.get(&src_id) {
                            img.clone()
                        } else {
                            Image::new_immutable(1, 1, vec![0])
                        };
                        if let Some(gc) = context.graphics_contexts.get(&g_id) {
                            let g_copy = gc.graphics.clone();
                            with_graphics_target_mut(context, target, |buf| {
                                g_copy.draw_image(buf, &src_img, x, y, anchor);
                            });
                        }
                    }
                    return Ok(None);
                }
                "drawRegion" => {
                    context.draw_region_count = context.draw_region_count.wrapping_add(1);
                    let img_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let src_x = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let src_y = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let w = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let h = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let transform = args.get(5).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dst_x = args.get(6).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dst_y = args.get(7).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let anchor = args.get(8).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(src_id) = img_id {
                        let src_img = if let Some(img) = context.images.get(&src_id) {
                            img.clone()
                        } else {
                            Image::new_immutable(1, 1, vec![0])
                        };
                        if let Some(gc) = context.graphics_contexts.get(&g_id) {
                            let g_copy = gc.graphics.clone();
                            with_graphics_target_mut(context, target, |buf| {
                                g_copy.draw_region(
                                    buf, &src_img, src_x, src_y, w, h, transform, dst_x, dst_y,
                                    anchor,
                                );
                            });
                        }
                    }
                    return Ok(None);
                }
                "drawRGB" => {
                    let rgb_arr_id = args[0].as_object().ok().flatten();
                    let offset = args[1].as_int().unwrap_or(0);
                    let scanlength = args[2].as_int().unwrap_or(0);
                    let x = args[3].as_int().unwrap_or(0);
                    let y = args[4].as_int().unwrap_or(0);
                    let width = args[5].as_int().unwrap_or(0);
                    let height = args[6].as_int().unwrap_or(0);
                    let process_alpha = args[7].as_int().unwrap_or(0) != 0;

                    if let Some(aid) = rgb_arr_id {
                        if let Some(ObjectData::Array(ArrayData::Int(data))) =
                            heap.get(aid).cloned()
                        {
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                g_copy.draw_rgb_signed(
                                    buf,
                                    &data,
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    process_alpha,
                                );
                            });
                        }
                    }
                    return Ok(None);
                }
                "copyArea" => {
                    let sx = args[0].as_int().unwrap_or(0);
                    let sy = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    let dx = args[4].as_int().unwrap_or(0);
                    let dy = args[5].as_int().unwrap_or(0);
                    let anchor = args[6].as_int().unwrap_or(0);

                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        g_copy.copy_area(buf, sx, sy, w, h, dx, dy, anchor);
                    });
                    return Ok(None);
                }
                "drawString" => {
                    context.draw_string_count = context.draw_string_count.wrapping_add(1);
                    let str_id = args[0].as_object().ok().flatten();
                    let x = args[1].as_int().unwrap_or(0);
                    let y = args[2].as_int().unwrap_or(0);
                    let anchor = args[3].as_int().unwrap_or(0);

                    if let Some(sid) = str_id {
                        if let Some(s) = heap.get_string_utf8(sid) {
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                g_copy.draw_string(buf, &s, x, y, anchor);
                            });
                            if let Some(wb) = context.whitebox.as_mut() {
                                wb.record_text(
                                    s,
                                    x + g_copy.trans_x,
                                    y + g_copy.trans_y,
                                    anchor,
                                    graphics_target_name(target),
                                );
                            }
                        }
                    }
                    return Ok(None);
                }
                "drawSubstring" => {
                    context.draw_string_count = context.draw_string_count.wrapping_add(1);
                    let str_id = args[0].as_object().ok().flatten();
                    let offset = args[1].as_int().unwrap_or(0) as usize;
                    let len = args[2].as_int().unwrap_or(0) as usize;
                    let x = args[3].as_int().unwrap_or(0);
                    let y = args[4].as_int().unwrap_or(0);
                    let anchor = args[5].as_int().unwrap_or(0);

                    if let Some(sid) = str_id {
                        if let Some(s) = heap.get_string_utf8(sid) {
                            let sub: String = s.chars().skip(offset).take(len).collect();
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                g_copy.draw_string(buf, &sub, x, y, anchor);
                            });
                            if let Some(wb) = context.whitebox.as_mut() {
                                wb.record_text(
                                    sub,
                                    x + g_copy.trans_x,
                                    y + g_copy.trans_y,
                                    anchor,
                                    graphics_target_name(target),
                                );
                            }
                        }
                    }
                    return Ok(None);
                }
                "drawChar" => {
                    context.draw_string_count = context.draw_string_count.wrapping_add(1);
                    let ch = args[0].as_int().unwrap_or(0) as u32;
                    let x = args[1].as_int().unwrap_or(0);
                    let y = args[2].as_int().unwrap_or(0);
                    let anchor = args[3].as_int().unwrap_or(0);

                    if let Some(c) = char::from_u32(ch) {
                        let g_copy = context
                            .graphics_contexts
                            .get(&g_id)
                            .map(|gc| gc.graphics.clone())
                            .unwrap_or_else(|| context.graphics.clone());
                        let s = c.to_string();
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.draw_string(buf, &s, x, y, anchor);
                        });
                        if let Some(wb) = context.whitebox.as_mut() {
                            wb.record_text(
                                s,
                                x + g_copy.trans_x,
                                y + g_copy.trans_y,
                                anchor,
                                graphics_target_name(target),
                            );
                        }
                    }
                    return Ok(None);
                }
                "drawChars" => {
                    context.draw_string_count = context.draw_string_count.wrapping_add(1);
                    let data_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let offset = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let x = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let anchor = args.get(5).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(did) = data_id {
                        if let Some(ObjectData::Array(ArrayData::Char(chars))) = heap.get(did) {
                            if offset < chars.len() {
                                let slice_len = len.min(chars.len() - offset);
                                let s = String::from_utf16_lossy(&chars[offset..offset + slice_len]);
                                let g_copy = context
                                    .graphics_contexts
                                    .get(&g_id)
                                    .map(|gc| gc.graphics.clone())
                                    .unwrap_or_else(|| context.graphics.clone());
                                with_graphics_target_mut(context, target, |buf| {
                                    g_copy.draw_string(buf, &s, x, y, anchor);
                                });
                                if let Some(wb) = context.whitebox.as_mut() {
                                    wb.record_text(
                                        s,
                                        x + g_copy.trans_x,
                                        y + g_copy.trans_y,
                                        anchor,
                                        graphics_target_name(target),
                                    );
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                "getFont" => {
                    let font_spec = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.font)
                        .unwrap_or_default();
                    let font_id = heap.alloc_instance("javax/microedition/lcdui/Font");
                    heap.set_field(font_id, "face", JavaValue::Int(font_spec.face));
                    heap.set_field(font_id, "style", JavaValue::Int(font_spec.style));
                    heap.set_field(font_id, "size", JavaValue::Int(font_spec.size));
                    return Ok(Some(JavaValue::Object(Some(font_id))));
                }
                "setFont" => {
                    if let Some(font_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let face = heap.get_field(font_id, "face").as_int().unwrap_or(0);
                        let style = heap.get_field(font_id, "style").as_int().unwrap_or(0);
                        let size = heap.get_field(font_id, "size").as_int().unwrap_or(0);
                        if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                            gc.graphics.font = FontSpec::new(face, style, size);
                        }
                    }
                    return Ok(None);
                }
                "fillRoundRect" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    let arc_w = args[4].as_int().unwrap_or(0);
                    let arc_h = args[5].as_int().unwrap_or(0);
                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        g_copy.fill_round_rect(buf, x, y, w, h, arc_w, arc_h);
                    });
                    return Ok(None);
                }
                "drawRoundRect" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    let arc_w = args[4].as_int().unwrap_or(0);
                    let arc_h = args[5].as_int().unwrap_or(0);
                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        g_copy.draw_round_rect(buf, x, y, w, h, arc_w, arc_h);
                    });
                    return Ok(None);
                }
                "fillTriangle" => {
                    let x1 = args[0].as_int().unwrap_or(0);
                    let y1 = args[1].as_int().unwrap_or(0);
                    let x2 = args[2].as_int().unwrap_or(0);
                    let y2 = args[3].as_int().unwrap_or(0);
                    let x3 = args[4].as_int().unwrap_or(0);
                    let y3 = args[5].as_int().unwrap_or(0);

                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        g_copy.fill_triangle(buf, x1, y1, x2, y2, x3, y3);
                    });
                    return Ok(None);
                }
                "drawTriangle" => {
                    let x1 = args[0].as_int().unwrap_or(0);
                    let y1 = args[1].as_int().unwrap_or(0);
                    let x2 = args[2].as_int().unwrap_or(0);
                    let y2 = args[3].as_int().unwrap_or(0);
                    let x3 = args[4].as_int().unwrap_or(0);
                    let y3 = args[5].as_int().unwrap_or(0);

                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        g_copy.draw_triangle(buf, x1, y1, x2, y2, x3, y3);
                    });
                    return Ok(None);
                }
                "fillArc" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    let start_angle = args[4].as_int().unwrap_or(0);
                    let arc_angle = args[5].as_int().unwrap_or(0);
                    if w > 0 && h > 0 {
                        let g_copy = context
                            .graphics_contexts
                            .get(&g_id)
                            .map(|gc| gc.graphics.clone())
                            .unwrap_or_else(|| context.graphics.clone());
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.fill_arc(buf, x, y, w, h, start_angle, arc_angle);
                        });
                    }
                    return Ok(None);
                }
                "drawArc" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    let start_angle = args[4].as_int().unwrap_or(0);
                    let arc_angle = args[5].as_int().unwrap_or(0);
                    if w > 0 && h > 0 {
                        let g_copy = context
                            .graphics_contexts
                            .get(&g_id)
                            .map(|gc| gc.graphics.clone())
                            .unwrap_or_else(|| context.graphics.clone());
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.draw_arc(buf, x, y, w, h, start_angle, arc_angle);
                        });
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 23. Nokia DirectUtils & DirectGraphics
        if cls == "com/nokia/mid/ui/DirectUtils" {
            match method_name {
                "getDirectGraphics" => {
                    let g_id = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .unwrap_or(ObjectId(0));
                    let dg_id = heap.alloc_instance("com/nokia/mid/ui/DirectGraphics");
                    context.dg_to_graphics.insert(dg_id, g_id);
                    return Ok(Some(JavaValue::Object(Some(dg_id))));
                }
                "createImage" => {
                    if descriptor.starts_with("([BII)")
                        || (args.len() == 3
                            && matches!(args[0].as_object(), Ok(Some(_))))
                    {
                        let byte_arr_id = args[0].as_object().ok().flatten();
                        let offset = args[1].as_int().unwrap_or(0);
                        let len = args[2].as_int().unwrap_or(0);

                        if offset < 0 || len < 0 {
                            let exc =
                                heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                            return Err(format!(
                                "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                exc.0
                            ));
                        }
                        let (off_u, len_u) = (offset as usize, len as usize);

                        if let Some(id) = byte_arr_id {
                            if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(id) {
                                if off_u + len_u > b.len() {
                                    let exc = heap
                                        .alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                    return Err(format!(
                                        "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                        exc.0
                                    ));
                                }
                                let raw_slice: Vec<u8> =
                                    b[off_u..off_u + len_u].iter().map(|&x| x as u8).collect();
                                if let Ok(img) = Image::from_bytes(&raw_slice) {
                                    let img_id =
                                        heap.alloc_instance("javax/microedition/lcdui/Image");
                                    context.images.insert(img_id, img);
                                    return Ok(Some(JavaValue::Object(Some(img_id))));
                                }
                            }
                        }
                        return Ok(Some(JavaValue::NULL));
                    } else if descriptor.starts_with("(III)")
                        || (args.len() == 3 && args[0].as_int().is_ok())
                    {
                        let w = args[0].as_int().unwrap_or(0);
                        let h = args[1].as_int().unwrap_or(0);
                        let argb = args[2].as_int().unwrap_or(0) as u32;

                        if w <= 0 || h <= 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            ));
                        }

                        let img = Image::new_mutable_with_color(w, h, argb);
                        let id = heap.alloc_instance("javax/microedition/lcdui/Image");
                        context.images.insert(id, img);
                        return Ok(Some(JavaValue::Object(Some(id))));
                    } else if args.len() == 2 {
                        let w = args[0].as_int().unwrap_or(0);
                        let h = args[1].as_int().unwrap_or(0);

                        if w <= 0 || h <= 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            ));
                        }

                        let img = Image::new_mutable(w, h);
                        let id = heap.alloc_instance("javax/microedition/lcdui/Image");
                        context.images.insert(id, img);
                        return Ok(Some(JavaValue::Object(Some(id))));
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                _ => {}
            }
        }

        if cls == "com/nokia/mid/ui/DirectGraphics"
            || cls.ends_with("/DirectGraphics")
            || cls.ends_with("/DirectGraphicsImpl")
            || class_loader.is_instance_of(&cls, "com/nokia/mid/ui/DirectGraphics")
        {
            if method_name == "getNativePixelFormat" {
                return Ok(Some(JavaValue::Int(4444))); // DirectGraphics::TYPE_USHORT_4444_ARGB
            }

            let dg_id = receiver.unwrap_or(ObjectId(0));
            let g_id = context
                .dg_to_graphics
                .get(&dg_id)
                .copied()
                .unwrap_or(ObjectId(0));
            context.get_or_create_graphics(g_id, GraphicsTarget::Display);
            let target = context
                .graphics_contexts
                .get(&g_id)
                .map(|gc| gc.target)
                .unwrap_or(GraphicsTarget::Display);

            match method_name {
                "setARGBColor" => {
                    let argb = args[0].as_int().unwrap_or(0);
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.set_color_argb(argb);
                    }
                    return Ok(None);
                }
                "drawPixels" => {
                    context.draw_pixels_count = context.draw_pixels_count.wrapping_add(1);
                    // drawPixels(int[] or short[], boolean transparency, int offset, int scanlength, int x, int y, int width, int height, int manipulation, int format)
                    let arr_id = match args[0].as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };
                    let transparency = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                    let offset = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let scanlength = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let x = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(5).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let width = args.get(6).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let height = args.get(7).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let manipulation = args.get(8).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let format = args.get(9).and_then(|v| v.as_int().ok()).unwrap_or(1);

                    if offset < 0 {
                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                        return Err(format!(
                            "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                            exc.0
                        ));
                    }
                    if width <= 0 || height <= 0 {
                        return Ok(None);
                    }
                    let rot = manipulation & 0x1FFF;
                    let allowed_rot = rot == 0 || rot == 90 || rot == 180 || rot == 270;
                    let flags = manipulation & !0x1FFF;
                    let allowed_flags = (flags & !(0x2000 | 0x4000)) == 0;
                    if !allowed_rot || !allowed_flags {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Err(format!(
                            "EXC:java/lang/IllegalArgumentException:{}",
                            exc.0
                        ));
                    }

                    let arr_obj = heap.get(arr_id).cloned();
                    match arr_obj {
                        Some(ObjectData::Array(ArrayData::Int(ref i_vec))) => {
                            let norm_format = match format {
                                DirectGraphics::TYPE_INT_8888_ARGB | 1 => {
                                    DirectGraphics::TYPE_INT_8888_ARGB
                                }
                                DirectGraphics::TYPE_INT_888_RGB | 6 => {
                                    DirectGraphics::TYPE_INT_888_RGB
                                }
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    ));
                                }
                            };
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                DirectGraphics::draw_pixels_int(
                                    &g_copy,
                                    buf,
                                    i_vec,
                                    transparency,
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    manipulation,
                                    norm_format,
                                );
                            });
                        }
                        Some(ObjectData::Array(ArrayData::Short(ref s_vec))) => {
                            let norm_format = match format {
                                DirectGraphics::TYPE_USHORT_4444_ARGB | 2 => {
                                    DirectGraphics::TYPE_USHORT_4444_ARGB
                                }
                                DirectGraphics::TYPE_USHORT_565_RGB | 3 => {
                                    DirectGraphics::TYPE_USHORT_565_RGB
                                }
                                DirectGraphics::TYPE_USHORT_444_RGB | 4 => {
                                    DirectGraphics::TYPE_USHORT_444_RGB
                                }
                                DirectGraphics::TYPE_USHORT_1555_ARGB | 5 => {
                                    DirectGraphics::TYPE_USHORT_1555_ARGB
                                }
                                DirectGraphics::TYPE_USHORT_555_RGB => {
                                    DirectGraphics::TYPE_USHORT_555_RGB
                                }
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    ));
                                }
                            };
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                DirectGraphics::draw_pixels_short(
                                    &g_copy,
                                    buf,
                                    s_vec,
                                    transparency,
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    manipulation,
                                    norm_format,
                                );
                            });
                        }
                        Some(ObjectData::Array(ArrayData::Byte(ref b_vec))) => {
                            match format {
                                DirectGraphics::TYPE_BYTE_1_GRAY
                                | DirectGraphics::TYPE_BYTE_1_GRAY_VERTICAL
                                | DirectGraphics::TYPE_BYTE_2_GRAY
                                | DirectGraphics::TYPE_BYTE_4_GRAY
                                | DirectGraphics::TYPE_BYTE_8_GRAY
                                | DirectGraphics::TYPE_BYTE_332_RGB => {}
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    ));
                                }
                            }
                            let norm_format = format;
                            let mask_vec = match args[1].as_object().ok().flatten() {
                                Some(mask_id) => {
                                    if let Some(ObjectData::Array(ArrayData::Byte(ref m))) =
                                        heap.get(mask_id)
                                    {
                                        Some(m.clone())
                                    } else {
                                        None
                                    }
                                }
                                None => None,
                            };
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                DirectGraphics::draw_pixels_byte(
                                    &g_copy,
                                    buf,
                                    b_vec,
                                    mask_vec.as_deref(),
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    manipulation,
                                    norm_format,
                                );
                            });
                        }
                        _ => {}
                    }
                    return Ok(None);
                }
                "getPixels" => {
                    let arr_id = match args[0].as_object().ok().flatten() {
                        Some(id) => id,
                        None => return Ok(None),
                    };
                    let offset = args[1].as_int().unwrap_or(0);
                    let scanlength = args[2].as_int().unwrap_or(0);
                    let x = args[3].as_int().unwrap_or(0);
                    let y = args[4].as_int().unwrap_or(0);
                    let width = args[5].as_int().unwrap_or(0);
                    let height = args[6].as_int().unwrap_or(0);
                    let format = args[7].as_int().unwrap_or(1);

                    if offset < 0 {
                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                        return Err(format!(
                            "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                            exc.0
                        ));
                    }
                    if width <= 0 || height <= 0 {
                        return Ok(None);
                    }

                    let g_copy = match context.graphics_contexts.get(&g_id) {
                        Some(gc) => gc.graphics.clone(),
                        None => return Ok(None),
                    };

                    match heap.get_mut(arr_id) {
                        Some(ObjectData::Array(ArrayData::Int(ref mut i_vec))) => {
                            let norm_format = match format {
                                DirectGraphics::TYPE_INT_8888_ARGB | 1 => {
                                    DirectGraphics::TYPE_INT_8888_ARGB
                                }
                                DirectGraphics::TYPE_INT_888_RGB | 6 => {
                                    DirectGraphics::TYPE_INT_888_RGB
                                }
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    ));
                                }
                            };
                            let req_len = ((offset + (height - 1) * scanlength + width).max(0)) as usize;
                            if i_vec.len() < req_len {
                                i_vec.resize(req_len, 0);
                            }
                            with_graphics_target_ref(context, target, |buf| {
                                DirectGraphics::get_pixels_int(
                                    &g_copy,
                                    buf,
                                    i_vec,
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    norm_format,
                                );
                            });
                        }
                        Some(ObjectData::Array(ArrayData::Short(ref mut s_vec))) => {
                            let norm_format = match format {
                                DirectGraphics::TYPE_USHORT_4444_ARGB | 2 => {
                                    DirectGraphics::TYPE_USHORT_4444_ARGB
                                }
                                DirectGraphics::TYPE_USHORT_565_RGB | 3 => {
                                    DirectGraphics::TYPE_USHORT_565_RGB
                                }
                                DirectGraphics::TYPE_USHORT_444_RGB | 4 => {
                                    DirectGraphics::TYPE_USHORT_444_RGB
                                }
                                DirectGraphics::TYPE_USHORT_1555_ARGB | 5 => {
                                    DirectGraphics::TYPE_USHORT_1555_ARGB
                                }
                                DirectGraphics::TYPE_USHORT_555_RGB => {
                                    DirectGraphics::TYPE_USHORT_555_RGB
                                }
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    ));
                                }
                            };
                            let req_len = ((offset + (height - 1) * scanlength + width).max(0)) as usize;
                            if s_vec.len() < req_len {
                                s_vec.resize(req_len, 0);
                            }
                            with_graphics_target_ref(context, target, |buf| {
                                DirectGraphics::get_pixels_short(
                                    &g_copy,
                                    buf,
                                    s_vec,
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    norm_format,
                                );
                            });
                        }
                        Some(ObjectData::Array(ArrayData::Byte(ref mut b_vec))) => {
                            match format {
                                DirectGraphics::TYPE_BYTE_1_GRAY
                                | DirectGraphics::TYPE_BYTE_1_GRAY_VERTICAL
                                | DirectGraphics::TYPE_BYTE_2_GRAY
                                | DirectGraphics::TYPE_BYTE_4_GRAY
                                | DirectGraphics::TYPE_BYTE_8_GRAY
                                | DirectGraphics::TYPE_BYTE_332_RGB => {}
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    ));
                                }
                            }
                            let norm_format = format;
                            with_graphics_target_ref(context, target, |buf| {
                                DirectGraphics::get_pixels_byte(
                                    &g_copy, buf, b_vec, offset, scanlength, x, y, width,
                                    height, norm_format,
                                );
                            });
                        }
                        _ => {}
                    }
                    return Ok(None);
                }
                "drawImage" => {
                    let img_id = match args[0].as_object().ok().flatten() {
                        Some(id) => id,
                        None => return Ok(None),
                    };
                    let x = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let anchor = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let manipulation = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let rot = manipulation & 0x1FFF;
                    let allowed_rot = rot == 0 || rot == 90 || rot == 180 || rot == 270;
                    let flags = manipulation & !0x1FFF;
                    let allowed_flags = (flags & !(0x2000 | 0x4000)) == 0;
                    if !allowed_rot || !allowed_flags {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                    }

                    let src_img = if let Some(img) = context.images.get(&img_id) {
                        img.clone()
                    } else {
                        Image::new_immutable(1, 1, vec![0])
                    };
                    if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let g_copy = gc.graphics.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            DirectGraphics::draw_image(
                                &g_copy,
                                buf,
                                &src_img,
                                x,
                                y,
                                anchor,
                                manipulation,
                            );
                        });
                    }
                    return Ok(None);
                }
                "fillPolygon" => {
                    let x_arr_id = match args[0].as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };
                    let x_off = args[1].as_int().unwrap_or(0);
                    let y_arr_id = match args[2].as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };
                    let y_off = args[3].as_int().unwrap_or(0);
                    let n_pts = args[4].as_int().unwrap_or(0);
                    let argb = args[5].as_int().unwrap_or(0);

                    if n_pts < 0 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                    }
                    if x_off < 0 || y_off < 0 {
                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                        return Err(format!(
                            "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                            exc.0
                        ));
                    }
                    let x_pts: Vec<i32> = match heap.get(x_arr_id).and_then(|o| o.as_array()) {
                        Some(ArrayData::Int(v)) => {
                            let end = x_off as usize + n_pts as usize;
                            if end > v.len() {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                ));
                            }
                            v[x_off as usize..end].to_vec()
                        }
                        _ => {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            ));
                        }
                    };
                    let y_pts: Vec<i32> = match heap.get(y_arr_id).and_then(|o| o.as_array()) {
                        Some(ArrayData::Int(v)) => {
                            let end = y_off as usize + n_pts as usize;
                            if end > v.len() {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                ));
                            }
                            v[y_off as usize..end].to_vec()
                        }
                        _ => {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            ));
                        }
                    };

                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        DirectGraphics::fill_polygon(
                            &g_copy,
                            buf,
                            &x_pts,
                            &y_pts,
                            n_pts as usize,
                            argb,
                        );
                    });
                    return Ok(None);
                }
                "drawPolygon" => {
                    let x_arr_id = match args[0].as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };
                    let x_off = args[1].as_int().unwrap_or(0);
                    let y_arr_id = match args[2].as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                        }
                    };
                    let y_off = args[3].as_int().unwrap_or(0);
                    let n_pts = args[4].as_int().unwrap_or(0);
                    let argb = args[5].as_int().unwrap_or(0);

                    if n_pts < 0 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                    }
                    if x_off < 0 || y_off < 0 {
                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                        return Err(format!(
                            "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                            exc.0
                        ));
                    }
                    let x_pts: Vec<i32> = match heap.get(x_arr_id).and_then(|o| o.as_array()) {
                        Some(ArrayData::Int(v)) => {
                            let end = x_off as usize + n_pts as usize;
                            if end > v.len() {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                ));
                            }
                            v[x_off as usize..end].to_vec()
                        }
                        _ => {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            ));
                        }
                    };
                    let y_pts: Vec<i32> = match heap.get(y_arr_id).and_then(|o| o.as_array()) {
                        Some(ArrayData::Int(v)) => {
                            let end = y_off as usize + n_pts as usize;
                            if end > v.len() {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                ));
                            }
                            v[y_off as usize..end].to_vec()
                        }
                        _ => {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            ));
                        }
                    };

                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        DirectGraphics::draw_polygon(
                            &g_copy,
                            buf,
                            &x_pts,
                            &y_pts,
                            n_pts as usize,
                            argb,
                        );
                    });
                    return Ok(None);
                }
                "fillTriangle" | "drawTriangle" => {
                    let x1 = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y1 = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let x2 = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y2 = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let x3 = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y3 = args.get(5).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let argb = args.get(6).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let xs = [x1, x2, x3];
                    let ys = [y1, y2, y3];
                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        if method_name == "fillTriangle" {
                            DirectGraphics::fill_polygon(&g_copy, buf, &xs, &ys, 3, argb);
                        } else {
                            DirectGraphics::draw_polygon(&g_copy, buf, &xs, &ys, 3, argb);
                        }
                    });
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 24. Nokia DeviceControl
        if cls == "com/nokia/mid/ui/DeviceControl" {
            match method_name {
                "startVibra" => {
                    context.vibration_active = true;
                    return Ok(None);
                }
                "stopVibra" => {
                    context.vibration_active = false;
                    return Ok(None);
                }
                "setLights" => {
                    let lvl = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(100);
                    context.lights_level = lvl;
                    return Ok(None);
                }
                "flashLights" => return Ok(None),
                _ => {}
            }
        }

        // Nokia Sound
        if cls == "com/nokia/mid/sound/Sound"
            || class_loader.is_instance_of(&cls, "com/nokia/mid/sound/Sound")
        {
            match method_name {
                "<init>" | "init" => {
                    context.audio_api_invoked = true;
                    if let Some(r) = receiver {
                        if !args.is_empty() {
                            if let Some(arr_id) = args[0].as_object().ok().flatten() {
                                if let Some(ObjectData::Array(ArrayData::Byte(ref b))) =
                                    heap.get(arr_id)
                                {
                                    let bytes: Vec<u8> = b.iter().map(|&x| x as u8).collect();
                                    let fmt_type = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                                    let content_type = if fmt_type == 1
                                        || (bytes.len() >= 3
                                            && bytes[0] == 0x02
                                            && bytes[1] == 0x4A
                                            && bytes[2] == 0x3A)
                                    {
                                        "audio/x-nokia-ott"
                                    } else if bytes.starts_with(b"MThd")
                                        || (bytes.len() >= 12
                                            && &bytes[0..4] == b"RIFF"
                                            && &bytes[8..12] == b"RMID")
                                    {
                                        "audio/midi"
                                    } else if bytes.starts_with(b"RIFF") {
                                        "audio/wav"
                                    } else if bytes.starts_with(b".snd") {
                                        "audio/basic"
                                    } else if bytes.starts_with(b"MMMD") {
                                        "audio/x-smaf"
                                    } else {
                                        "audio/midi"
                                    };
                                    let (_, player) = context.alloc_player(content_type, bytes);
                                    context.players.insert(r, player);
                                }
                            } else if let Ok(freq) = args[0].as_int() {
                                let dur = args
                                    .get(1)
                                    .and_then(|v| v.as_long().ok().or_else(|| v.as_int().ok().map(|i| i as i64)))
                                    .unwrap_or(200) as i32;
                                context.players.remove(&r);
                                heap.set_field(r, "freq", JavaValue::Int(freq));
                                heap.set_field(r, "duration", JavaValue::Int(dur));
                            }
                        }
                    }
                    return Ok(None);
                }
                "play" => {
                    context.audio_api_invoked = true;
                    let loop_count = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            let loops = if loop_count <= 0 { -1 } else { loop_count };
                            player.set_loop_count(loops);
                            player.start(&mut context.audio);
                        } else {
                            let freq = heap.get_field(r, "freq").as_int().unwrap_or(0);
                            let dur = heap.get_field(r, "duration").as_int().unwrap_or(0);
                            if freq > 0 && dur > 0 {
                                let note =
                                    (69.0 + 12.0 * ((freq as f32) / 440.0).log2()).round() as i32;
                                context.audio.synthesize_tone(note.clamp(0, 127), dur, 80);
                            }
                        }
                    }
                    return Ok(None);
                }
                "stop" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.stop();
                        }
                    }
                    return Ok(None);
                }
                "resume" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.start(&mut context.audio);
                        }
                    }
                    return Ok(None);
                }
                "getState" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get(&r) {
                            if player.state == crate::media::manager::STATE_STARTED {
                                return Ok(Some(JavaValue::Int(0))); // SOUND_PLAYING
                            }
                        }
                    }
                    return Ok(Some(JavaValue::Int(1))); // SOUND_STOPPED
                }
                "setGain" => {
                    let gain = args.first().and_then(|v| v.as_int().ok()).unwrap_or(255).clamp(0, 255);
                    let scaled_vol = (gain * 100) / 255;
                    if let Some(r) = receiver {
                        heap.set_field(r, "gain", JavaValue::Int(gain));
                        if let Some(player) = context.players.get_mut(&r) {
                            player.set_volume(scaled_vol);
                        }
                    }
                    return Ok(None);
                }
                "getGain" => {
                    let gain = receiver
                        .map(|r| heap.get_field(r, "gain").as_int().unwrap_or(100))
                        .unwrap_or(100);
                    return Ok(Some(JavaValue::Int(gain)));
                }
                "release" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.close();
                        }
                    }
                    return Ok(None);
                }
                "getConcurrentSoundCount" => return Ok(Some(JavaValue::Int(1))),
                "setSoundListener" => {
                    if let (Some(r), Some(listener)) = (receiver, args.first()) {
                        heap.set_field(r, "soundListener", *listener);
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "com/samsung/util/AudioClip" {
            match method_name {
                "<init>" => {
                    context.audio_api_invoked = true;
                    if let Some(r) = receiver {
                        let clip_type = args.first().and_then(|v| v.as_int().ok()).unwrap_or(3);
                        let mut bytes = Vec::new();
                        if let Some(arg1_id) = args.get(1).and_then(|v| v.as_object().ok()).flatten()
                        {
                            if let Some(filename) = heap.get_string_utf8(arg1_id) {
                                if let Some(ref jar) = context.jar {
                                    let norm = Self::normalize_jar_resource_path(
                                        filename.trim_start_matches('/'),
                                    );
                                    if let Some(data) = jar.get_entry(&norm) {
                                        bytes = data.to_vec();
                                    }
                                }
                            } else if let Some(ObjectData::Array(ArrayData::Byte(b))) =
                                heap.get(arg1_id)
                            {
                                let off = args
                                    .get(2)
                                    .and_then(|v| v.as_int().ok())
                                    .unwrap_or(0)
                                    .max(0) as usize;
                                let len = args
                                    .get(3)
                                    .and_then(|v| v.as_int().ok())
                                    .unwrap_or(b.len() as i32)
                                    .max(0) as usize;
                                let start = off.min(b.len());
                                let end = start.saturating_add(len).min(b.len());
                                bytes = b[start..end].iter().map(|&x| x as u8).collect();
                            }
                        }
                        let content_type = if bytes.starts_with(b"MThd") {
                            "audio/midi"
                        } else if bytes.starts_with(b"RIFF") {
                            "audio/wav"
                        } else if clip_type == 2 {
                            "audio/mpeg"
                        } else {
                            "audio/midi"
                        };
                        let (_, player) = context.alloc_player(content_type, bytes);
                        context.players.insert(r, player);
                    }
                    return Ok(None);
                }
                "play" => {
                    context.audio_api_invoked = true;
                    let lp = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    let vol = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(5);
                    let scaled_vol = if vol <= 5 {
                        (vol * 20).clamp(0, 100)
                    } else {
                        vol.clamp(0, 100)
                    };
                    if let Some(r) = receiver {
                        let audio = &mut context.audio;
                        if let Some(player) = context.players.get_mut(&r) {
                            player.set_loop_count(if lp == 0 { -1 } else { lp });
                            player.set_volume(scaled_vol);
                            player.start(audio);
                        }
                    }
                    return Ok(None);
                }
                "stop" | "pause" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.stop();
                        }
                    }
                    return Ok(None);
                }
                "resume" => {
                    if let Some(r) = receiver {
                        let audio = &mut context.audio;
                        if let Some(player) = context.players.get_mut(&r) {
                            player.start(audio);
                        }
                    }
                    return Ok(None);
                }
                "isSupported" => return Ok(Some(JavaValue::Int(1))),
                _ => {}
            }
        }

        if cls == "com/samsung/util/LCDLight" {
            match method_name {
                "isSupported" => return Ok(Some(JavaValue::Int(1))),
                "on" | "off" => return Ok(None),
                _ => {}
            }
        }

        if cls == "com/samsung/util/Vibration" {
            match method_name {
                "<init>" | "start" | "stop" => return Ok(None),
                "isSupported" => return Ok(Some(JavaValue::Int(1))),
                _ => {}
            }
        }

        if cls.starts_with("com/nokia/mid/m3d/") {
            match method_name {
                "createInstance" => {
                    let m_id = heap.alloc_instance("com/nokia/mid/m3d/M3D");
                    return Ok(Some(JavaValue::Object(Some(m_id))));
                }
                "<init>" | "setupCamera" | "setTexture" | "render" | "bindTarget"
                | "releaseTarget" | "clear" => return Ok(None),
                _ => {}
            }
        }

        if cls == "com/nokia/mid/ui/orientation/Orientation" {
            match method_name {
                "setAppOrientation" => return Ok(None),
                "getAppOrientation" => return Ok(Some(JavaValue::Int(0))),
                _ => {}
            }
        }

        if cls == "com/sprintpcs/util/Muglet" && method_name == "getMuglet" {
            let m_id = heap.alloc_instance("com/sprintpcs/util/Muglet");
            return Ok(Some(JavaValue::Object(Some(m_id))));
        }

        if cls == "com/siemens/mp/media/Manager" {
            match method_name {
                "createPlayer" => {
                    let p_id = heap.alloc_instance("com/siemens/mp/media/Player");
                    return Ok(Some(JavaValue::Object(Some(p_id))));
                }
                "getSupportedContentTypes" | "getSupportedProtocols" => {
                    let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
                    return Ok(Some(JavaValue::Object(Some(arr))));
                }
                "playTone" => return Ok(None),
                _ => {}
            }
        }

        if cls == "com/siemens/mp/media/Player" {
            match method_name {
                "realize" | "prefetch" | "start" | "stop" | "deallocate" | "close"
                | "setLoopCount" | "addPlayerListener" | "removePlayerListener" => {
                    return Ok(None);
                }
                "getState" => return Ok(Some(JavaValue::Int(300))),
                "getDuration" | "getMediaTime" | "setMediaTime" => {
                    return Ok(Some(JavaValue::Long(0)));
                }
                "getControl" => return Ok(Some(JavaValue::NULL)),
                "getControls" => {
                    let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
                    return Ok(Some(JavaValue::Object(Some(arr))));
                }
                _ => {}
            }
        }

        if cls == "mmpp/media/MediaPlayer" {
            match method_name {
                "<init>" | "setMediaLocation" | "start" | "stop" | "pause" | "resume"
                | "close" | "setLoopCount" | "setVolume" => {
                    context.audio_api_invoked = true;
                    return Ok(None);
                }
                "getState" => return Ok(Some(JavaValue::Int(0))),
                _ => {}
            }
        }

        // 25. MMAPI (Media)
        if cls == "javax/microedition/media/Manager" {
            match method_name {
                "createPlayer" => {
                    context.audio_api_invoked = true;
                    let mut media_bytes = Vec::new();
                    let mut content_type = "audio/midi".to_string();

                    if !args.is_empty() {
                        if let Some(arg0_id) = args[0].as_object().ok().flatten() {
                            if let Some(s) = heap.get_string_utf8(arg0_id) {
                                // Manager.createPlayer(String locator)
                                content_type = s.clone();
                                if let Some(ref jar) = context.jar {
                                    let stripped = s
                                        .trim_start_matches("resource:")
                                        .trim_start_matches("jar:")
                                        .trim_start_matches("file://")
                                        .trim_start_matches('/');
                                    let norm = Self::normalize_jar_resource_path(stripped);
                                    if let Some(entry_data) = jar.get_entry(&norm) {
                                        media_bytes = entry_data.to_vec();
                                    }
                                }
                            } else {
                                // Manager.createPlayer(InputStream stream, String type)
                                let mut cur_stream = arg0_id;
                                for _ in 0..10 {
                                    if let Some(buf_id) =
                                        heap.get_field(cur_stream, "buf").as_object().ok().flatten()
                                    {
                                        if let Some(ObjectData::Array(ArrayData::Byte(ref b))) =
                                            heap.get(buf_id)
                                        {
                                            let pos = heap
                                                .get_field(cur_stream, "pos")
                                                .as_int()
                                                .unwrap_or(0)
                                                .max(0) as usize;
                                            let count = heap
                                                .get_field(cur_stream, "count")
                                                .as_int()
                                                .unwrap_or(b.len() as i32)
                                                .max(0) as usize;
                                            let end = count.min(b.len());
                                            if pos < end {
                                                media_bytes =
                                                    b[pos..end].iter().map(|&x| x as u8).collect();
                                            } else if !b.is_empty() {
                                                media_bytes =
                                                    b.iter().map(|&x| x as u8).collect();
                                            }
                                            break;
                                        }
                                    }
                                    if let Some(inner) =
                                        heap.get_field(cur_stream, "in").as_object().ok().flatten()
                                    {
                                        cur_stream = inner;
                                    } else {
                                        break;
                                    }
                                }
                            }
                        }
                    }

                    if args.len() >= 2 {
                        if let Some(type_id) = args[1].as_object().ok().flatten() {
                            if let Some(t) = heap.get_string_utf8(type_id) {
                                content_type = t;
                            }
                        }
                    }

                    // Auto-detect format from magic bytes if available
                    if media_bytes.len() >= 12
                        && &media_bytes[0..4] == b"RIFF"
                        && &media_bytes[8..12] == b"RMID"
                    {
                        content_type = "audio/midi".to_string();
                    } else if media_bytes.len() >= 4 {
                        if &media_bytes[0..4] == b"MThd" {
                            content_type = "audio/midi".to_string();
                        } else if &media_bytes[0..4] == b"RIFF" {
                            content_type = "audio/x-wav".to_string();
                        } else if &media_bytes[0..4] == b".snd" {
                            content_type = "audio/basic".to_string();
                        } else if &media_bytes[0..4] == b"MMMD" {
                            content_type = "audio/x-smaf".to_string();
                        }
                    }

                    let (pid, player) = context.alloc_player(&content_type, media_bytes);
                    let inst = heap.alloc_instance("javax/microedition/media/Player");
                    heap.set_field(inst, "playerId", JavaValue::Int(pid));
                    context.players.insert(inst, player);
                    return Ok(Some(JavaValue::Object(Some(inst))));
                }
                "playTone" => {
                    context.audio_api_invoked = true;
                    let note = args.first().and_then(|v| v.as_int().ok()).unwrap_or(69);
                    let dur = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(100);
                    let vol = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(80);
                    context.audio.synthesize_tone(note, dur, vol);
                    return Ok(None);
                }
                "getSupportedContentTypes" => {
                    let types = vec![
                        Some(heap.alloc_string("audio/x-wav")),
                        Some(heap.alloc_string("audio/wav")),
                        Some(heap.alloc_string("audio/midi")),
                        Some(heap.alloc_string("audio/mid")),
                        Some(heap.alloc_string("audio/x-mid")),
                        Some(heap.alloc_string("audio/sp-midi")),
                        Some(heap.alloc_string("audio/amr")),
                        Some(heap.alloc_string("audio/amr-wb")),
                        Some(heap.alloc_string("audio/3gpp")),
                        Some(heap.alloc_string("audio/mpeg")),
                        Some(heap.alloc_string("audio/mp3")),
                        Some(heap.alloc_string("audio/x-mp3")),
                        Some(heap.alloc_string("audio/x-tone-seq")),
                        Some(heap.alloc_string("audio/tone")),
                    ];
                    let arr_id = heap.alloc_array(ArrayData::Reference(types));
                    return Ok(Some(JavaValue::Object(Some(arr_id))));
                }
                "getSupportedProtocols" => {
                    let protos = vec![
                        Some(heap.alloc_string("device")),
                        Some(heap.alloc_string("capture")),
                        Some(heap.alloc_string("http")),
                        Some(heap.alloc_string("file")),
                    ];
                    let arr_id = heap.alloc_array(ArrayData::Reference(protos));
                    return Ok(Some(JavaValue::Object(Some(arr_id))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/media/Player" {
            match method_name {
                "start" => {
                    context.audio_api_invoked = true;
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.start(&mut context.audio);
                        }
                    }
                    return Ok(None);
                }
                "stop" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.stop();
                        }
                    }
                    return Ok(None);
                }
                "resume" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.start(&mut context.audio);
                        }
                    }
                    return Ok(None);
                }
                "close" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.close();
                        }
                    }
                    return Ok(None);
                }
                "prefetch" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.prefetch();
                        }
                    }
                    return Ok(None);
                }
                "realize" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.realize();
                        }
                    }
                    return Ok(None);
                }
                "deallocate" => {
                    return Ok(None);
                }
                "setLoopCount" => {
                    let count = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.set_loop_count(count);
                        }
                    }
                    return Ok(None);
                }
                "getState" => {
                    let state = receiver
                        .and_then(|r| context.players.get(&r))
                        .map(|p| p.state)
                        .unwrap_or(crate::media::manager::STATE_UNREALIZED);
                    return Ok(Some(JavaValue::Int(state)));
                }
                "setMediaTime" => {
                    let ms = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                    let landed = receiver
                        .and_then(|r| context.players.get_mut(&r))
                        .map(|p| p.set_media_time(ms))
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Long(landed)));
                }
                "getMediaTime" => {
                    let ms = receiver
                        .and_then(|r| context.players.get(&r))
                        .map(|p| p.media_time())
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Long(ms)));
                }
                "getDuration" => return Ok(Some(JavaValue::Long(-1))),
                "getContentType" => {
                    let ct = receiver
                        .and_then(|r| context.players.get(&r))
                        .map(|p| p.content_type.as_str())
                        .unwrap_or("audio/midi");
                    let s = heap.alloc_string(ct);
                    return Ok(Some(JavaValue::Object(Some(s))));
                }
                "getControl" => {
                    let ctrl_type = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    if ctrl_type.contains("ToneControl") {
                        let tc_id =
                            heap.alloc_instance("javax/microedition/media/control/ToneControl");
                        if let Some(r) = receiver {
                            heap.set_field(tc_id, "playerObj", JavaValue::Object(Some(r)));
                        }
                        return Ok(Some(JavaValue::Object(Some(tc_id))));
                    }
                    let vc_id = if let Some(r) = receiver {
                        if let Some(&id) = context.player_volume_controls.get(&r) {
                            id
                        } else {
                            let id =
                                heap.alloc_instance("javax/microedition/media/control/VolumeControl");
                            heap.set_field(id, "playerObj", JavaValue::Object(Some(r)));
                            context.player_volume_controls.insert(r, id);
                            context.volume_controls.insert(
                                id,
                                crate::bridge::context::VolumeControlState {
                                    level: 100,
                                    muted: false,
                                    player_obj: Some(r),
                                },
                            );
                            id
                        }
                    } else {
                        let id =
                            heap.alloc_instance("javax/microedition/media/control/VolumeControl");
                        context
                            .volume_controls
                            .insert(id, crate::bridge::context::VolumeControlState::default());
                        id
                    };
                    return Ok(Some(JavaValue::Object(Some(vc_id))));
                }
                "getControls" => {
                    let vc_id = if let Some(r) = receiver {
                        if let Some(&id) = context.player_volume_controls.get(&r) {
                            id
                        } else {
                            let id =
                                heap.alloc_instance("javax/microedition/media/control/VolumeControl");
                            heap.set_field(id, "playerObj", JavaValue::Object(Some(r)));
                            context.player_volume_controls.insert(r, id);
                            context.volume_controls.insert(
                                id,
                                crate::bridge::context::VolumeControlState {
                                    level: 100,
                                    muted: false,
                                    player_obj: Some(r),
                                },
                            );
                            id
                        }
                    } else {
                        let id =
                            heap.alloc_instance("javax/microedition/media/control/VolumeControl");
                        context
                            .volume_controls
                            .insert(id, crate::bridge::context::VolumeControlState::default());
                        id
                    };
                    let tc_id =
                        heap.alloc_instance("javax/microedition/media/control/ToneControl");
                    if let Some(r) = receiver {
                        heap.set_field(tc_id, "playerObj", JavaValue::Object(Some(r)));
                    }
                    let arr_id =
                        heap.alloc_array(ArrayData::Reference(vec![Some(vc_id), Some(tc_id)]));
                    return Ok(Some(JavaValue::Object(Some(arr_id))));
                }
                "addPlayerListener" | "removePlayerListener" => return Ok(None),
                _ => {}
            }
        }

        if cls == "javax/microedition/media/control/VolumeControl"
            || class_loader.is_instance_of(&cls, "javax/microedition/media/control/VolumeControl")
        {
            let rec = receiver.unwrap_or(ObjectId(0));
            let state = context.volume_controls.entry(rec).or_default();
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Ok(None);
                    }
                }
                "setLevel" => {
                    let level = args
                        .first()
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(100)
                        .clamp(0, 100);
                    state.level = level;
                    let p_obj = state.player_obj.or_else(|| {
                        heap.get_field(rec, "playerObj").as_object().ok().flatten()
                    });
                    if let Some(player_obj) = p_obj {
                        if let Some(player) = context.players.get_mut(&player_obj) {
                            player.set_volume(if state.muted { 0 } else { level });
                        }
                    }
                    return Ok(Some(JavaValue::Int(level)));
                }
                "getLevel" => {
                    return Ok(Some(JavaValue::Int(state.level)));
                }
                "setMute" => {
                    let mute = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                    state.muted = mute;
                    let p_obj = state.player_obj.or_else(|| {
                        heap.get_field(rec, "playerObj").as_object().ok().flatten()
                    });
                    if let Some(player_obj) = p_obj {
                        if let Some(player) = context.players.get_mut(&player_obj) {
                            player.set_volume(if mute { 0 } else { state.level });
                        }
                    }
                    return Ok(None);
                }
                "isMuted" => {
                    return Ok(Some(JavaValue::Int(if state.muted { 1 } else { 0 })));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/media/control/ToneControl"
            || class_loader.is_instance_of(&cls, "javax/microedition/media/control/ToneControl")
        {
            let rec = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Ok(None);
                    }
                }
                "setSequence" => {
                    let seq_arr_id = match args.first().and_then(|v| v.as_object().ok()).flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0));
                        }
                    };
                    let seq_bytes: Vec<i8> = match heap.get(seq_arr_id) {
                        Some(ObjectData::Array(ArrayData::Byte(b))) => b.clone(),
                        _ => Vec::new(),
                    };
                    let p_obj = heap.get_field(rec, "playerObj").as_object().ok().flatten();
                    if let Some(player_obj) = p_obj {
                        let sr = context.audio.sample_rate;
                        if let Ok(dec) =
                            crate::media::wav::WavDecoder::parse_tone_sequence(&seq_bytes, sr)
                        {
                            if let Some(player) = context.players.get_mut(&player_obj) {
                                player.wav_decoder = Some(dec);
                                player.wav_play_head = 0;
                            }
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 26. RMS (Record Management System)
        if cls == "javax/microedition/rms/RecordStore" {
            match method_name {
                "openRecordStore" => {
                    let name_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let name = name_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_else(|| "default".to_string());
                    let create = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(1) != 0;
                    if std::env::var_os("J2ME_DEBUG_RMS").is_some() {
                        eprintln!(
                            "[RMS] openRecordStore name='{}' create={} known={:?}",
                            name,
                            create,
                            context.rms.names()
                        );
                    }

                    context.last_native_call = Some(format!("RecordStore.openRecordStore({})", name));
                    match context.rms.open(&name, create) {
                        Ok(_) => {
                            context.rms_accessed_ok = true;
                            let rs_id = heap.alloc_instance("javax/microedition/rms/RecordStore");
                            let str_id = heap.alloc_string(&name);
                            heap.set_field(rs_id, "name", JavaValue::Object(Some(str_id)));
                            return Ok(Some(JavaValue::Object(Some(rs_id))));
                        }
                        Err(e) => {
                            let exc_id = heap.alloc_instance(
                                "javax/microedition/rms/RecordStoreNotFoundException",
                            );
                            let msg_id = heap.alloc_string(&e);
                            heap.set_field(
                                exc_id,
                                "detailMessage",
                                JavaValue::Object(Some(msg_id)),
                            );
                            return Err(format!(
                                "EXC:javax/microedition/rms/RecordStoreNotFoundException:{}",
                                exc_id.0
                            ));
                        }
                    }
                }
                "closeRecordStore" => return Ok(None),
                "deleteRecordStore" => {
                    let name_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let name = name_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let _ = context.rms.delete(&name);
                    return Ok(None);
                }
                "enumerateRecords" => {
                    // JSR-75: returns a live enumeration over the store's ids.
                    // The filter/comparator arguments are ignored (most MIDlets
                    // pass null); keepUpdated is stored for API compatibility.
                    let name = Self::get_rms_name(receiver, heap);
                    let keep_updated = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;

                    let ids: Vec<i32> = match context.rms.open(&name, false) {
                        Ok(store) => store.ids(),
                        Err(_) => Vec::new(),
                    };

                    let enum_id = heap.alloc_instance("javax/microedition/rms/RecordEnumeration");
                    let str_id = heap.alloc_string(&name);
                    let ids_arr = heap.alloc_array(ArrayData::Int(ids));
                    heap.set_field(enum_id, "store", JavaValue::Object(Some(str_id)));
                    heap.set_field(enum_id, "ids", JavaValue::Object(Some(ids_arr)));
                    heap.set_field(enum_id, "index", JavaValue::Int(0));
                    heap.set_field(
                        enum_id,
                        "keepUpdated",
                        JavaValue::Int(if keep_updated { 1 } else { 0 }),
                    );
                    return Ok(Some(JavaValue::Object(Some(enum_id))));
                }
                "getNumRecords" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let count = context
                        .rms
                        .open(&name, false)
                        .map(|s| s.get_num_records())
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(count)));
                }
                "getNextRecordID" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let next_id = context
                        .rms
                        .open(&name, false)
                        .map(|s| s.next_id)
                        .unwrap_or(1);
                    return Ok(Some(JavaValue::Int(next_id)));
                }
                "getRecord" => {
                    context.rms_accessed_ok = true;
                    context.rms_reads_count += 1;
                    context.last_native_call = Some("RecordStore.getRecord".to_string());
                    let name = Self::get_rms_name(receiver, heap);
                    let record_id = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if record_id < 1 {
                        let exc = heap
                            .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                        return Err(format!(
                            "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                            exc.0
                        ));
                    }

                    if args.len() >= 3 {
                        let byte_arr_id = match args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                            Some(id) => id,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                            }
                        };
                        let offset = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                        if offset < 0 {
                            let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                            return Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0));
                        }

                        if let Ok(store) = context.rms.open(&name, false) {
                            if let Some(data) = store.get_record(record_id) {
                                if let Some(dst_obj) = heap.get_mut(byte_arr_id) {
                                    if let Some(ArrayData::Byte(b)) = dst_obj.as_array_mut() {
                                        let u_offset = offset as usize;
                                        if u_offset + data.len() > b.len() {
                                            let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                            return Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0));
                                        }
                                        for (i, &byte) in data.iter().enumerate() {
                                            b[u_offset + i] = byte as i8;
                                        }
                                        return Ok(Some(JavaValue::Int(data.len() as i32)));
                                    }
                                }
                            }
                        }
                        let exc = heap
                            .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                        return Err(format!(
                            "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                            exc.0
                        ));
                    }

                    if let Ok(store) = context.rms.open(&name, false) {
                        if let Some(data) = store.get_record(record_id) {
                            let byte_arr = heap.alloc_array(ArrayData::Byte(
                                data.iter().map(|&b| b as i8).collect(),
                            ));
                            return Ok(Some(JavaValue::Object(Some(byte_arr))));
                        }
                    }
                    let exc = heap
                        .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc.0
                    ));
                }
                "addRecord" => {
                    context.rms_accessed_ok = true;
                    context.rms_writes_count += 1;
                    context.last_native_call = Some("RecordStore.addRecord".to_string());
                    let name = Self::get_rms_name(receiver, heap);
                    let byte_arr_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let offset = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;

                    let slice: Vec<u8> = if let Some(id) = byte_arr_id {
                        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(id) {
                            let end = (offset + len).min(b.len());
                            if offset <= end {
                                b[offset..end].iter().map(|&x| x as u8).collect()
                            } else {
                                Vec::new()
                            }
                        } else {
                            Vec::new()
                        }
                    } else {
                        Vec::new()
                    };

                    if let Ok(store) = context.rms.open(&name, true) {
                        let rid = store.add_record(&slice);
                        return Ok(Some(JavaValue::Int(rid)));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "setRecord" => {
                    context.rms_accessed_ok = true;
                    context.rms_writes_count += 1;
                    context.last_native_call = Some("RecordStore.setRecord".to_string());
                    let name = Self::get_rms_name(receiver, heap);
                    let record_id = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if record_id < 1 {
                        let exc = heap
                            .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                        return Err(format!(
                            "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                            exc.0
                        ));
                    }
                    let byte_arr_id = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    let offset = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let len = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;

                    let slice: Vec<u8> = if let Some(id) = byte_arr_id {
                        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(id) {
                            let end = (offset + len).min(b.len());
                            if offset <= end {
                                b[offset..end].iter().map(|&x| x as u8).collect()
                            } else {
                                Vec::new()
                            }
                        } else {
                            Vec::new()
                        }
                    } else {
                        Vec::new()
                    };

                    if let Ok(store) = context.rms.open(&name, true) {
                        if store.records.contains_key(&record_id) {
                            store.set_record(record_id, &slice);
                        } else if record_id == store.next_id || store.records.is_empty() || record_id == 1 {
                            store.records.insert(record_id, slice);
                            store.next_id = store.next_id.max(record_id + 1);
                            store.version += 1;
                        } else {
                            let exc = heap
                                .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                            return Err(format!(
                                "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                                exc.0
                            ));
                        }
                    }
                    return Ok(None);
                }
                "getRecordSize" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let record_id = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if record_id < 1 {
                        let exc = heap
                            .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                        return Err(format!(
                            "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                            exc.0
                        ));
                    }
                    if let Ok(store) = context.rms.open(&name, false) {
                        if let Some(data) = store.get_record(record_id) {
                            return Ok(Some(JavaValue::Int(data.len() as i32)));
                        }
                    }
                    let exc = heap
                        .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc.0
                    ));
                }
                "deleteRecord" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let record_id = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Ok(store) = context.rms.open(&name, false) {
                        if !store.delete_record(record_id) {
                            let exc = heap
                                .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                            return Err(format!(
                                "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                                exc.0
                            ));
                        }
                    }
                    return Ok(None);
                }
                "getSizeAvailable" => {
                    // MIDP 2.0: available storage size in bytes
                    return Ok(Some(JavaValue::Int(1_048_576)));
                }
                "getSize" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let size = if let Ok(store) = context.rms.open(&name, false) {
                        store.records.values().map(|v| v.len()).sum::<usize>() as i32
                    } else {
                        0
                    };
                    return Ok(Some(JavaValue::Int(size)));
                }
                "listRecordStores" => {
                    let names: Vec<String> = context.rms.stores.keys().cloned().collect();
                    if names.is_empty() {
                        return Ok(Some(JavaValue::NULL));
                    }
                    let mut str_objs = Vec::new();
                    for n in names {
                        let sid = heap.alloc_string(&n);
                        str_objs.push(Some(sid));
                    }
                    let arr_id = heap.alloc_array(ArrayData::Reference(str_objs));
                    return Ok(Some(JavaValue::Object(Some(arr_id))));
                }
                "getVersion" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let ver = context
                        .rms
                        .open(&name, false)
                        .map(|s| s.version)
                        .unwrap_or(1);
                    return Ok(Some(JavaValue::Int(ver)));
                }
                "getLastModified" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let lm = context
                        .rms
                        .open(&name, false)
                        .map(|s| s.last_modified as i64)
                        .unwrap_or(scheduler.current_time_ms as i64);
                    return Ok(Some(JavaValue::Long(lm)));
                }
                "getName" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let sid = heap.alloc_string(&name);
                    return Ok(Some(JavaValue::Object(Some(sid))));
                }
                "addRecordListener" | "removeRecordListener" => {
                    return Ok(None);
                }
                _ => {}
            }
        }

        // 26b. RMS RecordEnumeration (JSR-75 enumeration over a RecordStore)
        if cls == "javax/microedition/rms/RecordEnumeration" {
            let ids: Vec<i32> = receiver
                .and_then(|r| heap.get_field(r, "ids").as_object().ok().flatten())
                .and_then(|id| match heap.get(id) {
                    Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let index = receiver
                .and_then(|r| heap.get_field(r, "index").as_int().ok())
                .unwrap_or(0) as usize;
            let store_name = receiver
                .and_then(|r| heap.get_field(r, "store").as_object().ok().flatten())
                .and_then(|id| heap.get_string_utf8(id))
                .unwrap_or_default();

            match method_name {
                "numRecords" => return Ok(Some(JavaValue::Int(ids.len() as i32))),
                "hasNextElement" => {
                    return Ok(Some(JavaValue::Int(if index < ids.len() { 1 } else { 0 })))
                }
                "hasPreviousElement" => {
                    return Ok(Some(JavaValue::Int(if index > 0 && !ids.is_empty() {
                        1
                    } else {
                        0
                    })))
                }
                "nextRecordId" => {
                    if index < ids.len() {
                        let rid = ids[index];
                        if let Some(r) = receiver {
                            heap.set_field(r, "index", JavaValue::Int((index + 1) as i32));
                        }
                        return Ok(Some(JavaValue::Int(rid)));
                    }
                    let exc_id =
                        heap.alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc_id.0
                    ));
                }
                "previousRecordId" => {
                    if index > 0 && !ids.is_empty() {
                        let prev_idx = index - 1;
                        let rid = ids[prev_idx];
                        if let Some(r) = receiver {
                            heap.set_field(r, "index", JavaValue::Int(prev_idx as i32));
                        }
                        return Ok(Some(JavaValue::Int(rid)));
                    }
                    let exc_id =
                        heap.alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc_id.0
                    ));
                }
                "nextRecord" => {
                    if index < ids.len() {
                        let rid = ids[index];
                        let dest = args.first().and_then(|v| v.as_object().ok()).flatten();
                        let data = context
                            .rms
                            .open(&store_name, false)
                            .ok()
                            .and_then(|st| st.get_record(rid).map(|d| d.to_vec()))
                            .unwrap_or_default();
                        if let Some(r) = receiver {
                            heap.set_field(r, "index", JavaValue::Int((index + 1) as i32));
                        }
                        if let Some(dst_id) = dest {
                            let off =
                                args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                            if let Some(ObjectData::Array(ArrayData::Byte(buf))) =
                                heap.get_mut(dst_id)
                            {
                                for (i, &b) in data.iter().enumerate() {
                                    if off + i < buf.len() {
                                        buf[off + i] = b as i8;
                                    }
                                }
                            }
                            return Ok(Some(JavaValue::Int(data.len() as i32)));
                        } else {
                            let byte_arr = heap.alloc_array(ArrayData::Byte(
                                data.iter().map(|&b| b as i8).collect(),
                            ));
                            return Ok(Some(JavaValue::Object(Some(byte_arr))));
                        }
                    }
                    let exc_id =
                        heap.alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc_id.0
                    ));
                }
                "previousRecord" => {
                    if index > 0 && !ids.is_empty() {
                        let prev_idx = index - 1;
                        let rid = ids[prev_idx];
                        let dest = args.first().and_then(|v| v.as_object().ok()).flatten();
                        let data = context
                            .rms
                            .open(&store_name, false)
                            .ok()
                            .and_then(|st| st.get_record(rid).map(|d| d.to_vec()))
                            .unwrap_or_default();
                        if let Some(r) = receiver {
                            heap.set_field(r, "index", JavaValue::Int(prev_idx as i32));
                        }
                        if let Some(dst_id) = dest {
                            let off =
                                args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                            if let Some(ObjectData::Array(ArrayData::Byte(buf))) =
                                heap.get_mut(dst_id)
                            {
                                for (i, &b) in data.iter().enumerate() {
                                    if off + i < buf.len() {
                                        buf[off + i] = b as i8;
                                    }
                                }
                            }
                            return Ok(Some(JavaValue::Int(data.len() as i32)));
                        } else {
                            let byte_arr = heap.alloc_array(ArrayData::Byte(
                                data.iter().map(|&b| b as i8).collect(),
                            ));
                            return Ok(Some(JavaValue::Object(Some(byte_arr))));
                        }
                    }
                    let exc_id =
                        heap.alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc_id.0
                    ));
                }
                "reset" => {
                    if let Some(r) = receiver {
                        heap.set_field(r, "index", JavaValue::Int(0));
                    }
                    return Ok(None);
                }
                "rebuild" => {
                    let ids: Vec<i32> = match context.rms.open(&store_name, false) {
                        Ok(store) => store.ids(),
                        Err(_) => Vec::new(),
                    };
                    if let Some(r) = receiver {
                        let ids_arr = heap.alloc_array(ArrayData::Int(ids));
                        heap.set_field(r, "ids", JavaValue::Object(Some(ids_arr)));
                        heap.set_field(r, "index", JavaValue::Int(0));
                    }
                    return Ok(None);
                }
                "destroy" => {
                    if let Some(r) = receiver {
                        heap.set_field(r, "ids", JavaValue::Object(None));
                        heap.set_field(r, "index", JavaValue::Int(0));
                    }
                    return Ok(None);
                }
                "keepUpdated" => {
                    let flag = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        heap.set_field(r, "keepUpdated", JavaValue::Int(flag));
                    }
                    return Ok(None);
                }
                "isKeptUpdated" => {
                    let flag = receiver
                        .and_then(|r| heap.get_field(r, "keepUpdated").as_int().ok())
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(flag)));
                }
                _ => {}
            }
        }

        // 26b. javax/microedition/io/Connector & Connection Stubs
        if cls == "javax/microedition/io/Connector" {
            match method_name {
                "open" | "openDataInputStream" | "openInputStream" | "openDataOutputStream" | "openOutputStream" => {
                    let url_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let url = url_id.and_then(|id| heap.get_string_utf8(id)).unwrap_or_default();
                    if method_name == "openInputStream" || method_name == "openDataInputStream" {
                        let stream_id = heap.alloc_instance("java/io/ByteArrayInputStream");
                        let empty_buf = heap.alloc_array(ArrayData::Byte(Vec::new()));
                        heap.set_field(stream_id, "buf", JavaValue::Object(Some(empty_buf)));
                        heap.set_field(stream_id, "pos", JavaValue::Int(0));
                        heap.set_field(stream_id, "count", JavaValue::Int(0));
                        if method_name == "openDataInputStream" {
                            let dis_id = heap.alloc_instance("java/io/DataInputStream");
                            heap.set_field(dis_id, "in", JavaValue::Object(Some(stream_id)));
                            return Ok(Some(JavaValue::Object(Some(dis_id))));
                        }
                        return Ok(Some(JavaValue::Object(Some(stream_id))));
                    }
                    if method_name == "openOutputStream" || method_name == "openDataOutputStream" {
                        let stream_id = heap.alloc_instance("java/io/ByteArrayOutputStream");
                        let empty_buf = heap.alloc_array(ArrayData::Byte(Vec::new()));
                        heap.set_field(stream_id, "buf", JavaValue::Object(Some(empty_buf)));
                        heap.set_field(stream_id, "count", JavaValue::Int(0));
                        if method_name == "openDataOutputStream" {
                            let dos_id = heap.alloc_instance("java/io/DataOutputStream");
                            heap.set_field(dos_id, "out", JavaValue::Object(Some(stream_id)));
                            return Ok(Some(JavaValue::Object(Some(dos_id))));
                        }
                        return Ok(Some(JavaValue::Object(Some(stream_id))));
                    }

                    let conn_cls = if url.starts_with("file://") {
                        "javax/microedition/io/file/FileConnection"
                    } else if url.starts_with("sms://") {
                        "javax/wireless/messaging/MessageConnection"
                    } else if url.starts_with("btspp://") {
                        "javax/bluetooth/StreamConnection"
                    } else if url.starts_with("socket://") {
                        "javax/microedition/io/SocketConnection"
                    } else {
                        "javax/microedition/io/HttpConnection"
                    };
                    let conn_id = heap.alloc_instance(conn_cls);
                    if conn_cls == "javax/microedition/io/file/FileConnection" {
                        let norm = url
                            .trim_start_matches("file://")
                            .trim_start_matches('/')
                            .to_string();
                        let path_str = heap.alloc_string(&norm);
                        let raw_url_str = heap.alloc_string(&url);
                        heap.set_field(conn_id, "path", JavaValue::Object(Some(path_str)));
                        heap.set_field(conn_id, "url", JavaValue::Object(Some(raw_url_str)));
                        heap.set_field(conn_id, "open", JavaValue::Int(1));
                    }
                    return Ok(Some(JavaValue::Object(Some(conn_id))));
                }
                _ => {}
            }
        }

        // 26b-2. javax/microedition/io Connection Stubs (HttpConnection, SocketConnection, StreamConnection)
        if cls == "javax/microedition/io/HttpConnection"
            || cls == "javax/microedition/io/SocketConnection"
            || cls == "javax/microedition/io/StreamConnection"
            || cls == "javax/microedition/io/ContentConnection"
            || cls == "javax/microedition/io/InputConnection"
            || cls == "javax/microedition/io/OutputConnection"
            || cls == "javax/microedition/io/Connection"
        {
            match method_name {
                "setRequestMethod" | "setRequestProperty" | "setSocketOption" | "close" => {
                    return Ok(None);
                }
                "getResponseCode" => return Ok(Some(JavaValue::Int(200))),
                "getResponseMessage" => {
                    let s = heap.alloc_string("OK");
                    return Ok(Some(JavaValue::Object(Some(s))));
                }
                "getLength" => return Ok(Some(JavaValue::Long(0))),
                "getType" | "getEncoding" | "getHeaderField" | "getHeaderFieldKey"
                | "getRequestProperty" => return Ok(Some(JavaValue::Object(None))),
                "getExpiration" | "getDate" | "getLastModified" | "getHeaderFieldDate" => {
                    return Ok(Some(JavaValue::Long(0)));
                }
                "getHeaderFieldInt" | "getSocketOption" => return Ok(Some(JavaValue::Int(0))),
                "getPort" | "getLocalPort" => return Ok(Some(JavaValue::Int(80))),
                "getAddress" | "getLocalAddress" => {
                    let s = heap.alloc_string("127.0.0.1");
                    return Ok(Some(JavaValue::Object(Some(s))));
                }
                "getURL" => {
                    let s = heap.alloc_string("http://127.0.0.1/");
                    return Ok(Some(JavaValue::Object(Some(s))));
                }
                "getHost" | "getProtocol" => {
                    let s = heap.alloc_string("localhost");
                    return Ok(Some(JavaValue::Object(Some(s))));
                }
                "openInputStream" | "openDataInputStream" => {
                    let stream_id = heap.alloc_instance("java/io/ByteArrayInputStream");
                    let empty_buf = heap.alloc_array(ArrayData::Byte(Vec::new()));
                    heap.set_field(stream_id, "buf", JavaValue::Object(Some(empty_buf)));
                    heap.set_field(stream_id, "pos", JavaValue::Int(0));
                    heap.set_field(stream_id, "count", JavaValue::Int(0));
                    if method_name == "openDataInputStream" {
                        let dis_id = heap.alloc_instance("java/io/DataInputStream");
                        heap.set_field(dis_id, "in", JavaValue::Object(Some(stream_id)));
                        return Ok(Some(JavaValue::Object(Some(dis_id))));
                    }
                    return Ok(Some(JavaValue::Object(Some(stream_id))));
                }
                "openOutputStream" | "openDataOutputStream" => {
                    let stream_id = heap.alloc_instance("java/io/ByteArrayOutputStream");
                    let empty_buf = heap.alloc_array(ArrayData::Byte(Vec::new()));
                    heap.set_field(stream_id, "buf", JavaValue::Object(Some(empty_buf)));
                    heap.set_field(stream_id, "count", JavaValue::Int(0));
                    if method_name == "openDataOutputStream" {
                        let dos_id = heap.alloc_instance("java/io/DataOutputStream");
                        heap.set_field(dos_id, "out", JavaValue::Object(Some(stream_id)));
                        return Ok(Some(JavaValue::Object(Some(dos_id))));
                    }
                    return Ok(Some(JavaValue::Object(Some(stream_id))));
                }
                _ => {}
            }
        }

        // 26c. javax/bluetooth/* (JSR-82) Stubs
        if cls.starts_with("javax/bluetooth/") {
            match cls.as_str() {
                "javax/bluetooth/LocalDevice" => match method_name {
                    "getLocalDevice" => {
                        let ld_id = heap.alloc_instance("javax/bluetooth/LocalDevice");
                        return Ok(Some(JavaValue::Object(Some(ld_id))));
                    }
                    "getDiscoveryAgent" => {
                        let da_id = heap.alloc_instance("javax/bluetooth/DiscoveryAgent");
                        return Ok(Some(JavaValue::Object(Some(da_id))));
                    }
                    "getBluetoothAddress" => {
                        let addr = heap.alloc_string("001122334455");
                        return Ok(Some(JavaValue::Object(Some(addr))));
                    }
                    "getFriendlyName" => {
                        let name = heap.alloc_string("RustJ2ME");
                        return Ok(Some(JavaValue::Object(Some(name))));
                    }
                    "getProperty" => {
                        let val = heap.alloc_string("1.1");
                        return Ok(Some(JavaValue::Object(Some(val))));
                    }
                    "getDiscoverable" => return Ok(Some(JavaValue::Int(0))),
                    "setDiscoverable" => return Ok(Some(JavaValue::Int(1))),
                    "getDeviceClass" => {
                        let dc_id = heap.alloc_instance("javax/bluetooth/DeviceClass");
                        return Ok(Some(JavaValue::Object(Some(dc_id))));
                    }
                    _ => {}
                },
                "javax/bluetooth/DiscoveryAgent" => match method_name {
                    "startInquiry" => return Ok(Some(JavaValue::Int(0))),
                    "cancelInquiry" => return Ok(Some(JavaValue::Int(1))),
                    "searchServices" => return Ok(Some(JavaValue::Int(1))),
                    "cancelServiceSearch" => return Ok(Some(JavaValue::Int(1))),
                    "selectService" => {
                        let s = heap.alloc_string("btspp://localhost:1");
                        return Ok(Some(JavaValue::Object(Some(s))));
                    }
                    _ => {}
                },
                "javax/bluetooth/RemoteDevice" => match method_name {
                    "getRemoteDevice" => {
                        let rd_id = heap.alloc_instance("javax/bluetooth/RemoteDevice");
                        return Ok(Some(JavaValue::Object(Some(rd_id))));
                    }
                    "getBluetoothAddress" => {
                        let addr = heap.alloc_string("001122334466");
                        return Ok(Some(JavaValue::Object(Some(addr))));
                    }
                    "getFriendlyName" => {
                        let name = heap.alloc_string("RemotePeer");
                        return Ok(Some(JavaValue::Object(Some(name))));
                    }
                    "isAuthenticated" | "isAuthorized" | "isEncrypted" => {
                        return Ok(Some(JavaValue::Int(1)));
                    }
                    _ => {}
                },
                "javax/bluetooth/UUID" => match method_name {
                    "<init>" => {
                        if let Some(r_id) = receiver {
                            if let Some(v) = args.first() {
                                heap.set_field(r_id, "value", *v);
                            }
                        }
                        return Ok(None);
                    }
                    "toString" => {
                        if let Some(r_id) = receiver {
                            let val = heap.get_field(r_id, "value");
                            if matches!(val, JavaValue::Object(Some(_))) {
                                return Ok(Some(val));
                            }
                        }
                        let s = heap.alloc_string("0000110100001000800000805f9b34fb");
                        return Ok(Some(JavaValue::Object(Some(s))));
                    }
                    "equals" => return Ok(Some(JavaValue::Int(0))),
                    _ => {}
                },
                "javax/bluetooth/DeviceClass" => match method_name {
                    "getMajorDeviceClass" => return Ok(Some(JavaValue::Int(0x0200))),
                    "getMinorDeviceClass" | "getServiceClasses" => {
                        return Ok(Some(JavaValue::Int(0)));
                    }
                    _ => {}
                },
                "javax/bluetooth/ServiceRecord" => match method_name {
                    "getConnectionURL" => {
                        let s = heap.alloc_string("btspp://localhost:1");
                        return Ok(Some(JavaValue::Object(Some(s))));
                    }
                    "getHostDevice" => {
                        let rd_id = heap.alloc_instance("javax/bluetooth/RemoteDevice");
                        return Ok(Some(JavaValue::Object(Some(rd_id))));
                    }
                    "getAttributeValue" => {
                        let de_id = heap.alloc_instance("javax/bluetooth/DataElement");
                        return Ok(Some(JavaValue::Object(Some(de_id))));
                    }
                    "setAttributeValue" | "setDeviceServiceClasses" | "populateRecord" => {
                        return Ok(Some(JavaValue::Int(1)));
                    }
                    "getAttributeIDs" => {
                        let arr = heap.alloc_array(ArrayData::Int(Vec::new()));
                        return Ok(Some(JavaValue::Object(Some(arr))));
                    }
                    _ => {}
                },
                "javax/bluetooth/L2CAPConnectionNotifier" => match method_name {
                    "acceptAndOpen" => {
                        let conn_id = heap.alloc_instance("javax/bluetooth/L2CAPConnection");
                        return Ok(Some(JavaValue::Object(Some(conn_id))));
                    }
                    "close" => return Ok(None),
                    _ => {}
                },
                "javax/bluetooth/L2CAPConnection" => match method_name {
                    "getReceiveMTU" | "getTransmitMTU" => return Ok(Some(JavaValue::Int(672))),
                    "ready" | "receive" => return Ok(Some(JavaValue::Int(0))),
                    "send" | "close" => return Ok(None),
                    _ => {}
                },
                "javax/bluetooth/DataElement" => match method_name {
                    "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Ok(None);
                    }
                }
                    "getLong" => return Ok(Some(JavaValue::Long(0))),
                    "getDataType" | "getBoolean" | "getSize" => {
                        return Ok(Some(JavaValue::Int(0)));
                    }
                    "getValue" => return Ok(Some(JavaValue::NULL)),
                    _ => {}
                },
                _ => {}
            }
        }

        // 26b2. javax/microedition/pim/* Stubs (JSR-75 FileConnection is implemented below with virtual FS)

        if cls.starts_with("javax/microedition/pim/") {
            match cls.as_str() {
                "javax/microedition/pim/PIM" => match method_name {
                    "openPIMList" => {
                        let l_id = heap.alloc_instance("javax/microedition/pim/PIMList");
                        return Ok(Some(JavaValue::Object(Some(l_id))));
                    }
                    "listPIMLists" => {
                        let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
                        return Ok(Some(JavaValue::Object(Some(arr))));
                    }
                    _ => {}
                },
                "javax/microedition/pim/PIMList" => match method_name {
                    "items" | "itemsByCategory" => {
                        let e_id = heap.alloc_instance("java/util/Enumeration");
                        return Ok(Some(JavaValue::Object(Some(e_id))));
                    }
                    "close" => return Ok(None),
                    _ => {}
                },
                "javax/microedition/pim/PIMItem" => match method_name {
                    "countValues" => return Ok(Some(JavaValue::Int(0))),
                    "getStringArray" => {
                        let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
                        return Ok(Some(JavaValue::Object(Some(arr))));
                    }
                    "getString" => {
                        let s = heap.alloc_string("");
                        return Ok(Some(JavaValue::Object(Some(s))));
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if cls == "javax/microedition/media/control/VideoControl" {
            match method_name {
                "initDisplayMode" | "getSnapshot" => return Ok(Some(JavaValue::NULL)),
                "setDisplayLocation" | "setDisplaySize" | "setVisible"
                | "setDisplayFullScreen" => return Ok(None),
                "getDisplayWidth" | "getDisplayHeight" | "getDisplayX" | "getDisplayY"
                | "getSourceWidth" | "getSourceHeight" => return Ok(Some(JavaValue::Int(0))),
                _ => {}
            }
        }

        if cls.starts_with("javax/xml/parsers/") {
            match cls.as_str() {
                "javax/xml/parsers/SAXParserFactory" => match method_name {
                    "newInstance" => {
                        let f_id = heap.alloc_instance("javax/xml/parsers/SAXParserFactory");
                        return Ok(Some(JavaValue::Object(Some(f_id))));
                    }
                    "newSAXParser" => {
                        let p_id = heap.alloc_instance("javax/xml/parsers/SAXParser");
                        return Ok(Some(JavaValue::Object(Some(p_id))));
                    }
                    "setValidating" | "setNamespaceAware" => return Ok(None),
                    _ => {}
                },
                "javax/xml/parsers/SAXParser" => match method_name {
                    "parse" => return Ok(None),
                    "isValidating" | "isNamespaceAware" => return Ok(Some(JavaValue::Int(0))),
                    _ => {}
                },
                _ => {}
            }
        }

        // 26c2. javax/microedition/sensor/* (JSR-256)
        if cls == "javax/microedition/sensor/SensorManager" && method_name == "findSensors" {
            let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
            return Ok(Some(JavaValue::Object(Some(arr))));
        }

        // 26d. javax/wireless/messaging/* (WMA) Stubs
        if cls.starts_with("javax/wireless/messaging/") {
            match cls.as_str() {
                "javax/wireless/messaging/MessageConnection" => match method_name {
                    "newMessage" => {
                        let msg_id = heap.alloc_instance("javax/wireless/messaging/TextMessage");
                        return Ok(Some(JavaValue::Object(Some(msg_id))));
                    }
                    "send" | "close" | "setMessageListener" => return Ok(None),
                    "numberOfSegments" => return Ok(Some(JavaValue::Int(1))),
                    "receive" => {
                        let msg_id = heap.alloc_instance("javax/wireless/messaging/TextMessage");
                        return Ok(Some(JavaValue::Object(Some(msg_id))));
                    }
                    _ => {}
                },
                "javax/wireless/messaging/TextMessage" => match method_name {
                    "setPayloadText" | "setAddress" => return Ok(None),
                    "getPayloadText" => {
                        let s = heap.alloc_string("");
                        return Ok(Some(JavaValue::Object(Some(s))));
                    }
                    "getAddress" => {
                        let s = heap.alloc_string("sms://+10000000000");
                        return Ok(Some(JavaValue::Object(Some(s))));
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        // 26e. Vendor Extensions: Siemens & Motorola Multimedia Stubs
        if cls.starts_with("com/siemens/mp/") || cls.starts_with("com/motorola/multimedia/") {
            match method_name {
                "play" | "playTone" | "vibrate" | "triggerVibrator" | "setLightOn"
                | "setLightOff" | "setColor" | "startVibrate" | "stopVibrate"
                | "backlightOn" | "backlightOff" => {
                    return Ok(None);
                }
                "getMelody" => {
                    let m_id = heap.alloc_instance("com/siemens/mp/game/Melody");
                    return Ok(Some(JavaValue::Object(Some(m_id))));
                }
                _ => {}
            }
        }

        // 27. M3G (JSR 184) & Mascot Capsule Micro3D Engine Stubs
        if cls == "javax/microedition/m3g/Background" {
            let r = match receiver {
                Some(r) => r,
                None => {
                    let exc = heap.alloc_instance("java/lang/NullPointerException");
                    return Err(format!("EXC:java/lang/NullPointerException:{}", exc.0));
                }
            };
            match method_name {
                "<init>" => {
                    heap.set_field(r, "colorClearEnable", JavaValue::Int(1));
                    heap.set_field(r, "depthClearEnable", JavaValue::Int(1));
                    heap.set_field(r, "color", JavaValue::Int(0));
                    return Ok(None);
                }
                "setColorClearEnable" => {
                    let enable = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    heap.set_field(
                        r,
                        "colorClearEnable",
                        JavaValue::Int(if enable != 0 { 1 } else { 0 }),
                    );
                    return Ok(None);
                }
                "isColorClearEnable" => {
                    let val = heap.get_field(r, "colorClearEnable").as_int().unwrap_or(1);
                    return Ok(Some(JavaValue::Int(val)));
                }
                "setDepthClearEnable" => {
                    let enable = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    heap.set_field(
                        r,
                        "depthClearEnable",
                        JavaValue::Int(if enable != 0 { 1 } else { 0 }),
                    );
                    return Ok(None);
                }
                "isDepthClearEnable" => {
                    let val = heap.get_field(r, "depthClearEnable").as_int().unwrap_or(1);
                    return Ok(Some(JavaValue::Int(val)));
                }
                "setColor" => {
                    let col = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(r, "color", JavaValue::Int(col));
                    return Ok(None);
                }
                "getColor" => {
                    let col = heap.get_field(r, "color").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(col)));
                }
                "setCrop" => {
                    heap.set_field(
                        r,
                        "cropX",
                        JavaValue::Int(args.first().and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropY",
                        JavaValue::Int(args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropWidth",
                        JavaValue::Int(args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropHeight",
                        JavaValue::Int(args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    return Ok(None);
                }
                "getCropX" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropX").as_int().unwrap_or(0),
                    )));
                }
                "getCropY" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropY").as_int().unwrap_or(0),
                    )));
                }
                "getCropWidth" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropWidth").as_int().unwrap_or(0),
                    )));
                }
                "getCropHeight" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropHeight").as_int().unwrap_or(0),
                    )));
                }
                "setImageMode" => {
                    heap.set_field(
                        r,
                        "imageModeX",
                        JavaValue::Int(args.first().and_then(|v| v.as_int().ok()).unwrap_or(32)),
                    );
                    heap.set_field(
                        r,
                        "imageModeY",
                        JavaValue::Int(args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(32)),
                    );
                    return Ok(None);
                }
                "getImageModeX" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "imageModeX").as_int().unwrap_or(32),
                    )));
                }
                "getImageModeY" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "imageModeY").as_int().unwrap_or(32),
                    )));
                }
                "setImage" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "image", *v);
                    }
                    return Ok(None);
                }
                "getImage" => return Ok(Some(heap.get_field(r, "image"))),
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Sprite3D"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Sprite3D")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "scaled", *v);
                    }
                    if let Some(v) = args.get(1) {
                        heap.set_field(r, "image", *v);
                    }
                    if let Some(v) = args.get(2) {
                        heap.set_field(r, "appearance", *v);
                    }
                    return Ok(None);
                }
                "setImage" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "image", *v);
                    }
                    return Ok(None);
                }
                "getImage" => return Ok(Some(heap.get_field(r, "image"))),
                "setAppearance" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "appearance", *v);
                    }
                    return Ok(None);
                }
                "getAppearance" => return Ok(Some(heap.get_field(r, "appearance"))),
                "setCrop" => {
                    heap.set_field(
                        r,
                        "cropX",
                        JavaValue::Int(args.first().and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropY",
                        JavaValue::Int(args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropWidth",
                        JavaValue::Int(args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropHeight",
                        JavaValue::Int(args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    return Ok(None);
                }
                "getCropX" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropX").as_int().unwrap_or(0),
                    )));
                }
                "getCropY" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropY").as_int().unwrap_or(0),
                    )));
                }
                "getCropWidth" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropWidth").as_int().unwrap_or(0),
                    )));
                }
                "getCropHeight" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropHeight").as_int().unwrap_or(0),
                    )));
                }
                "isScaled" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "scaled").as_int().unwrap_or(0),
                    )));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/RayIntersection" {
            match method_name {
                "<init>" | "getRay" => return Ok(None),
                "getIntersected" => return Ok(Some(JavaValue::NULL)),
                "getDistance" | "getTextureS" | "getTextureT" | "getNormalX" | "getNormalY"
                | "getNormalZ" => return Ok(Some(JavaValue::Float(0.0))),
                "getSubmeshIndex" => return Ok(Some(JavaValue::Int(0))),
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/KeyframeSequence"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/KeyframeSequence")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" | "setKeyframe" | "setValidRange" => return Ok(None),
                "setDuration" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "duration", *v);
                    }
                    return Ok(None);
                }
                "getDuration" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "duration").as_int().unwrap_or(1000),
                    )));
                }
                "setRepeatMode" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "repeatMode", *v);
                    }
                    return Ok(None);
                }
                "getRepeatMode" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "repeatMode").as_int().unwrap_or(192),
                    )));
                }
                "getKeyframeCount" => return Ok(Some(JavaValue::Int(1))),
                "getComponentCount" => return Ok(Some(JavaValue::Int(3))),
                "getInterpolationType" => return Ok(Some(JavaValue::Int(176))),
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Graphics3D" {
            match method_name {
                "getInstance" => {
                    let inst = heap.alloc_instance("javax/microedition/m3g/Graphics3D");
                    return Ok(Some(JavaValue::Object(Some(inst))));
                }
                "bindTarget" | "releaseTarget" | "render" | "setViewport" | "setCamera" | "clear" => {
                    // Fall through to full Graphics3D implementation below
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Loader" && method_name == "load" {
            // JSR-184: parse M3G sections (header + zlib/raw object table) so find(userID)
            // returns exact typed objects (Light, Camera, Mesh, World, etc.).
            let mut m3g_bytes: Option<Vec<u8>> = None;
            if let Some(arg0) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                if let Some(path) = heap.get_string_utf8(arg0) {
                    if let Some(ref jar) = context.jar {
                        let norm = Self::normalize_jar_resource_path(path.trim_start_matches('/'));
                        if let Some(data) = jar.get_entry(&norm) {
                            m3g_bytes = Some(data.to_vec());
                        }
                    }
                } else if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(arg0) {
                    let off = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    if off < b.len() {
                        m3g_bytes = Some(b[off..].iter().map(|&x| x as u8).collect());
                    }
                }
            }

            let mut worlds: Vec<ObjectId> = Vec::new();
            let mut all_objs: Vec<ObjectId> = Vec::new();
            if let Some(bytes) = m3g_bytes {
                if bytes.len() >= 12 && &bytes[..12] == b"\xabJSR184\xbb\r\n\x1a\n" {
                    let mut pos = 12usize;
                    while pos + 9 <= bytes.len() {
                        let comp = bytes[pos];
                        let total_len = u32::from_le_bytes([
                            bytes[pos + 1],
                            bytes[pos + 2],
                            bytes[pos + 3],
                            bytes[pos + 4],
                        ]) as usize;
                        let uncomp_len = u32::from_le_bytes([
                            bytes[pos + 5],
                            bytes[pos + 6],
                            bytes[pos + 7],
                            bytes[pos + 8],
                        ]) as usize;
                        if total_len < 13 || pos + total_len > bytes.len() || uncomp_len > 16_777_216
                        {
                            break;
                        }
                        let raw_payload = &bytes[pos + 9..pos + total_len - 4];
                        let decoded: Vec<u8> = if comp == 1 {
                            miniz_oxide::inflate::decompress_to_vec_zlib(raw_payload)
                                .unwrap_or_default()
                        } else if comp == 0 {
                            raw_payload.to_vec()
                        } else {
                            Vec::new()
                        };
                        let mut p = 0usize;
                        while p + 5 <= decoded.len() {
                            let otype = decoded[p];
                            let olen = u32::from_le_bytes([
                                decoded[p + 1],
                                decoded[p + 2],
                                decoded[p + 3],
                                decoded[p + 4],
                            ]) as usize;
                            if p + 5 + olen > decoded.len() {
                                break;
                            }
                            let obj_data = &decoded[p + 5..p + 5 + olen];
                            let uid = if otype != 0 && obj_data.len() >= 4 {
                                i32::from_le_bytes([
                                    obj_data[0],
                                    obj_data[1],
                                    obj_data[2],
                                    obj_data[3],
                                ])
                            } else {
                                0
                            };
                            let cls_name = match otype {
                                1 => Some("javax/microedition/m3g/AnimationController"),
                                2 => Some("javax/microedition/m3g/AnimationTrack"),
                                3 => Some("javax/microedition/m3g/Appearance"),
                                4 => Some("javax/microedition/m3g/Background"),
                                5 => Some("javax/microedition/m3g/Camera"),
                                6 => Some("javax/microedition/m3g/CompositingMode"),
                                7 => Some("javax/microedition/m3g/Fog"),
                                8 => Some("javax/microedition/m3g/PolygonMode"),
                                9 => Some("javax/microedition/m3g/Group"),
                                10 => Some("javax/microedition/m3g/Image2D"),
                                11 => Some("javax/microedition/m3g/TriangleStripArray"),
                                12 => Some("javax/microedition/m3g/Light"),
                                13 => Some("javax/microedition/m3g/Material"),
                                14 => Some("javax/microedition/m3g/Mesh"),
                                15 => Some("javax/microedition/m3g/MorphingMesh"),
                                16 => Some("javax/microedition/m3g/SkinnedMesh"),
                                17 => Some("javax/microedition/m3g/Texture2D"),
                                18 => Some("javax/microedition/m3g/Sprite3D"),
                                19 => Some("javax/microedition/m3g/KeyframeSequence"),
                                20 => Some("javax/microedition/m3g/VertexArray"),
                                21 => Some("javax/microedition/m3g/VertexBuffer"),
                                22 => Some("javax/microedition/m3g/World"),
                                _ => None,
                            };
                            if let Some(cn) = cls_name {
                                let oid = heap.alloc_instance(cn);
                                heap.set_field(oid, "userID", JavaValue::Int(uid));
                                if otype == 3 {
                                    let mat = heap.alloc_instance("javax/microedition/m3g/Material");
                                    heap.set_field(oid, "material", JavaValue::Object(Some(mat)));
                                } else if matches!(otype, 14..=16) {
                                    let ap = heap.alloc_instance("javax/microedition/m3g/Appearance");
                                    let mat = heap.alloc_instance("javax/microedition/m3g/Material");
                                    heap.set_field(ap, "material", JavaValue::Object(Some(mat)));
                                    heap.set_field(oid, "appearance", JavaValue::Object(Some(ap)));
                                    let vb = heap.alloc_instance("javax/microedition/m3g/VertexBuffer");
                                    heap.set_field(oid, "vertexBuffer", JavaValue::Object(Some(vb)));
                                }
                                if otype == 22 {
                                    worlds.push(oid);
                                } else {
                                    all_objs.push(oid);
                                }
                            }
                            p += 5 + olen;
                        }
                        pos += total_len;
                    }
                }
            }

            let root_world = if let Some(&w) = worlds.first() {
                w
            } else {
                heap.alloc_instance("javax/microedition/m3g/World")
            };
            let children = context.m3g_children.entry(root_world).or_default();
            for oid in all_objs {
                if !children.contains(&oid) {
                    children.push(oid);
                }
            }
            let arr_id = heap.alloc_array(ArrayData::Reference(vec![Some(root_world)]));
            return Ok(Some(JavaValue::Object(Some(arr_id))));
        }

        if cls == "javax/microedition/m3g/Group"
            || cls == "javax/microedition/m3g/World"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Group")
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/World")
        {
            let parent_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Ok(None);
                    }
                }
                "addChild" => {
                    let child_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let Some(child_id) = child_opt {
                        let list = context.m3g_children.entry(parent_id).or_default();
                        if !list.contains(&child_id) {
                            list.push(child_id);
                        }
                    }
                    return Ok(None);
                }
                "removeChild" => {
                    let child_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let Some(child_id) = child_opt {
                        if let Some(list) = context.m3g_children.get_mut(&parent_id) {
                            list.retain(|&c| c != child_id);
                        }
                    }
                    return Ok(None);
                }
                "pick" => return Ok(Some(JavaValue::Int(0))),
                "getChildCount" => {
                    let count = context
                        .m3g_children
                        .get(&parent_id)
                        .map(|v| v.len() as i32)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(count)));
                }
                "getChild" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.m3g_children.entry(parent_id).or_default();
                    if idx >= 0 && (idx as usize) < list.len() {
                        return Ok(Some(JavaValue::Object(Some(list[idx as usize]))));
                    }
                    // Fallback for scenes loaded from Loader.load or empty World/Group:
                    // Allocate a valid stub Node, register it in m3g_children up to idx so subsequent
                    // calls return the same object.
                    let target_idx = idx.max(0) as usize;
                    while list.len() <= target_idx {
                        let stub_node = heap.alloc_instance("javax/microedition/m3g/Node");
                        list.push(stub_node);
                    }
                    return Ok(Some(JavaValue::Object(Some(list[target_idx]))));
                }
                "getActiveCamera" => {
                    let cam_id = heap.alloc_instance("javax/microedition/m3g/Camera");
                    return Ok(Some(JavaValue::Object(Some(cam_id))));
                }
                "setActiveCamera" => return Ok(None),
                "getBackground" => {
                    let bg_id = heap.alloc_instance("javax/microedition/m3g/Background");
                    return Ok(Some(JavaValue::Object(Some(bg_id))));
                }
                "setBackground" => return Ok(None),
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Transform" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mat = if let Some(other_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        context
                            .m3g_transforms
                            .get(&other_id)
                            .copied()
                            .unwrap_or_default()
                    } else {
                        crate::m3d::Mat4::identity()
                    };
                    context.m3g_transforms.insert(r, mat);
                    return Ok(None);
                }
                "setIdentity" => {
                    context
                        .m3g_transforms
                        .insert(r, crate::m3d::Mat4::identity());
                    return Ok(None);
                }
                "set" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get(arr_id) {
                            context
                                .m3g_transforms
                                .insert(r, crate::m3d::Mat4::from_slice(f));
                        } else if let Some(&other_mat) = context.m3g_transforms.get(&arr_id) {
                            context.m3g_transforms.insert(r, other_mat);
                        }
                    }
                    return Ok(None);
                }
                "get" => {
                    let mat = context
                        .m3g_transforms
                        .get(&r)
                        .copied()
                        .unwrap_or_default();
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            let n = f.len().min(16);
                            f[..n].copy_from_slice(&mat.m[..n]);
                        }
                    }
                    return Ok(None);
                }
                "postMultiply" => {
                    if let Some(other_id) = args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let rhs = context
                            .m3g_transforms
                            .get(&other_id)
                            .copied()
                            .unwrap_or_default();
                        let entry = context.m3g_transforms.entry(r).or_default();
                        *entry = entry.mul(&rhs);
                    }
                    return Ok(None);
                }
                "postTranslate" => {
                    let tx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ty = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let tz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_translate(tx, ty, tz);
                    return Ok(None);
                }
                "postScale" => {
                    let sx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sy = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_scale(sx, sy, sz);
                    return Ok(None);
                }
                "postRotate" => {
                    let ang = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ax = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ay = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let az = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_rotate(ang, ax, ay, az);
                    return Ok(None);
                }
                "postRotateQuat" => {
                    let qx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let qy = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let qz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let qw = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_rotate_quat(qx, qy, qz, qw);
                    return Ok(None);
                }
                "invert" => {
                    context.m3g_transforms.entry(r).or_default().invert();
                    return Ok(None);
                }
                "transpose" => {
                    context.m3g_transforms.entry(r).or_default().transpose();
                    return Ok(None);
                }
                "transform" => {
                    let mat = context
                        .m3g_transforms
                        .get(&r)
                        .copied()
                        .unwrap_or_default();
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            let mut i = 0;
                            while i + 3 < f.len() {
                                let out = mat.transform_vec4([f[i], f[i + 1], f[i + 2], f[i + 3]]);
                                f[i] = out[0];
                                f[i + 1] = out[1];
                                f[i + 2] = out[2];
                                f[i + 3] = out[3];
                                i += 4;
                            }
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Camera" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    context.m3g_transforms.insert(
                        r,
                        crate::m3d::Mat4::perspective(
                            60.0,
                            context.screen_width as f32 / context.screen_height.max(1) as f32,
                            0.1,
                            1000.0,
                        ),
                    );
                    return Ok(None);
                }
                "setPerspective" => {
                    let fovy = args.first().and_then(|v| v.as_float().ok()).unwrap_or(60.0);
                    let aspect = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let near = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.1);
                    let far = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(1000.0);
                    let mat = crate::m3d::Mat4::perspective(fovy, aspect, near, far);
                    context.m3g_transforms.insert(r, mat);
                    context.renderer_3d.camera_proj = mat;
                    return Ok(None);
                }
                "setParallel" => {
                    let h = args.first().and_then(|v| v.as_float().ok()).unwrap_or(10.0);
                    let aspect = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let near = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.1);
                    let far = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(1000.0);
                    let mat = crate::m3d::Mat4::parallel(h, aspect, near, far);
                    context.m3g_transforms.insert(r, mat);
                    context.renderer_3d.camera_proj = mat;
                    return Ok(None);
                }
                "setGeneric" => {
                    if let Some(t_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let mat = context
                            .m3g_transforms
                            .get(&t_id)
                            .copied()
                            .unwrap_or_default();
                        context.m3g_transforms.insert(r, mat);
                        context.renderer_3d.camera_proj = mat;
                    }
                    return Ok(None);
                }
                "getProjection" => {
                    let mat = context
                        .m3g_transforms
                        .get(&r)
                        .copied()
                        .unwrap_or(context.renderer_3d.camera_proj);
                    if let Some(arg_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arg_id) {
                            if f.len() >= 4 {
                                f[0] = 60.0;
                                f[1] = 1.0;
                                f[2] = 0.1;
                                f[3] = 1000.0;
                            }
                        } else {
                            context.m3g_transforms.insert(arg_id, mat);
                        }
                    }
                    return Ok(Some(JavaValue::Int(50)));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/VertexArray" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let count = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0);
                    let comps = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(3).max(1);
                    let size = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(2).max(1);
                    heap.set_field(r, "vertexCount", JavaValue::Int(count));
                    heap.set_field(r, "componentCount", JavaValue::Int(comps));
                    heap.set_field(r, "componentSize", JavaValue::Int(size));
                    let total = (count * comps) as usize;
                    let data_arr = heap.alloc_array(ArrayData::Float(vec![0.0; total]));
                    heap.set_field(r, "data", JavaValue::Object(Some(data_arr)));
                    return Ok(None);
                }
                "set" => {
                    let first_v = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let num_v = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let src_id = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let comps = heap.get_field(r, "componentCount").as_int().unwrap_or(3).max(1) as usize;
                    let data_id = heap.get_field(r, "data").as_object().ok().flatten();
                    if let (Some(sid), Some(did)) = (src_id, data_id) {
                        let vals: Vec<f32> = match heap.get(sid) {
                            Some(ObjectData::Array(ArrayData::Short(s))) => {
                                s.iter().take(num_v * comps).map(|&x| x as f32).collect()
                            }
                            Some(ObjectData::Array(ArrayData::Byte(b))) => {
                                b.iter().take(num_v * comps).map(|&x| x as f32).collect()
                            }
                            Some(ObjectData::Array(ArrayData::Float(f))) => {
                                f.iter().take(num_v * comps).copied().collect()
                            }
                            _ => Vec::new(),
                        };
                        if let Some(ObjectData::Array(ArrayData::Float(dst))) = heap.get_mut(did) {
                            let start = first_v * comps;
                            for (i, &v) in vals.iter().enumerate() {
                                if start + i < dst.len() {
                                    dst[start + i] = v;
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                "getVertexCount" => {
                    let c = heap.get_field(r, "vertexCount").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(c)));
                }
                "getComponentCount" => {
                    let c = heap.get_field(r, "componentCount").as_int().unwrap_or(3);
                    return Ok(Some(JavaValue::Int(c)));
                }
                "getComponentType" => {
                    let s = heap.get_field(r, "componentSize").as_int().unwrap_or(2);
                    return Ok(Some(JavaValue::Int(s)));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/VertexBuffer" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "defaultColor", JavaValue::Int(0xFFFFFFFFu32 as i32));
                    heap.set_field(r, "posScale", JavaValue::Float(1.0));
                    heap.set_field(r, "texScale", JavaValue::Float(1.0));
                    return Ok(None);
                }
                "setPositions" => {
                    let arr = args.first().copied().unwrap_or(JavaValue::NULL);
                    let scale = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    heap.set_field(r, "positions", arr);
                    heap.set_field(r, "posScale", JavaValue::Float(scale));
                    if let Some(bias_id) = args.get(2).and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(b))) = heap.get(bias_id) {
                            let bx = b.first().copied().unwrap_or(0.0);
                            let by = b.get(1).copied().unwrap_or(0.0);
                            let bz = b.get(2).copied().unwrap_or(0.0);
                            heap.set_field(r, "posBiasX", JavaValue::Float(bx));
                            heap.set_field(r, "posBiasY", JavaValue::Float(by));
                            heap.set_field(r, "posBiasZ", JavaValue::Float(bz));
                        }
                    }
                    return Ok(None);
                }
                "getPositions" => return Ok(Some(heap.get_field(r, "positions"))),
                "setTexCoords" => {
                    let arr = args.get(1).copied().unwrap_or(JavaValue::NULL);
                    let scale = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    heap.set_field(r, "texCoords", arr);
                    heap.set_field(r, "texScale", JavaValue::Float(scale));
                    if let Some(bias_id) = args.get(3).and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(b))) = heap.get(bias_id) {
                            let bx = b.first().copied().unwrap_or(0.0);
                            let by = b.get(1).copied().unwrap_or(0.0);
                            heap.set_field(r, "texBiasU", JavaValue::Float(bx));
                            heap.set_field(r, "texBiasV", JavaValue::Float(by));
                        }
                    }
                    return Ok(None);
                }
                "getTexCoords" => return Ok(Some(heap.get_field(r, "texCoords"))),
                "setNormals" => {
                    if let Some(arr) = args.first() {
                        heap.set_field(r, "normals", *arr);
                    }
                    return Ok(None);
                }
                "getNormals" => return Ok(Some(heap.get_field(r, "normals"))),
                "setColors" => {
                    if let Some(arr) = args.first() {
                        heap.set_field(r, "colors", *arr);
                    }
                    return Ok(None);
                }
                "getColors" => return Ok(Some(heap.get_field(r, "colors"))),
                "setDefaultColor" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(-1);
                    heap.set_field(r, "defaultColor", JavaValue::Int(c));
                    return Ok(None);
                }
                "getDefaultColor" => {
                    let c = heap.get_field(r, "defaultColor").as_int().unwrap_or(-1);
                    return Ok(Some(JavaValue::Int(c)));
                }
                "getVertexCount" => {
                    let count = heap
                        .get_field(r, "positions")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|pid| heap.get_field(pid, "vertexCount").as_int().ok())
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(count)));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/TriangleStripArray"
            || cls == "javax/microedition/m3g/IndexBuffer"
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(first_arg) = args.first() {
                        match first_arg {
                            JavaValue::Int(first_idx) => {
                                heap.set_field(r, "firstIndex", JavaValue::Int(*first_idx));
                            }
                            JavaValue::Object(Some(indices_id)) => {
                                heap.set_field(
                                    r,
                                    "indices",
                                    JavaValue::Object(Some(*indices_id)),
                                );
                            }
                            _ => {}
                        }
                    }
                    if let Some(strips_arg) = args.get(1) {
                        heap.set_field(r, "stripLengths", *strips_arg);
                    }
                    return Ok(None);
                }
                "getIndexCount" => {
                    let count = heap
                        .get_field(r, "stripLengths")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|sid| match heap.get(sid) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => {
                                Some(v.iter().map(|&l| (l - 2).max(0) * 3).sum::<i32>())
                            }
                            _ => None,
                        })
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(count)));
                }
                "getIndices" => {
                    let out_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let strips = heap
                        .get_field(r, "stripLengths")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|sid| match heap.get(sid) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    let explicit_indices = heap
                        .get_field(r, "indices")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|iid| match heap.get(iid) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                            _ => None,
                        });
                    let first_index = heap.get_field(r, "firstIndex").as_int().unwrap_or(0);

                    let mut expanded = Vec::new();
                    let mut cursor = 0usize;
                    for strip_len in strips {
                        let sl = strip_len.max(0) as usize;
                        if sl >= 3 {
                            for i in 0..(sl - 2) {
                                let idx_at = |k: usize| -> i32 {
                                    if let Some(ref arr) = explicit_indices {
                                        arr.get(cursor + k).copied().unwrap_or(0)
                                    } else {
                                        first_index + (cursor + k) as i32
                                    }
                                };
                                if i % 2 == 0 {
                                    expanded.push(idx_at(i));
                                    expanded.push(idx_at(i + 1));
                                    expanded.push(idx_at(i + 2));
                                } else {
                                    expanded.push(idx_at(i + 1));
                                    expanded.push(idx_at(i));
                                    expanded.push(idx_at(i + 2));
                                }
                            }
                        }
                        cursor += sl;
                    }
                    if let Some(oid) = out_id {
                        if let Some(ObjectData::Array(ArrayData::Int(dst))) = heap.get_mut(oid) {
                            let n = dst.len().min(expanded.len());
                            dst[..n].copy_from_slice(&expanded[..n]);
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Image2D" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let fmt = args.first().and_then(|v| v.as_int().ok()).unwrap_or(99);
                    heap.set_field(r, "format", JavaValue::Int(fmt));
                    if args.len() == 2 {
                        if let Some(img_obj) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                            if let Some(img) = context.images.get(&img_obj) {
                                heap.set_field(r, "width", JavaValue::Int(img.width));
                                heap.set_field(r, "height", JavaValue::Int(img.height));
                            }
                            heap.set_field(r, "image", JavaValue::Object(Some(img_obj)));
                        }
                    } else if args.len() >= 3 {
                        let w = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(16).max(1);
                        let h = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(16).max(1);
                        heap.set_field(r, "width", JavaValue::Int(w));
                        heap.set_field(r, "height", JavaValue::Int(h));
                    }
                    return Ok(None);
                }
                "getWidth" => {
                    let w = heap.get_field(r, "width").as_int().unwrap_or(16);
                    return Ok(Some(JavaValue::Int(w)));
                }
                "getHeight" => {
                    let h = heap.get_field(r, "height").as_int().unwrap_or(16);
                    return Ok(Some(JavaValue::Int(h)));
                }
                "getFormat" => {
                    let f = heap.get_field(r, "format").as_int().unwrap_or(99);
                    return Ok(Some(JavaValue::Int(f)));
                }
                "set" | "setPalette" => return Ok(None),
                "isMutable" => return Ok(Some(JavaValue::Int(0))),
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Texture2D" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" | "setImage" => {
                    if let Some(img2d) = args.first() {
                        heap.set_field(r, "image2D", *img2d);
                    }
                    return Ok(None);
                }
                "getImage" => return Ok(Some(heap.get_field(r, "image2D"))),
                "setFiltering" => {
                    if let Some(lf) = args.first() {
                        heap.set_field(r, "levelFilter", *lf);
                    }
                    if let Some(imf) = args.get(1) {
                        heap.set_field(r, "imageFilter", *imf);
                    }
                    return Ok(None);
                }
                "getLevelFilter" => {
                    let v = heap.get_field(r, "levelFilter").as_int().unwrap_or(208);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "getImageFilter" => {
                    let v = heap.get_field(r, "imageFilter").as_int().unwrap_or(210);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "setWrapping" => {
                    if let Some(ws) = args.first() {
                        heap.set_field(r, "wrappingS", *ws);
                    }
                    if let Some(wt) = args.get(1) {
                        heap.set_field(r, "wrappingT", *wt);
                    }
                    return Ok(None);
                }
                "getWrappingS" => {
                    let v = heap.get_field(r, "wrappingS").as_int().unwrap_or(241);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "getWrappingT" => {
                    let v = heap.get_field(r, "wrappingT").as_int().unwrap_or(241);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "setBlending" => {
                    if let Some(b) = args.first() {
                        heap.set_field(r, "blending", *b);
                    }
                    return Ok(None);
                }
                "getBlending" => {
                    let v = heap.get_field(r, "blending").as_int().unwrap_or(226);
                    return Ok(Some(JavaValue::Int(v)));
                }
                "setBlendColor" => {
                    if let Some(c) = args.first() {
                        heap.set_field(r, "blendColor", *c);
                    }
                    return Ok(None);
                }
                "getBlendColor" => {
                    let v = heap.get_field(r, "blendColor").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(v)));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Appearance"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Appearance")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Ok(None);
                    }
                }
                "setTexture" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(tex) = args.get(1) {
                        if idx <= 0 {
                            heap.set_field(r, "texture0", *tex);
                        } else {
                            let key = format!("texture{}", idx);
                            heap.set_field(r, &key, *tex);
                        }
                    }
                    return Ok(None);
                }
                "getTexture" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if idx <= 0 {
                        return Ok(Some(heap.get_field(r, "texture0")));
                    }
                    let key = format!("texture{}", idx);
                    return Ok(Some(heap.get_field(r, &key)));
                }
                "setPolygonMode" => {
                    if let Some(pm) = args.first() {
                        heap.set_field(r, "polygonMode", *pm);
                    }
                    return Ok(None);
                }
                "getPolygonMode" => return Ok(Some(heap.get_field(r, "polygonMode"))),
                "setCompositingMode" => {
                    if let Some(cm) = args.first() {
                        heap.set_field(r, "compositingMode", *cm);
                    }
                    return Ok(None);
                }
                "getCompositingMode" => return Ok(Some(heap.get_field(r, "compositingMode"))),
                "setMaterial" => {
                    if let Some(m) = args.first() {
                        heap.set_field(r, "material", *m);
                    }
                    return Ok(None);
                }
                "getMaterial" => return Ok(Some(heap.get_field(r, "material"))),
                "setLayer" => {
                    if let Some(l) = args.first() {
                        heap.set_field(r, "layer", *l);
                    }
                    return Ok(None);
                }
                "getLayer" => {
                    let l = heap.get_field(r, "layer").as_int().unwrap_or(0);
                    return Ok(Some(JavaValue::Int(l)));
                }
                "setFog" => {
                    if let Some(f) = args.first() {
                        heap.set_field(r, "fog", *f);
                    }
                    return Ok(None);
                }
                "getFog" => return Ok(Some(heap.get_field(r, "fog"))),
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/PolygonMode" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "culling", JavaValue::Int(160)); // CULL_BACK
                    heap.set_field(r, "winding", JavaValue::Int(168)); // WINDING_CCW
                    heap.set_field(r, "shading", JavaValue::Int(165)); // SHADE_SMOOTH
                    heap.set_field(r, "perspectiveCorrection", JavaValue::Int(0));
                    return Ok(None);
                }
                "setCulling" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "culling", *v);
                    }
                    return Ok(None);
                }
                "getCulling" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "culling").as_int().unwrap_or(160),
                    )));
                }
                "setWinding" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "winding", *v);
                    }
                    return Ok(None);
                }
                "getWinding" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "winding").as_int().unwrap_or(168),
                    )));
                }
                "setShading" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "shading", *v);
                    }
                    return Ok(None);
                }
                "getShading" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "shading").as_int().unwrap_or(165),
                    )));
                }
                "setTwoSidedLightingEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "twoSidedLighting", *v);
                    }
                    return Ok(None);
                }
                "isTwoSidedLightingEnable" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "twoSidedLighting").as_int().unwrap_or(0),
                    )));
                }
                "setLocalCameraLightingEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "localCameraLighting", *v);
                    }
                    return Ok(None);
                }
                "isLocalCameraLightingEnable" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "localCameraLighting")
                            .as_int()
                            .unwrap_or(0),
                    )));
                }
                "setPerspectiveCorrectionEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "perspectiveCorrection", *v);
                    }
                    return Ok(None);
                }
                "isPerspectiveCorrectionEnable" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "perspectiveCorrection")
                            .as_int()
                            .unwrap_or(0),
                    )));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/CompositingMode" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "blending", JavaValue::Int(68)); // REPLACE
                    heap.set_field(r, "depthTest", JavaValue::Int(1));
                    heap.set_field(r, "depthWrite", JavaValue::Int(1));
                    heap.set_field(r, "colorWrite", JavaValue::Int(1));
                    heap.set_field(r, "alphaWrite", JavaValue::Int(1));
                    return Ok(None);
                }
                "setBlending" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "blending", *v);
                    }
                    return Ok(None);
                }
                "getBlending" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "blending").as_int().unwrap_or(68),
                    )));
                }
                "setAlphaThreshold" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "alphaThreshold", *v);
                    }
                    return Ok(None);
                }
                "getAlphaThreshold" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "alphaThreshold")
                            .as_float()
                            .unwrap_or(0.0),
                    )));
                }
                "setAlphaWriteEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "alphaWrite", *v);
                    }
                    return Ok(None);
                }
                "isAlphaWriteEnable" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "alphaWrite").as_int().unwrap_or(1),
                    )));
                }
                "setColorWriteEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "colorWrite", *v);
                    }
                    return Ok(None);
                }
                "isColorWriteEnable" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "colorWrite").as_int().unwrap_or(1),
                    )));
                }
                "setDepthTestEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "depthTest", *v);
                    }
                    return Ok(None);
                }
                "isDepthTestEnable" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "depthTest").as_int().unwrap_or(1),
                    )));
                }
                "setDepthWriteEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "depthWrite", *v);
                    }
                    return Ok(None);
                }
                "isDepthWriteEnable" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "depthWrite").as_int().unwrap_or(1),
                    )));
                }
                "setDepthOffset" => {
                    if let Some(f) = args.first() {
                        heap.set_field(r, "depthOffsetFactor", *f);
                    }
                    if let Some(u) = args.get(1) {
                        heap.set_field(r, "depthOffsetUnits", *u);
                    }
                    return Ok(None);
                }
                "getDepthOffsetFactor" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "depthOffsetFactor")
                            .as_float()
                            .unwrap_or(0.0),
                    )));
                }
                "getDepthOffsetUnits" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "depthOffsetUnits")
                            .as_float()
                            .unwrap_or(0.0),
                    )));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Material" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "shininess", JavaValue::Float(0.0));
                    heap.set_field(r, "vertexColorTracking", JavaValue::Int(0));
                    return Ok(None);
                }
                "setColor" => {
                    let targets = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let argb = args.get(1).copied().unwrap_or(JavaValue::Int(0));
                    heap.set_field(r, &format!("color_{}", targets), argb);
                    return Ok(None);
                }
                "getColor" => {
                    let target = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let val = heap.get_field(r, &format!("color_{}", target));
                    return Ok(Some(JavaValue::Int(val.as_int().unwrap_or(0))));
                }
                "setShininess" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "shininess", *v);
                    }
                    return Ok(None);
                }
                "getShininess" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "shininess").as_float().unwrap_or(0.0),
                    )));
                }
                "setVertexColorTrackingEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "vertexColorTracking", *v);
                    }
                    return Ok(None);
                }
                "isVertexColorTrackingEnable" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "vertexColorTracking")
                            .as_int()
                            .unwrap_or(0),
                    )));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Light" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "mode", JavaValue::Int(128)); // DIRECTIONAL
                    heap.set_field(r, "color", JavaValue::Int(0x00FFFFFF));
                    heap.set_field(r, "intensity", JavaValue::Float(1.0));
                    return Ok(None);
                }
                "setMode" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "mode", *v);
                    }
                    return Ok(None);
                }
                "getMode" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "mode").as_int().unwrap_or(128),
                    )));
                }
                "setColor" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "color", *v);
                    }
                    return Ok(None);
                }
                "getColor" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "color").as_int().unwrap_or(0x00FFFFFF),
                    )));
                }
                "setIntensity" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "intensity", *v);
                    }
                    return Ok(None);
                }
                "getIntensity" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "intensity").as_float().unwrap_or(1.0),
                    )));
                }
                "setAttenuation" => {
                    if let Some(c) = args.first() {
                        heap.set_field(r, "attenConst", *c);
                    }
                    if let Some(l) = args.get(1) {
                        heap.set_field(r, "attenLinear", *l);
                    }
                    if let Some(q) = args.get(2) {
                        heap.set_field(r, "attenQuad", *q);
                    }
                    return Ok(None);
                }
                "setSpotAngle" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "spotAngle", *v);
                    }
                    return Ok(None);
                }
                "getSpotAngle" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "spotAngle").as_float().unwrap_or(45.0),
                    )));
                }
                "setSpotExponent" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "spotExponent", *v);
                    }
                    return Ok(None);
                }
                "getSpotExponent" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "spotExponent").as_float().unwrap_or(0.0),
                    )));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Mesh"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Mesh")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/SkinnedMesh" | "javax/microedition/m3g/MorphingMesh"
                    ) {
                        if let Some(vb) = args.first() {
                            heap.set_field(r, "vertexBuffer", *vb);
                        }
                        if let Some(ib) = args.get(1) {
                            heap.set_field(r, "indexBuffer", *ib);
                        }
                        if let Some(ap) = args.get(2) {
                            heap.set_field(r, "appearance", *ap);
                        }
                        return Ok(None);
                    }
                }
                "getVertexBuffer" => return Ok(Some(heap.get_field(r, "vertexBuffer"))),
                "getIndexBuffer" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let ib_val = heap.get_field(r, "indexBuffer");
                    if let Ok(Some(ib_id)) = ib_val.as_object() {
                        if let Some(ObjectData::Array(ArrayData::Reference(vec))) = heap.get(ib_id)
                        {
                            if idx >= 0 && (idx as usize) < vec.len() {
                                return Ok(Some(JavaValue::Object(vec[idx as usize])));
                            }
                            return Ok(Some(JavaValue::NULL));
                        }
                    }
                    return Ok(Some(if idx == 0 { ib_val } else { JavaValue::NULL }));
                }
                "getAppearance" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let ap_val = heap.get_field(r, "appearance");
                    if let Ok(Some(ap_id)) = ap_val.as_object() {
                        if let Some(ObjectData::Array(ArrayData::Reference(vec))) = heap.get(ap_id)
                        {
                            if idx >= 0 && (idx as usize) < vec.len() {
                                return Ok(Some(JavaValue::Object(vec[idx as usize])));
                            }
                            return Ok(Some(JavaValue::NULL));
                        }
                    }
                    return Ok(Some(if idx == 0 { ap_val } else { JavaValue::NULL }));
                }
                "setAppearance" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(ap) = args.get(1) {
                        let ap_opt = ap.as_object().ok().flatten();
                        let cur_field = heap.get_field(r, "appearance");
                        if let Ok(Some(arr_id)) = cur_field.as_object() {
                            if let Some(ObjectData::Array(ArrayData::Reference(ref mut vec))) =
                                heap.get_mut(arr_id)
                            {
                                if idx >= 0 && (idx as usize) < vec.len() {
                                    vec[idx as usize] = ap_opt;
                                }
                                return Ok(None);
                            }
                        }
                        if idx <= 0 {
                            heap.set_field(r, "appearance", *ap);
                        }
                    }
                    return Ok(None);
                }
                "getSubmeshCount" => {
                    let count = heap
                        .get_field(r, "indexBuffer")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|ib_id| match heap.get(ib_id) {
                            Some(ObjectData::Array(ArrayData::Reference(vec))) => {
                                Some(vec.len() as i32)
                            }
                            _ => None,
                        })
                        .unwrap_or(1);
                    return Ok(Some(JavaValue::Int(count)));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Graphics3D" {
            match method_name {
                "getInstance" => {
                    let inst = heap.alloc_instance("javax/microedition/m3g/Graphics3D");
                    return Ok(Some(JavaValue::Object(Some(inst))));
                }
                "getProperties" => {
                    let ht = heap.alloc_instance("java/util/Hashtable");
                    let bool_props = [
                        ("supportAntialiasing", 1),
                        ("supportTrueColor", 1),
                        ("supportDithering", 1),
                        ("supportMipmapping", 0),
                        ("supportPerspectiveCorrection", 1),
                        ("supportLocalCameraLighting", 0),
                    ];
                    let int_props = [
                        ("maxLights", 8),
                        ("maxViewportWidth", 1024),
                        ("maxViewportHeight", 1024),
                        ("maxViewportDimension", 1024),
                        ("maxTextureDimension", 1024),
                        ("numTextureUnits", 2),
                        ("maxSpriteCropDimension", 1024),
                        ("maxTransformsPerVertex", 4),
                    ];
                    let mut keys = Vec::with_capacity(bool_props.len() + int_props.len());
                    let mut vals = Vec::with_capacity(bool_props.len() + int_props.len());
                    for &(k, v) in &bool_props {
                        let k_id = heap.alloc_string(k);
                        let b_id = heap.alloc_instance("java/lang/Boolean");
                        heap.set_field(b_id, "value", JavaValue::Int(v));
                        keys.push(Some(k_id));
                        vals.push(Some(b_id));
                    }
                    for &(k, v) in &int_props {
                        let k_id = heap.alloc_string(k);
                        let i_id = heap.alloc_instance("java/lang/Integer");
                        heap.set_field(i_id, "value", JavaValue::Int(v));
                        keys.push(Some(k_id));
                        vals.push(Some(i_id));
                    }
                    let keys_id = heap.alloc_array(ArrayData::Reference(keys));
                    let vals_id = heap.alloc_array(ArrayData::Reference(vals));
                    heap.set_field(ht, "keys", JavaValue::Object(Some(keys_id)));
                    heap.set_field(ht, "vals", JavaValue::Object(Some(vals_id)));
                    return Ok(Some(JavaValue::Object(Some(ht))));
                }
                "resetLights" => return Ok(None),
                "addLight" => return Ok(Some(JavaValue::Int(0))),
                "getHints" => return Ok(Some(JavaValue::Int(0))),
                "isDepthBufferEnabled" => return Ok(Some(JavaValue::Int(1))),
                "setDepthRange" => return Ok(None),
                "getViewportWidth" => {
                    return Ok(Some(JavaValue::Int(context.screen_width as i32)));
                }
                "getViewportHeight" => {
                    return Ok(Some(JavaValue::Int(context.screen_height as i32)));
                }
                "bindTarget" => {
                    let target_obj = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let mut bound = GraphicsTarget::Display;
                    if let Some(tid) = target_obj {
                        if let Some(gc) = context.graphics_contexts.get(&tid) {
                            bound = gc.target;
                        } else if context.images.contains_key(&tid) {
                            bound = GraphicsTarget::Image(tid);
                        } else if context.game_canvas_buffers.contains_key(&tid) {
                            bound = GraphicsTarget::GameCanvas(tid);
                        }
                    }
                    let (tw, th) = match bound {
                        GraphicsTarget::Image(iid) => context
                            .images
                            .get(&iid)
                            .map(|im| (im.width, im.height))
                            .unwrap_or((context.screen_width as i32, context.screen_height as i32)),
                        _ => (context.screen_width as i32, context.screen_height as i32),
                    };
                    context.renderer_3d.resize(tw, th);
                    context.renderer_3d.clear_depth();
                    context.m3g_bound_target = Some(bound);
                    return Ok(None);
                }
                "releaseTarget" => {
                    context.m3g_bound_target = None;
                    return Ok(None);
                }
                "setViewport" => {
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let w = args
                        .get(2)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(context.screen_width as i32);
                    let h = args
                        .get(3)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(context.screen_height as i32);
                    context.renderer_3d.set_viewport(x, y, w, h);
                    return Ok(None);
                }
                "setCamera" => {
                    if let Some(cam_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(&proj) = context.m3g_transforms.get(&cam_id) {
                            context.renderer_3d.camera_proj = proj;
                        }
                    }
                    if let Some(tr_id) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(&(mut view)) = context.m3g_transforms.get(&tr_id) {
                            view.invert();
                            context.renderer_3d.camera_view = view;
                        }
                    } else {
                        context.renderer_3d.camera_view = crate::m3d::Mat4::identity();
                    }
                    return Ok(None);
                }
                "clear" => {
                    let target = context
                        .m3g_bound_target
                        .unwrap_or(GraphicsTarget::Display);
                    let mut clear_depth = true;
                    let mut clear_color_rgba: Option<u32> = None;
                    if let Some(bg_obj) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let color_enabled = heap
                            .get_field(bg_obj, "colorClearEnable")
                            .as_int()
                            .unwrap_or(1)
                            != 0;
                        clear_depth = heap
                            .get_field(bg_obj, "depthClearEnable")
                            .as_int()
                            .unwrap_or(1)
                            != 0;
                        if color_enabled {
                            let argb =
                                heap.get_field(bg_obj, "color").as_int().unwrap_or(0) as u32;
                            if argb != 0 {
                                let a = ((argb >> 24) & 0xFF) as u8;
                                let r = ((argb >> 16) & 0xFF) as u8;
                                let g = ((argb >> 8) & 0xFF) as u8;
                                let b = (argb & 0xFF) as u8;
                                clear_color_rgba =
                                    Some(make_rgba(r, g, b, if a == 0 { 255 } else { a }));
                            }
                        }
                    }
                    if clear_depth {
                        context.renderer_3d.clear_depth();
                    }
                    if let Some(rgba) = clear_color_rgba {
                        let renderer_clone = context.renderer_3d.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            renderer_clone.clear_color(buf, rgba);
                        });
                    }
                    return Ok(None);
                }
                "render" => {
                    let target = context
                        .m3g_bound_target
                        .unwrap_or(GraphicsTarget::Display);

                    let render_vb_ib = |vb_id: ObjectId,
                                        ib_id: ObjectId,
                                        ap_id: Option<ObjectId>,
                                        model_mat: crate::m3d::Mat4,
                                        heap: &Heap,
                                        context: &mut VmContext| {
                        let pos_id = match heap
                            .get_field(vb_id, "positions")
                            .as_object()
                            .ok()
                            .flatten()
                        {
                            Some(id) => id,
                            None => return,
                        };
                        let v_count = heap
                            .get_field(pos_id, "vertexCount")
                            .as_int()
                            .unwrap_or(0) as usize;
                        if v_count == 0 {
                            return;
                        }
                        let pos_comps = heap
                            .get_field(pos_id, "componentCount")
                            .as_int()
                            .unwrap_or(3)
                            .max(1) as usize;
                        let pos_scale =
                            heap.get_field(vb_id, "posScale").as_float().unwrap_or(1.0);
                        let pos_bx = heap.get_field(vb_id, "posBiasX").as_float().unwrap_or(0.0);
                        let pos_by = heap.get_field(vb_id, "posBiasY").as_float().unwrap_or(0.0);
                        let pos_bz = heap.get_field(vb_id, "posBiasZ").as_float().unwrap_or(0.0);
                        let pos_data: Vec<f32> = heap
                            .get_field(pos_id, "data")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|did| match heap.get(did) {
                                Some(ObjectData::Array(ArrayData::Float(f))) => Some(f.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();

                        let tex_id = heap
                            .get_field(vb_id, "texCoords")
                            .as_object()
                            .ok()
                            .flatten();
                        let tex_scale =
                            heap.get_field(vb_id, "texScale").as_float().unwrap_or(1.0);
                        let tex_bu = heap.get_field(vb_id, "texBiasU").as_float().unwrap_or(0.0);
                        let tex_bv = heap.get_field(vb_id, "texBiasV").as_float().unwrap_or(0.0);
                        let (tex_comps, tex_data): (usize, Vec<f32>) = tex_id
                            .map(|tid| {
                                let c = heap
                                    .get_field(tid, "componentCount")
                                    .as_int()
                                    .unwrap_or(2)
                                    .max(1) as usize;
                                let d = heap
                                    .get_field(tid, "data")
                                    .as_object()
                                    .ok()
                                    .flatten()
                                    .and_then(|did| match heap.get(did) {
                                        Some(ObjectData::Array(ArrayData::Float(f))) => {
                                            Some(f.clone())
                                        }
                                        _ => None,
                                    })
                                    .unwrap_or_default();
                                (c, d)
                            })
                            .unwrap_or((2, Vec::new()));

                        let def_argb =
                            heap.get_field(vb_id, "defaultColor").as_int().unwrap_or(-1) as u32;
                        let da = ((def_argb >> 24) & 0xFF) as u8;
                        let dr = ((def_argb >> 16) & 0xFF) as u8;
                        let dg = ((def_argb >> 8) & 0xFF) as u8;
                        let db = (def_argb & 0xFF) as u8;
                        let def_rgba = make_rgba(dr, dg, db, if da == 0 { 255 } else { da });

                        let mut vertices = Vec::with_capacity(v_count);
                        for i in 0..v_count {
                            let pi = i * pos_comps;
                            let px = pos_data.get(pi).copied().unwrap_or(0.0) * pos_scale + pos_bx;
                            let py =
                                pos_data.get(pi + 1).copied().unwrap_or(0.0) * pos_scale + pos_by;
                            let pz = if pos_comps >= 3 {
                                pos_data.get(pi + 2).copied().unwrap_or(0.0) * pos_scale + pos_bz
                            } else {
                                pos_bz
                            };
                            let ti = i * tex_comps;
                            let u =
                                tex_data.get(ti).copied().unwrap_or(0.0) * tex_scale + tex_bu;
                            let v = tex_data.get(ti + 1).copied().unwrap_or(0.0) * tex_scale
                                + tex_bv;
                            vertices.push(crate::m3d::Vertex3D {
                                pos: [px, py, pz],
                                uv: [u, v],
                                color: def_rgba,
                            });
                        }

                        let strip_lengths: Vec<i32> = heap
                            .get_field(ib_id, "stripLengths")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|sid| match heap.get(sid) {
                                Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        let explicit_indices: Option<Vec<i32>> = heap
                            .get_field(ib_id, "indices")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|iid| match heap.get(iid) {
                                Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                                _ => None,
                            });
                        let mut cur_idx =
                            heap.get_field(ib_id, "firstIndex").as_int().unwrap_or(0).max(0)
                                as usize;

                        let tex_img: Option<Image> = ap_id
                            .and_then(|aid| heap.get_field(aid, "texture0").as_object().ok().flatten())
                            .and_then(|t2d| heap.get_field(t2d, "image2D").as_object().ok().flatten())
                            .and_then(|i2d| heap.get_field(i2d, "image").as_object().ok().flatten())
                            .and_then(|imid| context.images.get(&imid).cloned());

                        let mvp = context
                            .renderer_3d
                            .camera_proj
                            .mul(&context.renderer_3d.camera_view)
                            .mul(&model_mat);

                        let mut renderer = context.renderer_3d.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            for len in strip_lengths {
                                let len = len.max(0) as usize;
                                if len >= 3 {
                                    for j in 0..(len - 2) {
                                        let (i0, i1, i2) = if let Some(ref inds) = explicit_indices {
                                            let a = inds.get(cur_idx + j).copied().unwrap_or(0) as usize;
                                            let b =
                                                inds.get(cur_idx + j + 1).copied().unwrap_or(0) as usize;
                                            let c =
                                                inds.get(cur_idx + j + 2).copied().unwrap_or(0) as usize;
                                            if j % 2 == 0 { (a, b, c) } else { (b, a, c) }
                                        } else {
                                            let a = cur_idx + j;
                                            let b = cur_idx + j + 1;
                                            let c = cur_idx + j + 2;
                                            if j % 2 == 0 { (a, b, c) } else { (b, a, c) }
                                        };
                                        if i0 < vertices.len()
                                            && i1 < vertices.len()
                                            && i2 < vertices.len()
                                        {
                                            renderer.draw_triangle(
                                                buf,
                                                &vertices[i0],
                                                &vertices[i1],
                                                &vertices[i2],
                                                &mvp,
                                                tex_img.as_ref(),
                                                true,
                                                true,
                                                162,
                                                true,
                                            );
                                        }
                                    }
                                }
                                cur_idx += len;
                            }
                        });
                        context.renderer_3d = renderer;
                    };

                    if args.len() >= 3 {
                        let vb_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                        let ib_opt = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                        let ap_opt = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                        let tr_mat = args
                            .get(3)
                            .and_then(|v| v.as_object().ok())
                            .flatten()
                            .and_then(|tid| context.m3g_transforms.get(&tid).copied())
                            .unwrap_or_default();
                        if let (Some(vb_id), Some(ib_id)) = (vb_opt, ib_opt) {
                            render_vb_ib(vb_id, ib_id, ap_opt, tr_mat, heap, context);
                        }
                    } else if let Some(root_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let base_tr = args
                            .get(1)
                            .and_then(|v| v.as_object().ok())
                            .flatten()
                            .and_then(|tid| context.m3g_transforms.get(&tid).copied())
                            .unwrap_or_default();
                        let mut queue = vec![root_id];
                        let mut visited = std::collections::HashSet::new();
                        while let Some(node_id) = queue.pop() {
                            if !visited.insert(node_id) {
                                continue;
                            }
                            if let Some(children) = context.m3g_children.get(&node_id).cloned() {
                                for c in children {
                                    queue.push(c);
                                }
                            }
                            let vb_opt = heap
                                .get_field(node_id, "vertexBuffer")
                                .as_object()
                                .ok()
                                .flatten();
                            let ib_opt = heap
                                .get_field(node_id, "indexBuffer")
                                .as_object()
                                .ok()
                                .flatten();
                            let ap_opt = heap
                                .get_field(node_id, "appearance")
                                .as_object()
                                .ok()
                                .flatten();
                            if let (Some(vb_id), Some(ib_id)) = (vb_opt, ib_opt) {
                                let node_tr = context
                                    .m3g_transforms
                                    .get(&node_id)
                                    .copied()
                                    .unwrap_or_default();
                                let world_tr = base_tr.mul(&node_tr);
                                let submeshes: Option<Vec<(ObjectId, Option<ObjectId>)>> =
                                    if let Some(ObjectData::Array(ArrayData::Reference(ib_arr))) =
                                        heap.get(ib_id)
                                    {
                                        let ap_arr = ap_opt.and_then(|aid| match heap.get(aid) {
                                            Some(ObjectData::Array(ArrayData::Reference(v))) => {
                                                Some(v.as_slice())
                                            }
                                            _ => None,
                                        });
                                        Some(
                                            ib_arr
                                                .iter()
                                                .enumerate()
                                                .filter_map(|(i, sub_ib_opt)| {
                                                    sub_ib_opt.map(|sub_ib| {
                                                        let sub_ap = ap_arr
                                                            .and_then(|v| {
                                                                v.get(i).copied().flatten()
                                                            })
                                                            .or_else(|| {
                                                                if ap_arr.is_none() {
                                                                    ap_opt
                                                                } else {
                                                                    None
                                                                }
                                                            });
                                                        (sub_ib, sub_ap)
                                                    })
                                                })
                                                .collect(),
                                        )
                                    } else {
                                        None
                                    };
                                if let Some(pairs) = submeshes {
                                    for (sub_ib, sub_ap) in pairs {
                                        render_vb_ib(
                                            vb_id,
                                            sub_ib,
                                            sub_ap,
                                            world_tr,
                                            heap,
                                            context,
                                        );
                                    }
                                } else {
                                    render_vb_ib(vb_id, ib_id, ap_opt, world_tr, heap, context);
                                }
                            }
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        // MascotCapsule Micro3D v3 (com/mascotcapsule/micro3d/v3/*)
        if cls == "com/mascotcapsule/micro3d/v3/Util3D" {
            match method_name {
                "sin" => {
                    let a = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(crate::m3d::MascotUtil3D::sin(a))));
                }
                "cos" => {
                    let a = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(crate::m3d::MascotUtil3D::cos(a))));
                }
                "sqrt" => {
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    return Ok(Some(JavaValue::Int(crate::m3d::MascotUtil3D::sqrt(x))));
                }
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/Vector3D" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if args.len() >= 3 {
                        let x = args[0].as_int().unwrap_or(0);
                        let y = args[1].as_int().unwrap_or(0);
                        let z = args[2].as_int().unwrap_or(0);
                        heap.set_field(r, "x", JavaValue::Int(x));
                        heap.set_field(r, "y", JavaValue::Int(y));
                        heap.set_field(r, "z", JavaValue::Int(z));
                    } else if let Some(other_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let x = heap.get_field(other_id, "x").as_int().unwrap_or(0);
                        let y = heap.get_field(other_id, "y").as_int().unwrap_or(0);
                        let z = heap.get_field(other_id, "z").as_int().unwrap_or(0);
                        heap.set_field(r, "x", JavaValue::Int(x));
                        heap.set_field(r, "y", JavaValue::Int(y));
                        heap.set_field(r, "z", JavaValue::Int(z));
                    }
                    return Ok(None);
                }
                "getX" => return Ok(Some(heap.get_field(r, "x"))),
                "getY" => return Ok(Some(heap.get_field(r, "y"))),
                "getZ" => return Ok(Some(heap.get_field(r, "z"))),
                "setX" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "x", *v);
                    }
                    return Ok(None);
                }
                "setY" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "y", *v);
                    }
                    return Ok(None);
                }
                "setZ" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "z", *v);
                    }
                    return Ok(None);
                }
                "set" => {
                    if args.len() >= 3 {
                        heap.set_field(r, "x", args[0]);
                        heap.set_field(r, "y", args[1]);
                        heap.set_field(r, "z", args[2]);
                    } else if let Some(other_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let x = heap.get_field(other_id, "x");
                        let y = heap.get_field(other_id, "y");
                        let z = heap.get_field(other_id, "z");
                        heap.set_field(r, "x", x);
                        heap.set_field(r, "y", y);
                        heap.set_field(r, "z", z);
                    }
                    return Ok(None);
                }
                "unit" => {
                    let x = heap.get_field(r, "x").as_int().unwrap_or(0) as f64;
                    let y = heap.get_field(r, "y").as_int().unwrap_or(0) as f64;
                    let z = heap.get_field(r, "z").as_int().unwrap_or(0) as f64;
                    let len = (x * x + y * y + z * z).sqrt();
                    if len > 1e-6 {
                        heap.set_field(r, "x", JavaValue::Int(((x * 4096.0) / len).round() as i32));
                        heap.set_field(r, "y", JavaValue::Int(((y * 4096.0) / len).round() as i32));
                        heap.set_field(r, "z", JavaValue::Int(((z * 4096.0) / len).round() as i32));
                    }
                    return Ok(None);
                }
                "innerProduct" => {
                    if args.len() == 2 {
                        let a = args[0].as_object().ok().flatten().unwrap_or(r);
                        let b = args[1].as_object().ok().flatten().unwrap_or(r);
                        let ax = heap.get_field(a, "x").as_int().unwrap_or(0) as i64;
                        let ay = heap.get_field(a, "y").as_int().unwrap_or(0) as i64;
                        let az = heap.get_field(a, "z").as_int().unwrap_or(0) as i64;
                        let bx = heap.get_field(b, "x").as_int().unwrap_or(0) as i64;
                        let by = heap.get_field(b, "y").as_int().unwrap_or(0) as i64;
                        let bz = heap.get_field(b, "z").as_int().unwrap_or(0) as i64;
                        return Ok(Some(JavaValue::Int((ax * bx + ay * by + az * bz) as i32)));
                    } else if let Some(b) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let ax = heap.get_field(r, "x").as_int().unwrap_or(0) as i64;
                        let ay = heap.get_field(r, "y").as_int().unwrap_or(0) as i64;
                        let az = heap.get_field(r, "z").as_int().unwrap_or(0) as i64;
                        let bx = heap.get_field(b, "x").as_int().unwrap_or(0) as i64;
                        let by = heap.get_field(b, "y").as_int().unwrap_or(0) as i64;
                        let bz = heap.get_field(b, "z").as_int().unwrap_or(0) as i64;
                        return Ok(Some(JavaValue::Int((ax * bx + ay * by + az * bz) as i32)));
                    }
                    return Ok(Some(JavaValue::Int(0)));
                }
                "outerProduct" => {
                    let (a, b) = if args.len() >= 2 {
                        (
                            args[0].as_object().ok().flatten().unwrap_or(r),
                            args[1].as_object().ok().flatten().unwrap_or(r),
                        )
                    } else {
                        (
                            r,
                            args.first()
                                .and_then(|v| v.as_object().ok())
                                .flatten()
                                .unwrap_or(r),
                        )
                    };
                    let ax = heap.get_field(a, "x").as_int().unwrap_or(0) as i64;
                    let ay = heap.get_field(a, "y").as_int().unwrap_or(0) as i64;
                    let az = heap.get_field(a, "z").as_int().unwrap_or(0) as i64;
                    let bx = heap.get_field(b, "x").as_int().unwrap_or(0) as i64;
                    let by = heap.get_field(b, "y").as_int().unwrap_or(0) as i64;
                    let bz = heap.get_field(b, "z").as_int().unwrap_or(0) as i64;
                    heap.set_field(r, "x", JavaValue::Int((ay * bz - az * by) as i32));
                    heap.set_field(r, "y", JavaValue::Int((az * bx - ax * bz) as i32));
                    heap.set_field(r, "z", JavaValue::Int((ax * by - ay * bx) as i32));
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/AffineTrans" {
            let r = receiver.unwrap_or(ObjectId(0));
            let init_identity = |id: ObjectId, heap: &mut Heap| {
                heap.set_field(id, "m00", JavaValue::Int(4096));
                heap.set_field(id, "m01", JavaValue::Int(0));
                heap.set_field(id, "m02", JavaValue::Int(0));
                heap.set_field(id, "m03", JavaValue::Int(0));
                heap.set_field(id, "m10", JavaValue::Int(0));
                heap.set_field(id, "m11", JavaValue::Int(4096));
                heap.set_field(id, "m12", JavaValue::Int(0));
                heap.set_field(id, "m13", JavaValue::Int(0));
                heap.set_field(id, "m20", JavaValue::Int(0));
                heap.set_field(id, "m21", JavaValue::Int(0));
                heap.set_field(id, "m22", JavaValue::Int(4096));
                heap.set_field(id, "m23", JavaValue::Int(0));
            };
            match method_name {
                "<init>" | "setIdentity" => {
                    init_identity(r, heap);
                    return Ok(None);
                }
                "transform" | "transPoint" => {
                    if let Some(v_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let vx = heap.get_field(v_id, "x").as_int().unwrap_or(0) as i64;
                        let vy = heap.get_field(v_id, "y").as_int().unwrap_or(0) as i64;
                        let vz = heap.get_field(v_id, "z").as_int().unwrap_or(0) as i64;
                        let m00 = heap.get_field(r, "m00").as_int().unwrap_or(4096) as i64;
                        let m01 = heap.get_field(r, "m01").as_int().unwrap_or(0) as i64;
                        let m02 = heap.get_field(r, "m02").as_int().unwrap_or(0) as i64;
                        let m03 = heap.get_field(r, "m03").as_int().unwrap_or(0) as i64;
                        let m10 = heap.get_field(r, "m10").as_int().unwrap_or(0) as i64;
                        let m11 = heap.get_field(r, "m11").as_int().unwrap_or(4096) as i64;
                        let m12 = heap.get_field(r, "m12").as_int().unwrap_or(0) as i64;
                        let m13 = heap.get_field(r, "m13").as_int().unwrap_or(0) as i64;
                        let m20 = heap.get_field(r, "m20").as_int().unwrap_or(0) as i64;
                        let m21 = heap.get_field(r, "m21").as_int().unwrap_or(0) as i64;
                        let m22 = heap.get_field(r, "m22").as_int().unwrap_or(4096) as i64;
                        let m23 = heap.get_field(r, "m23").as_int().unwrap_or(0) as i64;
                        let ox = ((m00 * vx + m01 * vy + m02 * vz + 2048) >> 12) + m03;
                        let oy = ((m10 * vx + m11 * vy + m12 * vz + 2048) >> 12) + m13;
                        let oz = ((m20 * vx + m21 * vy + m22 * vz + 2048) >> 12) + m23;
                        let out_id = args
                            .get(1)
                            .and_then(|v| v.as_object().ok())
                            .flatten()
                            .unwrap_or_else(|| {
                                heap.alloc_instance("com/mascotcapsule/micro3d/v3/Vector3D")
                            });
                        heap.set_field(out_id, "x", JavaValue::Int(ox as i32));
                        heap.set_field(out_id, "y", JavaValue::Int(oy as i32));
                        heap.set_field(out_id, "z", JavaValue::Int(oz as i32));
                        return Ok(Some(JavaValue::Object(Some(out_id))));
                    }
                    let out_id = heap.alloc_instance("com/mascotcapsule/micro3d/v3/Vector3D");
                    return Ok(Some(JavaValue::Object(Some(out_id))));
                }
                "rotationX" | "setRotationX" => {
                    let a = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = crate::m3d::MascotUtil3D::sin(a);
                    let c = crate::m3d::MascotUtil3D::cos(a);
                    init_identity(r, heap);
                    heap.set_field(r, "m11", JavaValue::Int(c));
                    heap.set_field(r, "m12", JavaValue::Int(-s));
                    heap.set_field(r, "m21", JavaValue::Int(s));
                    heap.set_field(r, "m22", JavaValue::Int(c));
                    return Ok(None);
                }
                "rotationY" | "setRotationY" => {
                    let a = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = crate::m3d::MascotUtil3D::sin(a);
                    let c = crate::m3d::MascotUtil3D::cos(a);
                    init_identity(r, heap);
                    heap.set_field(r, "m00", JavaValue::Int(c));
                    heap.set_field(r, "m02", JavaValue::Int(s));
                    heap.set_field(r, "m20", JavaValue::Int(-s));
                    heap.set_field(r, "m22", JavaValue::Int(c));
                    return Ok(None);
                }
                "rotationZ" | "setRotationZ" => {
                    let a = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = crate::m3d::MascotUtil3D::sin(a);
                    let c = crate::m3d::MascotUtil3D::cos(a);
                    init_identity(r, heap);
                    heap.set_field(r, "m00", JavaValue::Int(c));
                    heap.set_field(r, "m01", JavaValue::Int(-s));
                    heap.set_field(r, "m10", JavaValue::Int(s));
                    heap.set_field(r, "m11", JavaValue::Int(c));
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Node"
            || cls == "javax/microedition/m3g/Transformable"
            || cls == "javax/microedition/m3g/Object3D"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Node")
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Transformable")
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Object3D")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Ok(None);
                    }
                }
                "getParent" => {
                    if let Some(rec) = receiver {
                        for (&parent, children) in &context.m3g_children {
                            if children.contains(&rec) {
                                return Ok(Some(JavaValue::Object(Some(parent))));
                            }
                        }
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "setRenderingEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "renderingEnable", *v);
                    }
                    return Ok(None);
                }
                "isRenderingEnable" | "isRenderingEnabled" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "renderingEnable").as_int().unwrap_or(1),
                    )));
                }
                "setPickingEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "pickingEnable", *v);
                    }
                    return Ok(None);
                }
                "isPickingEnable" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "pickingEnable").as_int().unwrap_or(1),
                    )));
                }
                "setScope" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "scope", *v);
                    }
                    return Ok(None);
                }
                "getScope" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "scope").as_int().unwrap_or(-1),
                    )));
                }
                "setAlphaFactor" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "alphaFactor", *v);
                    }
                    return Ok(None);
                }
                "getAlphaFactor" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "alphaFactor").as_float().unwrap_or(1.0),
                    )));
                }
                "setTranslation" => {
                    let tx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ty = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let tz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let entry = context.m3g_transforms.entry(r).or_default();
                    entry.m[3] = tx;
                    entry.m[7] = ty;
                    entry.m[11] = tz;
                    return Ok(None);
                }
                "translate" => {
                    let tx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ty = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let tz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_translate(tx, ty, tz);
                    return Ok(None);
                }
                "getTranslation" => {
                    let mat = context.m3g_transforms.get(&r).copied().unwrap_or_default();
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            if f.len() >= 3 {
                                f[0] = mat.m[3];
                                f[1] = mat.m[7];
                                f[2] = mat.m[11];
                            }
                        }
                    }
                    return Ok(None);
                }
                "setScale" => {
                    let sx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sy = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let entry = context.m3g_transforms.entry(r).or_default();
                    let tx = entry.m[3];
                    let ty = entry.m[7];
                    let tz = entry.m[11];
                    *entry = crate::m3d::Mat4::identity();
                    entry.post_translate(tx, ty, tz);
                    entry.post_scale(sx, sy, sz);
                    return Ok(None);
                }
                "scale" => {
                    let sx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sy = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_scale(sx, sy, sz);
                    return Ok(None);
                }
                "setOrientation" => {
                    let ang = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ax = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ay = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let az = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let entry = context.m3g_transforms.entry(r).or_default();
                    let tx = entry.m[3];
                    let ty = entry.m[7];
                    let tz = entry.m[11];
                    *entry = crate::m3d::Mat4::identity();
                    entry.post_translate(tx, ty, tz);
                    entry.post_rotate(ang, ax, ay, az);
                    return Ok(None);
                }
                "postRotate" | "preRotate" => {
                    let ang = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ax = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ay = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let az = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_rotate(ang, ax, ay, az);
                    return Ok(None);
                }
                "setTransform" => {
                    if let Some(tid) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let mat = context.m3g_transforms.get(&tid).copied().unwrap_or_default();
                        context.m3g_transforms.insert(r, mat);
                    }
                    return Ok(None);
                }
                "getTransform" | "getCompositeTransform" => {
                    let mat = context.m3g_transforms.get(&r).copied().unwrap_or_default();
                    if let Some(tid) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        context.m3g_transforms.insert(tid, mat);
                    }
                    return Ok(None);
                }
                "getTransformTo" => {
                    if let Some(tid) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                        let mat = context.m3g_transforms.get(&r).copied().unwrap_or_default();
                        context.m3g_transforms.insert(tid, mat);
                    }
                    return Ok(Some(JavaValue::Int(1)));
                }
                "setUserID" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "userID", *v);
                    }
                    return Ok(None);
                }
                "getUserID" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "userID").as_int().unwrap_or(0),
                    )));
                }
                "setUserObject" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "userObject", *v);
                    }
                    return Ok(None);
                }
                "getUserObject" => return Ok(Some(heap.get_field(r, "userObject"))),
                "animate" => return Ok(Some(JavaValue::Int(0))),
                "find" => {
                    let target_uid = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(start_id) = receiver {
                        let mut visited = std::collections::HashSet::new();
                        let mut queue = std::collections::VecDeque::new();
                        queue.push_back(start_id);
                        while let Some(curr) = queue.pop_front() {
                            if !visited.insert(curr) {
                                continue;
                            }
                            if heap.get_field(curr, "userID").as_int() == Ok(target_uid) {
                                return Ok(Some(JavaValue::Object(Some(curr))));
                            }
                            if let Some(children) = context.m3g_children.get(&curr) {
                                for &c in children {
                                    queue.push_back(c);
                                }
                            }
                            for fname in [
                                "activeCamera",
                                "background",
                                "appearance",
                                "material",
                                "vertexBuffer",
                                "indexBuffer",
                                "texture0",
                                "image",
                                "image2D",
                                "fog",
                                "compositingMode",
                                "polygonMode",
                            ] {
                                if let Some(oid) =
                                    heap.get_field(curr, fname).as_object().ok().flatten()
                                {
                                    queue.push_back(oid);
                                }
                            }
                        }
                    }
                    return Ok(Some(JavaValue::NULL));
                }
                "setAlignment" | "align" | "addAnimationTrack" | "removeAnimationTrack" => {
                    return Ok(None);
                }
                "getAnimationTrack" => return Ok(Some(JavaValue::NULL)),
                "getAnimationTrackCount" => return Ok(Some(JavaValue::Int(0))),
                "getOrientation" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            if f.len() >= 4 {
                                f[0] = 0.0;
                                f[1] = 0.0;
                                f[2] = 0.0;
                                f[3] = 1.0;
                            }
                        }
                    }
                    return Ok(None);
                }
                "getReferences" => {
                    let mut refs: Vec<ObjectId> = Vec::new();
                    if let Some(children) = context.m3g_children.get(&r) {
                        refs.extend(children.iter().copied());
                    }
                    for fname in [
                        "background",
                        "activeCamera",
                        "vertexBuffer",
                        "appearance",
                        "material",
                        "compositingMode",
                        "polygonMode",
                        "image",
                    ] {
                        if let Some(oid) = heap.get_field(r, fname).as_object().ok().flatten() {
                            if !refs.contains(&oid) {
                                refs.push(oid);
                            }
                        }
                    }
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Reference(arr))) =
                            heap.get_mut(arr_id)
                        {
                            for (i, &oid) in refs.iter().enumerate().take(arr.len()) {
                                arr[i] = Some(oid);
                            }
                        }
                    }
                    return Ok(Some(JavaValue::Int(refs.len() as i32)));
                }
                "duplicate" => {
                    let (dup_cls, orig_fields) =
                        if let Some(ObjectData::Instance(inst)) = heap.get(r) {
                            (inst.class_name.clone(), Some(inst.fields.clone()))
                        } else {
                            (cls.clone(), None)
                        };
                    let dup_id = heap.alloc_instance(&dup_cls);
                    if let Some(fields) = orig_fields {
                        if let Some(ObjectData::Instance(dup_inst)) = heap.get_mut(dup_id) {
                            dup_inst.fields = fields;
                        }
                    }
                    if let Some(mat) = context.m3g_transforms.get(&r).copied() {
                        context.m3g_transforms.insert(dup_id, mat);
                    }
                    if let Some(children) = context.m3g_children.get(&r).cloned() {
                        context.m3g_children.insert(dup_id, children);
                    }
                    return Ok(Some(JavaValue::Object(Some(dup_id))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Fog"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Fog")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "mode", JavaValue::Int(81)); // LINEAR
                    heap.set_field(r, "near", JavaValue::Float(0.0));
                    heap.set_field(r, "far", JavaValue::Float(1.0));
                    heap.set_field(r, "density", JavaValue::Float(1.0));
                    heap.set_field(r, "color", JavaValue::Int(0));
                    return Ok(None);
                }
                "setColor" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "color", *v);
                    }
                    return Ok(None);
                }
                "getColor" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "color").as_int().unwrap_or(0),
                    )));
                }
                "setMode" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "mode", *v);
                    }
                    return Ok(None);
                }
                "getMode" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "mode").as_int().unwrap_or(81),
                    )));
                }
                "setDensity" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "density", *v);
                    }
                    return Ok(None);
                }
                "getDensity" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "density").as_float().unwrap_or(1.0),
                    )));
                }
                "setLinear" => {
                    if let Some(n) = args.first() {
                        heap.set_field(r, "near", *n);
                    }
                    if let Some(f) = args.get(1) {
                        heap.set_field(r, "far", *f);
                    }
                    return Ok(None);
                }
                "getNearDistance" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "near").as_float().unwrap_or(0.0),
                    )));
                }
                "getFarDistance" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "far").as_float().unwrap_or(1.0),
                    )));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/MorphingMesh"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/MorphingMesh")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "vertexBuffer", *v);
                    }
                    if let Some(v) = args.get(1) {
                        heap.set_field(r, "targets", *v);
                    }
                    if let Some(v) = args.get(2) {
                        heap.set_field(r, "indexBuffer", *v);
                    }
                    if let Some(v) = args.get(3) {
                        heap.set_field(r, "appearance", *v);
                    }
                    return Ok(None);
                }
                "getMorphTargetCount" => {
                    let count = heap
                        .get_field(r, "targets")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_array())
                        .map(|a| a.len() as i32)
                        .unwrap_or(0);
                    return Ok(Some(JavaValue::Int(count)));
                }
                "getMorphTarget" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let target = heap
                        .get_field(r, "targets")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get(id))
                        .and_then(|o| match o {
                            ObjectData::Array(ArrayData::Reference(v)) => v.get(idx).copied().flatten(),
                            _ => None,
                        });
                    return Ok(Some(JavaValue::Object(target)));
                }
                "setWeights" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "weights", *v);
                    }
                    return Ok(None);
                }
                "getWeights" => {
                    let dst_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let src_vals = heap
                        .get_field(r, "weights")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get(id))
                        .and_then(|o| match o {
                            ObjectData::Array(ArrayData::Float(v)) => Some(v.clone()),
                            _ => None,
                        });
                    if let (Some(did), Some(src)) = (dst_id, src_vals) {
                        if let Some(ObjectData::Array(ArrayData::Float(dst))) = heap.get_mut(did) {
                            let n = dst.len().min(src.len());
                            dst[..n].copy_from_slice(&src[..n]);
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/SkinnedMesh"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/SkinnedMesh")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "vertexBuffer", *v);
                    }
                    if let Some(v) = args.get(1) {
                        heap.set_field(r, "indexBuffer", *v);
                    }
                    if let Some(v) = args.get(2) {
                        heap.set_field(r, "appearance", *v);
                    }
                    if let Some(v) = args.get(3) {
                        heap.set_field(r, "skeleton", *v);
                    }
                    return Ok(None);
                }
                "getSkeleton" => {
                    return Ok(Some(heap.get_field(r, "skeleton")));
                }
                "addTransform" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "lastBone", *v);
                    }
                    return Ok(None);
                }
                "getBoneVertices" => {
                    return Ok(Some(JavaValue::Int(0)));
                }
                "getBoneTransform" => {
                    if let Some(tid) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                        context.m3g_transforms.entry(tid).or_insert_with(crate::m3d::Mat4::identity);
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/AnimationController" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "weight", JavaValue::Float(1.0));
                    heap.set_field(r, "speed", JavaValue::Float(1.0));
                    heap.set_field(r, "refSeqTime", JavaValue::Float(0.0));
                    heap.set_field(r, "refWorldTime", JavaValue::Int(0));
                    heap.set_field(r, "activeStart", JavaValue::Int(0));
                    heap.set_field(r, "activeEnd", JavaValue::Int(0));
                    return Ok(None);
                }
                "setActiveInterval" => {
                    let start = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let end = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(r, "activeStart", JavaValue::Int(start));
                    heap.set_field(r, "activeEnd", JavaValue::Int(end));
                    return Ok(None);
                }
                "getActiveIntervalStart" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "activeStart").as_int().unwrap_or(0),
                    )));
                }
                "getActiveIntervalEnd" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "activeEnd").as_int().unwrap_or(0),
                    )));
                }
                "setWeight" => {
                    let w = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    heap.set_field(r, "weight", JavaValue::Float(w));
                    return Ok(None);
                }
                "getWeight" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "weight").as_float().unwrap_or(1.0),
                    )));
                }
                "setSpeed" => {
                    let speed = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let world_time = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let cur_speed = heap.get_field(r, "speed").as_float().unwrap_or(1.0);
                    let ref_seq = heap.get_field(r, "refSeqTime").as_float().unwrap_or(0.0);
                    let ref_world = heap.get_field(r, "refWorldTime").as_int().unwrap_or(0);
                    let new_seq = ref_seq + cur_speed * ((world_time - ref_world) as f32);
                    heap.set_field(r, "refSeqTime", JavaValue::Float(new_seq));
                    heap.set_field(r, "refWorldTime", JavaValue::Int(world_time));
                    heap.set_field(r, "speed", JavaValue::Float(speed));
                    return Ok(None);
                }
                "getSpeed" => {
                    return Ok(Some(JavaValue::Float(
                        heap.get_field(r, "speed").as_float().unwrap_or(1.0),
                    )));
                }
                "setPosition" => {
                    let seq_time = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let world_time = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(r, "refSeqTime", JavaValue::Float(seq_time));
                    heap.set_field(r, "refWorldTime", JavaValue::Int(world_time));
                    return Ok(None);
                }
                "getPosition" => {
                    let world_time = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let speed = heap.get_field(r, "speed").as_float().unwrap_or(1.0);
                    let ref_seq = heap.get_field(r, "refSeqTime").as_float().unwrap_or(0.0);
                    let ref_world = heap.get_field(r, "refWorldTime").as_int().unwrap_or(0);
                    let pos = ref_seq + speed * ((world_time - ref_world) as f32);
                    return Ok(Some(JavaValue::Float(pos)));
                }
                "getRefWorldTime" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "refWorldTime").as_int().unwrap_or(0),
                    )));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/AnimationTrack" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "sequence", *v);
                    }
                    if let Some(v) = args.get(1) {
                        heap.set_field(r, "property", *v);
                    }
                    return Ok(None);
                }
                "setController" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "controller", *v);
                    }
                    return Ok(None);
                }
                "getController" => {
                    return Ok(Some(heap.get_field(r, "controller")));
                }
                "getKeyframeSequence" => {
                    return Ok(Some(heap.get_field(r, "sequence")));
                }
                "getTargetProperty" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "property").as_int().unwrap_or(0),
                    )));
                }
                _ => {}
            }
        }

        // 28. CLDC 1.1 WeakReference, OutputStreamWriter & MIDP 2.0 CustomItem
        if cls == "java/lang/ref/WeakReference" || cls == "java/lang/ref/Reference" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let referent = args.first().copied().unwrap_or(JavaValue::Object(None));
                    heap.set_field(r, "referent", referent);
                    return Ok(None);
                }
                "get" => {
                    return Ok(Some(heap.get_field(r, "referent")));
                }
                "clear" => {
                    heap.set_field(r, "referent", JavaValue::Object(None));
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "java/io/OutputStreamWriter" || cls == "java/io/Writer" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(out) = args.first() {
                        heap.set_field(r, "out", *out);
                    }
                    return Ok(None);
                }
                "write" => {
                    let out_id = heap.get_field(r, "out").as_object().ok().flatten();
                    if descriptor.starts_with("(I)") {
                        let ch = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                        let mut buf = [0u8; 4];
                        let s = char::from_u32(ch as u32)
                            .map(|c| c.encode_utf8(&mut buf).as_bytes())
                            .unwrap_or(&[]);
                        let bytes: Vec<i8> = s.iter().map(|&b| b as i8).collect();
                        Self::output_stream_write_bytes(heap, out_id, &bytes);
                    } else if descriptor.starts_with("(Ljava/lang/String;") {
                        let s = args
                            .first()
                            .and_then(|v| v.as_object().ok())
                            .flatten()
                            .and_then(|sid| heap.get_string_utf8(sid))
                            .unwrap_or_default();
                        let slice: String = if args.len() >= 3 {
                            let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                            let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                            s.chars().skip(off).take(len).collect()
                        } else {
                            s
                        };
                        let bytes: Vec<i8> = slice.as_bytes().iter().map(|&b| b as i8).collect();
                        Self::output_stream_write_bytes(heap, out_id, &bytes);
                    } else if descriptor.starts_with("([C") {
                        let chars = args
                            .first()
                            .and_then(|v| v.as_object().ok())
                            .flatten()
                            .and_then(|cid| heap.get(cid))
                            .and_then(|o| match o {
                                ObjectData::Array(ArrayData::Char(v)) => Some(v.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        let (off, len) = if args.len() >= 3 {
                            let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                            let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                            (off.min(chars.len()), len.min(chars.len().saturating_sub(off)))
                        } else {
                            (0, chars.len())
                        };
                        let text = String::from_utf16_lossy(&chars[off..off + len]);
                        let bytes: Vec<i8> = text.as_bytes().iter().map(|&b| b as i8).collect();
                        Self::output_stream_write_bytes(heap, out_id, &bytes);
                    }
                    return Ok(None);
                }
                "flush" | "close" => {
                    let out_id = heap.get_field(r, "out").as_object().ok().flatten();
                    if let Some(oid) = out_id {
                        let vfs_path = heap
                            .get_field(oid, "vfs_path")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|sid| heap.get_string_utf8(sid));
                        if let Some(path) = vfs_path {
                            let bytes = heap
                                .get_field(oid, "buf")
                                .as_object()
                                .ok()
                                .flatten()
                                .and_then(|bid| heap.get(bid))
                                .and_then(|obj| match obj {
                                    ObjectData::Array(ArrayData::Byte(b)) => {
                                        Some(b.iter().map(|&x| x as u8).collect::<Vec<u8>>())
                                    }
                                    _ => None,
                                })
                                .unwrap_or_default();
                            context
                                .virtual_fs
                                .insert(path, crate::bridge::context::VirtualFsEntry::File(bytes));
                        }
                    }
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/CustomItem" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(label) = args.first() {
                        heap.set_field(r, "label", *label);
                    }
                    return Ok(None);
                }
                "getMinContentWidth" | "getPrefContentWidth" => {
                    return Ok(Some(JavaValue::Int(context.screen_width.min(120) as i32)));
                }
                "getMinContentHeight" | "getPrefContentHeight" => {
                    return Ok(Some(JavaValue::Int(24)));
                }
                "paint" | "repaint" | "invalidate" => {
                    context.repaint_requested = true;
                    return Ok(None);
                }
                "getInteractionModes" => {
                    return Ok(Some(JavaValue::Int(0x1F)));
                }
                "getGameAction" => {
                    let kc = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let action = match kc {
                        -1 | 50 => 1,
                        -2 | 56 => 6,
                        -3 | 52 => 2,
                        -4 | 54 => 5,
                        -5 | 53 => 8,
                        _ => 0,
                    };
                    return Ok(Some(JavaValue::Int(action)));
                }
                _ => {}
            }
        }

        // 29. MascotCapsule Micro3D v3 dedicated classes
        if cls == "com/mascotcapsule/micro3d/v3/Graphics3D" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "bound", JavaValue::Int(0));
                    return Ok(None);
                }
                "bind" => {
                    if let Some(g_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let target = context
                            .graphics_contexts
                            .get(&g_id)
                            .map(|gc| gc.target)
                            .unwrap_or(GraphicsTarget::Display);
                        context.m3g_bound_target = Some(target);
                    } else {
                        context.m3g_bound_target = Some(GraphicsTarget::Display);
                    }
                    heap.set_field(r, "bound", JavaValue::Int(1));
                    return Ok(None);
                }
                "release" => {
                    context.m3g_bound_target = None;
                    heap.set_field(r, "bound", JavaValue::Int(0));
                    return Ok(None);
                }
                "renderPrimitives" => {
                    // renderPrimitives(Texture, x, y, FigureLayout, Effect3D, command, numPrimitives, vertices[], normals[], texCoords[], colors[])
                    let command = args.get(5).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let num_prims = args
                        .get(6)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(command & 0xFF)
                        .clamp(0, 2048) as usize;
                    let prim_type = (command >> 24) & 0x0F; // 4=TRIANGLES, 5=QUADS
                    let verts = args
                        .get(7)
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| match heap.get(id) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                            _ => None,
                        });
                    let colors = args
                        .get(10)
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| match heap.get(id) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                            _ => None,
                        });

                    if let Some(v_arr) = verts {
                        let scale = 1.0f32 / 256.0;
                        let mvp = crate::m3d::Mat4::identity();
                        let make_v = |idx: usize, col: u32| -> crate::m3d::Vertex3D {
                            let x = v_arr.get(idx * 3).copied().unwrap_or(0) as f32 * scale;
                            let y = v_arr.get(idx * 3 + 1).copied().unwrap_or(0) as f32 * scale;
                            let z = (v_arr.get(idx * 3 + 2).copied().unwrap_or(0) as f32 * scale)
                                .clamp(-0.99, 0.99);
                            crate::m3d::Vertex3D {
                                pos: [x, y, z],
                                uv: [0.0, 0.0],
                                color: col,
                            }
                        };
                        let prim_color = |p: usize| -> u32 {
                            let rgb = colors
                                .as_ref()
                                .and_then(|c| c.get(p).or_else(|| c.first()))
                                .copied()
                                .unwrap_or(0x00FF_FFFF) as u32;
                            let r_c = ((rgb >> 16) & 0xFF) as u8;
                            let g_c = ((rgb >> 8) & 0xFF) as u8;
                            let b_c = (rgb & 0xFF) as u8;
                            make_rgba(r_c, g_c, b_c, 255)
                        };

                        if prim_type == 5 {
                            // PRIMITVE_QUADS: 4 vertices per quad -> 2 triangles
                            for p in 0..num_prims {
                                let base = p * 4;
                                if (base + 3) * 3 + 2 >= v_arr.len() {
                                    break;
                                }
                                let col = prim_color(p);
                                let v0 = make_v(base, col);
                                let v1 = make_v(base + 1, col);
                                let v2 = make_v(base + 2, col);
                                let v3 = make_v(base + 3, col);
                                context.renderer_3d.draw_triangle(
                                    &mut context.framebuffer,
                                    &v0,
                                    &v1,
                                    &v2,
                                    &mvp,
                                    None,
                                    false,
                                    false,
                                    162,
                                    false,
                                );
                                context.renderer_3d.draw_triangle(
                                    &mut context.framebuffer,
                                    &v0,
                                    &v2,
                                    &v3,
                                    &mvp,
                                    None,
                                    false,
                                    false,
                                    162,
                                    false,
                                );
                            }
                        } else {
                            // PRIMITVE_TRIANGLES (default): 3 vertices per triangle
                            for p in 0..num_prims {
                                let base = p * 3;
                                if (base + 2) * 3 + 2 >= v_arr.len() {
                                    break;
                                }
                                let col = prim_color(p);
                                let v0 = make_v(base, col);
                                let v1 = make_v(base + 1, col);
                                let v2 = make_v(base + 2, col);
                                context.renderer_3d.draw_triangle(
                                    &mut context.framebuffer,
                                    &v0,
                                    &v1,
                                    &v2,
                                    &mvp,
                                    None,
                                    false,
                                    false,
                                    162,
                                    false,
                                );
                            }
                        }
                    }
                    context.screen_dirty = true;
                    return Ok(None);
                }
                "renderFigure" | "drawFigure" | "drawCommandList" => {
                    context.screen_dirty = true;
                    return Ok(None);
                }
                "flush" => {
                    context.screen_dirty = true;
                    return Ok(None);
                }
                "dispose" => {
                    context.m3g_bound_target = None;
                    heap.set_field(r, "bound", JavaValue::Int(0));
                    return Ok(None);
                }
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/Figure" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "pattern", JavaValue::Int(0));
                    heap.set_field(r, "numPattern", JavaValue::Int(1));
                    return Ok(None);
                }
                "setPosture" => {
                    if let Some(act) = args.first() {
                        heap.set_field(r, "actionTable", *act);
                    }
                    if let Some(v) = args.get(1) {
                        heap.set_field(r, "action", *v);
                    }
                    if let Some(v) = args.get(2) {
                        heap.set_field(r, "frame", *v);
                    }
                    return Ok(None);
                }
                "setTexture" => {
                    if let Some(tex) = args.first() {
                        heap.set_field(r, "texture", *tex);
                    }
                    return Ok(None);
                }
                "getNumPattern" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "numPattern").as_int().unwrap_or(1),
                    )));
                }
                "setPattern" => {
                    let p = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(r, "pattern", JavaValue::Int(p));
                    return Ok(None);
                }
                "getNumTextures" => {
                    return Ok(Some(JavaValue::Int(1)));
                }
                "selectTexture" | "dispose" => return Ok(None),
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/ActionTable" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mut num_actions = 1i32;
                    let mut frame_counts: Vec<i32> = vec![65536];
                    if let Some(arg0) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let raw: Option<Vec<u8>> = match heap.get(arg0) {
                            Some(ObjectData::Array(ArrayData::Byte(b))) => {
                                Some(b.iter().map(|&x| x as u8).collect())
                            }
                            Some(ObjectData::String(path)) => context
                                .jar
                                .as_ref()
                                .and_then(|j| j.get_entry(path.trim_start_matches('/')))
                                .map(|b| b.to_vec()),
                            _ => None,
                        };
                        if let Some(bytes) = raw {
                            if bytes.len() >= 6 && &bytes[0..2] == b"MT" {
                                let na = u16::from_le_bytes([bytes[4], bytes[5]]) as i32;
                                if na > 0 && na <= 512 {
                                    num_actions = na;
                                    let mut fc = Vec::with_capacity(na as usize);
                                    for i in 0..(na as usize) {
                                        let off = 6 + i * 2;
                                        let frames = if off + 1 < bytes.len() {
                                            u16::from_le_bytes([bytes[off], bytes[off + 1]]) as i32
                                        } else {
                                            16
                                        };
                                        fc.push(frames.max(1) * 65536);
                                    }
                                    frame_counts = fc;
                                }
                            }
                        }
                    }
                    let fc_arr = heap.alloc_array(ArrayData::Int(frame_counts));
                    heap.set_field(r, "numActions", JavaValue::Int(num_actions));
                    heap.set_field(r, "frameCounts", JavaValue::Object(Some(fc_arr)));
                    return Ok(None);
                }
                "getNumActions" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "numActions").as_int().unwrap_or(1),
                    )));
                }
                "getNumFrames" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let frames = heap
                        .get_field(r, "frameCounts")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|aid| match heap.get(aid) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => v.get(idx).copied(),
                            _ => None,
                        })
                        .unwrap_or(65536);
                    return Ok(Some(JavaValue::Int(frames)));
                }
                "dispose" => return Ok(None),
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/FigureLayout" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "scaleX", JavaValue::Int(512));
                    heap.set_field(r, "scaleY", JavaValue::Int(512));
                    heap.set_field(r, "centerX", JavaValue::Int((context.screen_width / 2) as i32));
                    heap.set_field(r, "centerY", JavaValue::Int((context.screen_height / 2) as i32));
                    return Ok(None);
                }
                "setAffineTrans" => {
                    if let Some(at) = args.first() {
                        heap.set_field(r, "affineTrans", *at);
                    }
                    return Ok(None);
                }
                "getAffineTrans" => {
                    return Ok(Some(heap.get_field(r, "affineTrans")));
                }
                "setScale" => {
                    heap.set_field(r, "scaleX", args.first().copied().unwrap_or(JavaValue::Int(512)));
                    heap.set_field(r, "scaleY", args.get(1).copied().unwrap_or(JavaValue::Int(512)));
                    return Ok(None);
                }
                "getScaleX" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "scaleX").as_int().unwrap_or(512),
                    )));
                }
                "getScaleY" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "scaleY").as_int().unwrap_or(512),
                    )));
                }
                "setParallelSize" | "setPerspective" => {
                    return Ok(None);
                }
                "setCenter" => {
                    heap.set_field(r, "centerX", args.first().copied().unwrap_or(JavaValue::Int(0)));
                    heap.set_field(r, "centerY", args.get(1).copied().unwrap_or(JavaValue::Int(0)));
                    return Ok(None);
                }
                "getCenterX" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "centerX").as_int().unwrap_or(0),
                    )));
                }
                "getCenterY" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "centerY").as_int().unwrap_or(0),
                    )));
                }
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/Effect3D" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "shading", JavaValue::Int(0));
                    heap.set_field(r, "semiTransparent", JavaValue::Int(0));
                    return Ok(None);
                }
                "setLight" => {
                    if let Some(l) = args.first() {
                        heap.set_field(r, "light", *l);
                    }
                    return Ok(None);
                }
                "getLight" => return Ok(Some(heap.get_field(r, "light"))),
                "setShadingType" => {
                    heap.set_field(r, "shading", args.first().copied().unwrap_or(JavaValue::Int(0)));
                    return Ok(None);
                }
                "getShadingType" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "shading").as_int().unwrap_or(0),
                    )));
                }
                "setSphereTexture" => {
                    if let Some(t) = args.first() {
                        heap.set_field(r, "sphereTexture", *t);
                    }
                    return Ok(None);
                }
                "getSphereTexture" => return Ok(Some(heap.get_field(r, "sphereTexture"))),
                "setSemiTransparentEnabled" | "setTransparency" => {
                    heap.set_field(
                        r,
                        "semiTransparent",
                        args.first().copied().unwrap_or(JavaValue::Int(0)),
                    );
                    return Ok(None);
                }
                "isSemiTransparentEnabled" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "semiTransparent").as_int().unwrap_or(0),
                    )));
                }
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/Texture" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "data", *v);
                    }
                    return Ok(None);
                }
                "dispose" => return Ok(None),
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/Light" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "dirIntensity", JavaValue::Int(4096));
                    heap.set_field(r, "ambIntensity", JavaValue::Int(1024));
                    return Ok(None);
                }
                "setParallelLightDirection" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "direction", *v);
                    }
                    return Ok(None);
                }
                "getParallelLightDirection" => return Ok(Some(heap.get_field(r, "direction"))),
                "setParallelLightIntensity" => {
                    heap.set_field(
                        r,
                        "dirIntensity",
                        args.first().copied().unwrap_or(JavaValue::Int(4096)),
                    );
                    return Ok(None);
                }
                "getParallelLightIntensity" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "dirIntensity").as_int().unwrap_or(4096),
                    )));
                }
                "setAmbientIntensity" => {
                    heap.set_field(
                        r,
                        "ambIntensity",
                        args.first().copied().unwrap_or(JavaValue::Int(1024)),
                    );
                    return Ok(None);
                }
                "getAmbientIntensity" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "ambIntensity").as_int().unwrap_or(1024),
                    )));
                }
                _ => {}
            }
        }

        // 30. JSR-75 FileConnection (in-memory sandboxed virtual FS)
        if cls == "javax/microedition/io/file/FileSystemRegistry" {
            match method_name {
                "listRoots" => {
                    let root_str = heap.alloc_string("root1/");
                    let arr = heap.alloc_array(ArrayData::Reference(vec![Some(root_str)]));
                    let enum_id = heap.alloc_instance("java/util/Enumerator");
                    heap.set_field(enum_id, "array", JavaValue::Object(Some(arr)));
                    heap.set_field(enum_id, "cursor", JavaValue::Int(0));
                    return Ok(Some(JavaValue::Object(Some(enum_id))));
                }
                "addFileSystemListener" | "removeFileSystemListener" => {
                    return Ok(Some(JavaValue::Int(1)));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/io/file/FileConnection" {
            let r = receiver.unwrap_or(ObjectId(0));
            let path = heap
                .get_field(r, "path")
                .as_object()
                .ok()
                .flatten()
                .and_then(|sid| heap.get_string_utf8(sid))
                .unwrap_or_default();
            match method_name {
                "isOpen" => {
                    return Ok(Some(JavaValue::Int(
                        heap.get_field(r, "open").as_int().unwrap_or(1),
                    )));
                }
                "close" => {
                    heap.set_field(r, "open", JavaValue::Int(0));
                    return Ok(None);
                }
                "exists" => {
                    let exists = context.virtual_fs.contains_key(&path)
                        || context.virtual_fs.contains_key(&format!("{}/", path.trim_end_matches('/')));
                    return Ok(Some(JavaValue::Int(if exists { 1 } else { 0 })));
                }
                "isDirectory" => {
                    let dir_key = format!("{}/", path.trim_end_matches('/'));
                    let is_dir = matches!(
                        context.virtual_fs.get(&path).or_else(|| context.virtual_fs.get(&dir_key)),
                        Some(crate::bridge::context::VirtualFsEntry::Dir)
                    );
                    return Ok(Some(JavaValue::Int(if is_dir { 1 } else { 0 })));
                }
                "create" => {
                    context
                        .virtual_fs
                        .entry(path)
                        .or_insert_with(|| crate::bridge::context::VirtualFsEntry::File(Vec::new()));
                    return Ok(None);
                }
                "mkdir" => {
                    let dir_key = format!("{}/", path.trim_end_matches('/'));
                    context
                        .virtual_fs
                        .insert(dir_key, crate::bridge::context::VirtualFsEntry::Dir);
                    return Ok(None);
                }
                "delete" => {
                    let dir_key = format!("{}/", path.trim_end_matches('/'));
                    context.virtual_fs.remove(&path);
                    context.virtual_fs.remove(&dir_key);
                    return Ok(None);
                }
                "fileSize" => {
                    let sz = match context.virtual_fs.get(&path) {
                        Some(crate::bridge::context::VirtualFsEntry::File(b)) => b.len() as i64,
                        _ => -1,
                    };
                    return Ok(Some(JavaValue::Long(sz)));
                }
                "availableSize" | "totalSize" => {
                    return Ok(Some(JavaValue::Long(16 * 1024 * 1024)));
                }
                "openInputStream" | "openDataInputStream" => {
                    let data = match context.virtual_fs.get(&path) {
                        Some(crate::bridge::context::VirtualFsEntry::File(b)) => {
                            b.iter().map(|&x| x as i8).collect::<Vec<i8>>()
                        }
                        _ => Vec::new(),
                    };
                    let len = data.len() as i32;
                    let buf_id = heap.alloc_array(ArrayData::Byte(data));
                    let stream_id = heap.alloc_instance("java/io/ByteArrayInputStream");
                    heap.set_field(stream_id, "buf", JavaValue::Object(Some(buf_id)));
                    heap.set_field(stream_id, "pos", JavaValue::Int(0));
                    heap.set_field(stream_id, "count", JavaValue::Int(len));
                    if method_name == "openDataInputStream" {
                        let dis_id = heap.alloc_instance("java/io/DataInputStream");
                        heap.set_field(dis_id, "in", JavaValue::Object(Some(stream_id)));
                        return Ok(Some(JavaValue::Object(Some(dis_id))));
                    }
                    return Ok(Some(JavaValue::Object(Some(stream_id))));
                }
                "openOutputStream" | "openDataOutputStream" => {
                    let buf_id = heap.alloc_array(ArrayData::Byte(Vec::new()));
                    let stream_id = heap.alloc_instance("java/io/ByteArrayOutputStream");
                    let path_str = heap.alloc_string(&path);
                    heap.set_field(stream_id, "buf", JavaValue::Object(Some(buf_id)));
                    heap.set_field(stream_id, "count", JavaValue::Int(0));
                    heap.set_field(stream_id, "vfs_path", JavaValue::Object(Some(path_str)));
                    if method_name == "openDataOutputStream" {
                        let dos_id = heap.alloc_instance("java/io/DataOutputStream");
                        heap.set_field(dos_id, "out", JavaValue::Object(Some(stream_id)));
                        return Ok(Some(JavaValue::Object(Some(dos_id))));
                    }
                    return Ok(Some(JavaValue::Object(Some(stream_id))));
                }
                "list" => {
                    let prefix = format!("{}/", path.trim_end_matches('/'));
                    let mut entries: Vec<Option<ObjectId>> = Vec::new();
                    let mut keys: Vec<String> = context
                        .virtual_fs
                        .keys()
                        .filter(|k| *k != &prefix && k.starts_with(&prefix))
                        .map(|k| k[prefix.len()..].to_string())
                        .collect();
                    keys.sort();
                    for name in keys {
                        entries.push(Some(heap.alloc_string(&name)));
                    }
                    let arr = heap.alloc_array(ArrayData::Reference(entries));
                    let enum_id = heap.alloc_instance("java/util/Enumerator");
                    heap.set_field(enum_id, "array", JavaValue::Object(Some(arr)));
                    heap.set_field(enum_id, "cursor", JavaValue::Int(0));
                    return Ok(Some(JavaValue::Object(Some(enum_id))));
                }
                "getURL" => return Ok(Some(heap.get_field(r, "url"))),
                "getPath" => return Ok(Some(heap.get_field(r, "path"))),
                "getName" => {
                    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
                    let s = heap.alloc_string(name);
                    return Ok(Some(JavaValue::Object(Some(s))));
                }
                "canRead" | "canWrite" => return Ok(Some(JavaValue::Int(1))),
                "isHidden" => return Ok(Some(JavaValue::Int(0))),
                _ => {}
            }
        }

        // Generic M3G & MascotCapsule fallback: strictly respect return_desc for primitives and objects
        if cls.contains("micro3d") || cls.contains("m3g") {
            let sig = format!("{}.{}{}", cls, method_name, descriptor);
            context.unhandled_natives.insert(sig.clone());
            context.unhandled_native_calls += 1;
            if let Some(wb) = context.whitebox.as_mut() {
                wb.record_unhandled_api(context.tick_count, sig);
            }
            let return_desc = if let Some(idx) = descriptor.rfind(')') {
                &descriptor[idx + 1..]
            } else {
                descriptor
            };
            if return_desc == "V" {
                return Ok(None);
            }
            if return_desc == "Z" {
                return Ok(Some(JavaValue::Int(if context.strict_mode { 0 } else { 1 })));
            }
            if return_desc == "F" {
                return Ok(Some(JavaValue::Float(0.0)));
            }
            if return_desc == "D" {
                return Ok(Some(JavaValue::Double(0.0)));
            }
            if return_desc == "J" {
                return Ok(Some(JavaValue::Long(0)));
            }
            if return_desc == "I" || return_desc == "S" || return_desc == "B" || return_desc == "C"
            {
                return Ok(Some(JavaValue::Int(0)));
            }
            if return_desc.starts_with('L') && return_desc.ends_with(';') {
                if context.strict_mode {
                    return Ok(Some(JavaValue::Object(None)));
                }
                let target_cls = &return_desc[1..return_desc.len() - 1];
                let stub_id = heap.alloc_instance(target_cls);
                return Ok(Some(JavaValue::Object(Some(stub_id))));
            }
        }

        // Universal Stub Fallback (Siemens / Motorola / Nokia / MIDP 2.1 / Vendor extensions)
        let sig = format!("{}.{}{}", cls, method_name, descriptor);
        context.unhandled_natives.insert(sig.clone());
        context.unhandled_native_calls += 1;
        if let Some(wb) = context.whitebox.as_mut() {
            wb.record_unhandled_api(context.tick_count, sig);
        }
        if std::env::var_os("J2ME_DEBUG_NATIVE").is_some() {
            println!(
                "[UNHANDLED NATIVE] {}.{}{} -> universal stub fallback",
                cls, method_name, descriptor
            );
        }
        let return_desc = if let Some(idx) = descriptor.rfind(')') {
            &descriptor[idx + 1..]
        } else {
            descriptor
        };

        if return_desc == "V" || method_name == "<init>" {
            return Ok(None);
        }
        if return_desc == "Z" {
            let val = if !context.strict_mode
                && (method_name.starts_with("isSupported")
                    || method_name.starts_with("isAvailable")
                    || method_name.starts_with("can")
                    || method_name.starts_with("has"))
            {
                1
            } else {
                0
            };
            return Ok(Some(JavaValue::Int(val)));
        }
        if return_desc == "I" || return_desc == "S" || return_desc == "B" || return_desc == "C" {
            return Ok(Some(JavaValue::Int(0)));
        }
        if return_desc == "J" {
            return Ok(Some(JavaValue::Long(0)));
        }
        if return_desc == "F" {
            return Ok(Some(JavaValue::Float(0.0)));
        }
        if return_desc == "D" {
            return Ok(Some(JavaValue::Double(0.0)));
        }
        if return_desc.starts_with('[') {
            let arr_id = match return_desc {
                "[Z" => heap.alloc_array(ArrayData::Boolean(Vec::new())),
                "[B" => heap.alloc_array(ArrayData::Byte(Vec::new())),
                "[C" => heap.alloc_array(ArrayData::Char(Vec::new())),
                "[S" => heap.alloc_array(ArrayData::Short(Vec::new())),
                "[I" => heap.alloc_array(ArrayData::Int(Vec::new())),
                "[J" => heap.alloc_array(ArrayData::Long(Vec::new())),
                "[F" => heap.alloc_array(ArrayData::Float(Vec::new())),
                "[D" => heap.alloc_array(ArrayData::Double(Vec::new())),
                _ => heap.alloc_array(ArrayData::Reference(Vec::new())),
            };
            return Ok(Some(JavaValue::Object(Some(arr_id))));
        }
        if return_desc.starts_with('L') && return_desc.ends_with(';') {
            if !context.strict_mode
                && (method_name.starts_with("get")
                    || method_name.starts_with("create")
                    || method_name == "instance")
            {
                let target_cls = &return_desc[1..return_desc.len() - 1];
                let stub_id = heap.alloc_instance(target_cls);
                return Ok(Some(JavaValue::Object(Some(stub_id))));
            }
            return Ok(Some(JavaValue::Object(None)));
        }

        Ok(Some(JavaValue::default_for_descriptor(return_desc)))
    }

    fn handle_arraycopy(args: &[JavaValue], heap: &mut Heap) -> Result<(), ArrayCopyError> {
        if args.len() < 5 {
            return Err(ArrayCopyError::ArrayStore);
        }
        let src_id = match args[0]
            .as_object()
            .map_err(|_| ArrayCopyError::ArrayStore)?
        {
            Some(id) => id,
            None => return Err(ArrayCopyError::NullPointer),
        };
        let src_pos_raw = args[1].as_int().map_err(|_| ArrayCopyError::ArrayStore)?;
        let dst_id = match args[2]
            .as_object()
            .map_err(|_| ArrayCopyError::ArrayStore)?
        {
            Some(id) => id,
            None => return Err(ArrayCopyError::NullPointer),
        };
        let dst_pos_raw = args[3].as_int().map_err(|_| ArrayCopyError::ArrayStore)?;
        let len_raw = args[4].as_int().map_err(|_| ArrayCopyError::ArrayStore)?;

        if src_pos_raw < 0 || dst_pos_raw < 0 || len_raw < 0 {
            return Err(ArrayCopyError::IndexOutOfBounds);
        }

        let src_pos = src_pos_raw as usize;
        let dst_pos = dst_pos_raw as usize;
        let len = len_raw as usize;

        let src_data = match heap.get(src_id) {
            Some(ObjectData::Array(arr)) => arr.clone(),
            _ => return Err(ArrayCopyError::ArrayStore),
        };

        let dst_obj = heap.get_mut(dst_id).ok_or(ArrayCopyError::NullPointer)?;
        let dst_arr = dst_obj.as_array_mut().ok_or(ArrayCopyError::ArrayStore)?;

        let src_len = match &src_data {
            ArrayData::Byte(s) => s.len(),
            ArrayData::Int(s) => s.len(),
            ArrayData::Short(s) => s.len(),
            ArrayData::Char(s) => s.len(),
            ArrayData::Boolean(s) => s.len(),
            ArrayData::Long(s) => s.len(),
            ArrayData::Float(s) => s.len(),
            ArrayData::Double(s) => s.len(),
            ArrayData::Reference(s) => s.len(),
        };

        let dst_len = match &dst_arr {
            ArrayData::Byte(d) => d.len(),
            ArrayData::Int(d) => d.len(),
            ArrayData::Short(d) => d.len(),
            ArrayData::Char(d) => d.len(),
            ArrayData::Boolean(d) => d.len(),
            ArrayData::Long(d) => d.len(),
            ArrayData::Float(d) => d.len(),
            ArrayData::Double(d) => d.len(),
            ArrayData::Reference(d) => d.len(),
        };

        if src_pos.saturating_add(len) > src_len || dst_pos.saturating_add(len) > dst_len {
            return Err(ArrayCopyError::IndexOutOfBounds);
        }

        if len == 0 {
            let types_match = matches!(
                (&src_data, &dst_arr),
                (ArrayData::Byte(_), ArrayData::Byte(_))
                    | (ArrayData::Int(_), ArrayData::Int(_))
                    | (ArrayData::Short(_), ArrayData::Short(_))
                    | (ArrayData::Char(_), ArrayData::Char(_))
                    | (ArrayData::Boolean(_), ArrayData::Boolean(_))
                    | (ArrayData::Long(_), ArrayData::Long(_))
                    | (ArrayData::Float(_), ArrayData::Float(_))
                    | (ArrayData::Double(_), ArrayData::Double(_))
                    | (ArrayData::Reference(_), ArrayData::Reference(_))
            );
            if !types_match {
                return Err(ArrayCopyError::ArrayStore);
            }
            return Ok(());
        }

        match (src_data, dst_arr) {
            (ArrayData::Byte(s), ArrayData::Byte(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Int(s), ArrayData::Int(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Short(s), ArrayData::Short(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Char(s), ArrayData::Char(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Boolean(s), ArrayData::Boolean(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Long(s), ArrayData::Long(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Float(s), ArrayData::Float(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Double(s), ArrayData::Double(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Reference(s), ArrayData::Reference(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            _ => return Err(ArrayCopyError::ArrayStore),
        }

        Ok(())
    }

    fn get_rms_name(receiver: Option<ObjectId>, heap: &Heap) -> String {
        receiver
            .and_then(|r| heap.get_field(r, "name").as_object().ok().flatten())
            .and_then(|id| heap.get_string_utf8(id))
            .unwrap_or_else(|| "default".to_string())
    }

    fn decode_modified_utf8(bytes: &[u8]) -> Result<String, ()> {
        let mut chars = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let b1 = bytes[i];
            if b1 & 0x80 == 0 {
                // 1-byte format (0..127): standard ASCII
                chars.push(b1 as u16);
                i += 1;
            } else if (b1 & 0xE0) == 0xC0 {
                // 2-byte format: 110xxxxx 10xxxxxx (including null character 0xC0 0x80)
                if i + 1 >= bytes.len() {
                    return Err(());
                }
                let b2 = bytes[i + 1];
                if (b2 & 0xC0) != 0x80 {
                    return Err(());
                }
                let ch = (((b1 & 0x1F) as u16) << 6) | ((b2 & 0x3F) as u16);
                chars.push(ch);
                i += 2;
            } else if (b1 & 0xF0) == 0xE0 {
                // 3-byte format: 1110xxxx 10xxxxxx 10xxxxxx
                if i + 2 >= bytes.len() {
                    return Err(());
                }
                let b2 = bytes[i + 1];
                let b3 = bytes[i + 2];
                if (b2 & 0xC0) != 0x80 || (b3 & 0xC0) != 0x80 {
                    return Err(());
                }
                let ch = (((b1 & 0x0F) as u16) << 12)
                    | (((b2 & 0x3F) as u16) << 6)
                    | ((b3 & 0x3F) as u16);
                chars.push(ch);
                i += 3;
            } else {
                return Err(());
            }
        }
        String::from_utf16(&chars).map_err(|_| ())
    }

    pub fn resolve_stream_source(heap: &Heap, mut stream_id: ObjectId) -> ObjectId {
        let mut depth = 0;
        while depth < 16 {
            if let Some(buf_id) = heap.get_field(stream_id, "buf").as_object().ok().flatten() {
                if heap.get(buf_id).map(|o| o.as_array().is_some()).unwrap_or(false) {
                    return stream_id;
                }
            }
            if let Some(inner) = heap.get_field(stream_id, "in").as_object().ok().flatten() {
                stream_id = inner;
                depth += 1;
            } else {
                break;
            }
        }
        stream_id
    }

    fn data_stream_read_u8(heap: &mut Heap, dis_id: Option<ObjectId>) -> Result<u8, String> {
        let r = match dis_id {
            Some(id) => id,
            None => {
                let exc_id = heap.alloc_instance("java/lang/NullPointerException");
                return Err(format!("EXC:java/lang/NullPointerException:{}", exc_id.0));
            }
        };
        let inner_id = match heap.get_field(r, "in").as_object().ok().flatten() {
            Some(id) => id,
            None => {
                let exc_id = heap.alloc_instance("java/lang/NullPointerException");
                return Err(format!("EXC:java/lang/NullPointerException:{}", exc_id.0));
            }
        };
        let in_stream = Self::resolve_stream_source(heap, inner_id);
        let buf_id = match heap.get_field(in_stream, "buf").as_object().ok().flatten() {
            Some(id) => id,
            None => {
                let exc_id = heap.alloc_instance("java/io/IOException");
                return Err(format!("EXC:java/io/IOException:{}", exc_id.0));
            }
        };
        let pos = heap.get_field(in_stream, "pos").as_int().unwrap_or(0);
        let count = heap.get_field(in_stream, "count").as_int().unwrap_or(0);

        if pos >= count {
            let exc_id = heap.alloc_instance("java/io/EOFException");
            return Err(format!("EXC:java/io/EOFException:{}", exc_id.0));
        }

        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(buf_id) {
            let val = b[pos as usize] as u8;
            heap.set_field(in_stream, "pos", JavaValue::Int(pos + 1));
            return Ok(val);
        }

        let exc_id = heap.alloc_instance("java/io/IOException");
        Err(format!("EXC:java/io/IOException:{}", exc_id.0))
    }

    fn stream_read_bytes(
        heap: &mut Heap,
        stream_id: ObjectId,
        dst_arr_id: ObjectId,
        off: usize,
        len: usize,
    ) -> Result<usize, String> {
        let stream_id = Self::resolve_stream_source(heap, stream_id);
        let buf_id = match heap.get_field(stream_id, "buf").as_object().ok().flatten() {
            Some(id) => id,
            None => {
                let exc_id = heap.alloc_instance("java/io/IOException");
                return Err(format!("EXC:java/io/IOException:{}", exc_id.0));
            }
        };
        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0) as usize;
        let count = heap.get_field(stream_id, "count").as_int().unwrap_or(0) as usize;

        if pos >= count && len > 0 {
            let exc_id = heap.alloc_instance("java/io/EOFException");
            return Err(format!("EXC:java/io/EOFException:{}", exc_id.0));
        }

        let avail = count.saturating_sub(pos);
        let to_copy = len.min(avail);
        if to_copy == 0 {
            return Ok(0);
        }

        let slice = match heap.get(buf_id) {
            Some(ObjectData::Array(ArrayData::Byte(b))) => {
                if pos + to_copy <= b.len() {
                    b[pos..pos + to_copy].to_vec()
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        };

        if let Some(ObjectData::Array(ArrayData::Byte(dst))) = heap.get_mut(dst_arr_id) {
            if off + to_copy <= dst.len() {
                dst[off..off + to_copy].copy_from_slice(&slice);
            }
        }
        heap.set_field(stream_id, "pos", JavaValue::Int((pos + to_copy) as i32));
        Ok(to_copy)
    }

    fn output_stream_write_bytes(heap: &mut Heap, receiver: Option<ObjectId>, bytes: &[i8]) {
        if let Some(r_id) = receiver {
            let out_id = heap.get_field(r_id, "out").as_object().ok().flatten();
            if let Some(oid) = out_id {
                Self::output_stream_write_bytes(heap, Some(oid), bytes);
            } else {
                let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();
                if let Some(bid) = buf_id {
                    if let Some(ObjectData::Array(ArrayData::Byte(buf))) = heap.get_mut(bid) {
                        buf.extend_from_slice(bytes);
                    }
                }
            }
        }
    }

    fn output_stream_write_byte(heap: &mut Heap, receiver: Option<ObjectId>, b: i8) {
        Self::output_stream_write_bytes(heap, receiver, &[b]);
    }

    fn decode_string_bytes(bytes: &[u8], enc: Option<&str>) -> String {
        crate::cldc::encoding::decode_bytes(bytes, enc.unwrap_or("UTF-8"))
    }

    fn encode_string_bytes(s: &str, enc: Option<&str>) -> Vec<u8> {
        crate::cldc::encoding::encode_string(s, enc.unwrap_or("UTF-8"))
    }

    pub fn java_objects_equal(heap: &Heap, a: Option<ObjectId>, b: Option<ObjectId>) -> bool {
        if a == b {
            return true;
        }
        match (a, b) {
            (Some(id_a), Some(id_b)) => {
                let str_a = heap.get_string_utf8(id_a);
                let str_b = heap.get_string_utf8(id_b);
                if str_a.is_some() || str_b.is_some() {
                    return str_a.is_some() && str_a == str_b;
                }

                let cls_a = heap
                    .get(id_a)
                    .and_then(|o| o.as_instance())
                    .map(|i| i.class_name.clone());
                let cls_b = heap
                    .get(id_b)
                    .and_then(|o| o.as_instance())
                    .map(|i| i.class_name.clone());
                match (cls_a, cls_b) {
                    (Some(ca), Some(cb)) if ca == cb => {
                        if matches!(
                            ca.as_str(),
                            "java/lang/Integer"
                                | "java/lang/Byte"
                                | "java/lang/Short"
                                | "java/lang/Character"
                                | "java/lang/Boolean"
                        ) {
                            let va = heap.get_field(id_a, "value").as_int().ok();
                            let vb = heap.get_field(id_b, "value").as_int().ok();
                            va.is_some() && va == vb
                        } else if ca == "java/lang/Long" {
                            let va = heap.get_field(id_a, "value").as_long().ok();
                            let vb = heap.get_field(id_b, "value").as_long().ok();
                            va.is_some() && va == vb
                        } else if ca == "java/lang/Double" {
                            let va = heap.get_field(id_a, "value").as_double().ok();
                            let vb = heap.get_field(id_b, "value").as_double().ok();
                            va.is_some() && va.map(|v| v.to_bits()) == vb.map(|v| v.to_bits())
                        } else if ca == "java/lang/Float" {
                            let va = heap.get_field(id_a, "value").as_float().ok();
                            let vb = heap.get_field(id_b, "value").as_float().ok();
                            va.is_some() && va.map(|v| v.to_bits()) == vb.map(|v| v.to_bits())
                        } else {
                            false
                        }
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod vm_tests {
    use super::*;

    #[test]
    fn arraycopy_null_src_or_dst() {
        let mut heap = Heap::new();
        let arr = heap.alloc(ObjectData::Array(ArrayData::Int(vec![0; 10])));
        // null src
        let err1 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(None),
                JavaValue::Int(0),
                JavaValue::Object(Some(arr)),
                JavaValue::Int(0),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(err1, Err(ArrayCopyError::NullPointer));

        // null dst
        let err2 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(arr)),
                JavaValue::Int(0),
                JavaValue::Object(None),
                JavaValue::Int(0),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(err2, Err(ArrayCopyError::NullPointer));
    }

    #[test]
    fn arraycopy_bounds_and_negative_indices() {
        let mut heap = Heap::new();
        let src = heap.alloc(ObjectData::Array(ArrayData::Int(vec![0; 10])));
        let dst = heap.alloc(ObjectData::Array(ArrayData::Int(vec![0; 10])));

        // Negative src_pos
        let e1 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(src)),
                JavaValue::Int(-1),
                JavaValue::Object(Some(dst)),
                JavaValue::Int(0),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(e1, Err(ArrayCopyError::IndexOutOfBounds));

        // Negative dst_pos
        let e2 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(src)),
                JavaValue::Int(0),
                JavaValue::Object(Some(dst)),
                JavaValue::Int(-1),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(e2, Err(ArrayCopyError::IndexOutOfBounds));

        // Negative length
        let e3 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(src)),
                JavaValue::Int(0),
                JavaValue::Object(Some(dst)),
                JavaValue::Int(0),
                JavaValue::Int(-5),
            ],
            &mut heap,
        );
        assert_eq!(e3, Err(ArrayCopyError::IndexOutOfBounds));

        // Out of bounds (srcPos + len > src.length)
        let e4 = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(src)),
                JavaValue::Int(6),
                JavaValue::Object(Some(dst)),
                JavaValue::Int(0),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(e4, Err(ArrayCopyError::IndexOutOfBounds));
    }

    #[test]
    fn arraycopy_type_mismatch() {
        let mut heap = Heap::new();
        let src_int = heap.alloc(ObjectData::Array(ArrayData::Int(vec![0; 10])));
        let dst_byte = heap.alloc(ObjectData::Array(ArrayData::Byte(vec![0; 10])));

        let err = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(src_int)),
                JavaValue::Int(0),
                JavaValue::Object(Some(dst_byte)),
                JavaValue::Int(0),
                JavaValue::Int(5),
            ],
            &mut heap,
        );
        assert_eq!(err, Err(ArrayCopyError::ArrayStore));
    }

    #[test]
    fn arraycopy_overlapping_ranges() {
        let mut heap = Heap::new();
        let arr = heap.alloc(ObjectData::Array(ArrayData::Int(vec![10, 20, 30, 40, 50])));

        // Copy arr[0..3] to arr[1..4] -> should become [10, 10, 20, 30, 50]
        let res = NativeBridge::handle_arraycopy(
            &[
                JavaValue::Object(Some(arr)),
                JavaValue::Int(0),
                JavaValue::Object(Some(arr)),
                JavaValue::Int(1),
                JavaValue::Int(3),
            ],
            &mut heap,
        );
        assert_eq!(res, Ok(()));

        if let Some(ObjectData::Array(ArrayData::Int(ref s))) = heap.get(arr) {
            assert_eq!(s, &[10, 10, 20, 30, 50]);
        }
    }

    #[test]
    fn thread_sleep_semantics() {
        let mut heap = Heap::new();
        let mut class_loader = ClassLoader::new();
        let mut scheduler = Scheduler::new(5000);
        let mut context = VmContext::new(240, 320, 44100);

        // Dummy thread
        let frame = Frame::new(
            "Test".to_string(),
            "main".to_string(),
            "()V".to_string(),
            Arc::new(vec![]),
            2,
            2,
            vec![],
            Arc::new(std::collections::HashMap::new()),
        );
        let th_id = scheduler.spawn("test_th", frame, None);
        let th_idx = scheduler
            .threads
            .iter()
            .position(|t| t.id == th_id)
            .unwrap();

        // 1. Negative ms throws IllegalArgumentException
        let res_neg = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(-50)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            th_idx,
        );
        assert!(res_neg.is_err());
        assert!(res_neg.unwrap_err().contains("IllegalArgumentException"));

        // 2. sleep(0) yields quantum without blocking
        let res_zero = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(0)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            th_idx,
        );
        assert_eq!(res_zero, Ok(None));
        assert_eq!(scheduler.threads[th_idx].state, ThreadState::Ready);

        // 3. Positive sleep enters Sleeping state with wake_time
        scheduler.current_time_ms = 1000;
        let res_pos = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(250)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            th_idx,
        );
        assert_eq!(res_pos, Ok(None));
        assert_eq!(
            scheduler.threads[th_idx].state,
            ThreadState::Sleeping { wake_time_ms: 1250 }
        );
    }

    #[test]
    fn scheduler_sleep_quantum_and_multiple_threads_same_wake_time() {
        let mut scheduler = Scheduler::new(1000);

        let dummy_frame = || {
            Frame::new(
                "Test".to_string(),
                "main".to_string(),
                "()V".to_string(),
                Arc::new(vec![]),
                1,
                1,
                vec![],
                Arc::new(std::collections::HashMap::new()),
            )
        };

        let t1 = scheduler.spawn("th1", dummy_frame(), None);
        let t2 = scheduler.spawn("th2", dummy_frame(), None);

        // Put both to sleep with wake_time 100
        scheduler.current_time_ms = 80;
        scheduler.threads[0].state = ThreadState::Sleeping { wake_time_ms: 100 };
        scheduler.threads[1].state = ThreadState::Sleeping { wake_time_ms: 100 };

        // At t=96 (16ms tick), neither wakes up
        scheduler.tick_time(16);
        assert_eq!(scheduler.current_time_ms, 96);
        assert!(matches!(
            scheduler.threads[0].state,
            ThreadState::Sleeping { .. }
        ));
        assert!(matches!(
            scheduler.threads[1].state,
            ThreadState::Sleeping { .. }
        ));
        assert_eq!(scheduler.next_ready_thread_index(), None);

        // At t=112 (another 16ms tick), both wake up and become Ready
        scheduler.tick_time(16);
        assert_eq!(scheduler.current_time_ms, 112);
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);
        assert_eq!(scheduler.threads[1].state, ThreadState::Ready);

        // Round-robin picks t1 then t2 without starvation
        let idx1 = scheduler.next_ready_thread_index().unwrap();
        assert_eq!(scheduler.threads[idx1].id, t1);
        scheduler.threads[idx1].state = ThreadState::Ready;
        let idx2 = scheduler.next_ready_thread_index().unwrap();
        assert_eq!(scheduler.threads[idx2].id, t2);
    }

    #[test]
    fn m3g_background_set_color_clear_enable_and_color_state() {
        let mut heap = Heap::new();
        let mut class_loader = ClassLoader::new();
        let mut scheduler = Scheduler::new(1000);
        let mut context = crate::bridge::context::VmContext::new(240, 320, 44100);

        let bg_id = heap.alloc_instance("javax/microedition/m3g/Background");

        // <init>()V -> void (returns Ok(None))
        let res_init = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "<init>",
            "()V",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_init.unwrap(), None);

        // Initial state is true
        let res_is_clear = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "isColorClearEnable",
            "()Z",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_is_clear.unwrap(), Some(JavaValue::Int(1)));

        // setColorClearEnable(false) -> void (returns Ok(None))
        let res_set_false = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "setColorClearEnable",
            "(Z)V",
            Some(bg_id),
            &[JavaValue::Int(0)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_set_false.unwrap(), None);

        // Verified changed state to 0
        let res_is_clear2 = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "isColorClearEnable",
            "()Z",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_is_clear2.unwrap(), Some(JavaValue::Int(0)));

        // setColor(0x00FF00AA) -> void
        let res_set_col = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "setColor",
            "(I)V",
            Some(bg_id),
            &[JavaValue::Int(0x00FF00AA)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_set_col.unwrap(), None);

        let res_get_col = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "getColor",
            "()I",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_get_col.unwrap(), Some(JavaValue::Int(0x00FF00AA)));

        // setColorClearEnable(true)
        let res_set_true = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "setColorClearEnable",
            "(Z)V",
            Some(bg_id),
            &[JavaValue::Int(1)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_set_true.unwrap(), None);

        let res_is_clear3 = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "isColorClearEnable",
            "()Z",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_is_clear3.unwrap(), Some(JavaValue::Int(1)));

        // Depth clear enable testing
        let res_set_depth_f = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "setDepthClearEnable",
            "(Z)V",
            Some(bg_id),
            &[JavaValue::Int(0)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_set_depth_f.unwrap(), None);

        let res_is_depth = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "isDepthClearEnable",
            "()Z",
            Some(bg_id),
            &[],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res_is_depth.unwrap(), Some(JavaValue::Int(0)));

        // Call without receiver must fail gracefully (NPE)
        let res_null_recv = NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "setColorClearEnable",
            "(Z)V",
            None,
            &[JavaValue::Int(1)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(res_null_recv.is_err());
    }

    #[test]
    fn scheduler_sleep_boundary_0_1_16_17() {
        let mut heap = Heap::new();
        let mut class_loader = ClassLoader::new();
        let mut scheduler = Scheduler::new(1000);
        let mut context = crate::bridge::context::VmContext::new(240, 320, 44100);

        let dummy_frame = || {
            Frame::new(
                "Test".to_string(),
                "main".to_string(),
                "()V".to_string(),
                Arc::new(vec![]),
                1,
                1,
                vec![],
                Arc::new(std::collections::HashMap::new()),
            )
        };
        let _t1 = scheduler.spawn("th1", dummy_frame(), None);

        // 1. sleep(0): acts as yield, thread remains Ready immediately
        let res0 = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(0)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res0, Ok(None));
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);

        // 2. sleep(1): wake_time_ms is 1001
        scheduler.current_time_ms = 1000;
        let res1 = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(1)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res1, Ok(None));
        assert_eq!(
            scheduler.threads[0].state,
            ThreadState::Sleeping { wake_time_ms: 1001 }
        );
        scheduler.tick_time(16); // t = 1016 >= 1001 -> wakes up on 1st tick
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);

        // 3. sleep(16): wake_time_ms is 1016 + 16 = 1032
        let res16 = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(16)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res16, Ok(None));
        assert_eq!(
            scheduler.threads[0].state,
            ThreadState::Sleeping { wake_time_ms: 1032 }
        );
        scheduler.tick_time(16); // t = 1032 >= 1032 -> wakes up exactly at quantum boundary
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);

        // 4. sleep(17): wake_time_ms is 1032 + 17 = 1049
        let res17 = NativeBridge::dispatch(
            "java/lang/Thread",
            "sleep",
            "(J)V",
            None,
            &[JavaValue::Long(17)],
            &mut heap,
            &mut class_loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(res17, Ok(None));
        assert_eq!(
            scheduler.threads[0].state,
            ThreadState::Sleeping { wake_time_ms: 1049 }
        );
        scheduler.tick_time(16); // t = 1048 < 1049 -> stays Sleeping!
        assert!(matches!(
            scheduler.threads[0].state,
            ThreadState::Sleeping { wake_time_ms: 1049 }
        ));
        scheduler.tick_time(16); // t = 1064 >= 1049 -> wakes up on 2nd tick!
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);
    }

    #[test]
    fn midp_command_and_softkey_contract() {
        let mut heap = Heap::new();
        let mut context = crate::bridge::context::VmContext::new(240, 320, 44100);

        let disp_id = heap.alloc_instance("javax/microedition/lcdui/Canvas");

        // Command 1: OK (type 4, priority 1) -> SOFT1
        let cmd1 = heap.alloc_instance("javax/microedition/lcdui/Command");
        let ok_str = heap.alloc_string("OK");
        heap.set_field(cmd1, "label", JavaValue::Object(Some(ok_str)));
        heap.set_field(cmd1, "commandType", JavaValue::Int(4));
        heap.set_field(cmd1, "priority", JavaValue::Int(1));

        // Command 2: Exit (type 7, priority 1) -> SOFT2
        let cmd2 = heap.alloc_instance("javax/microedition/lcdui/Command");
        let exit_str = heap.alloc_string("Exit");
        heap.set_field(cmd2, "label", JavaValue::Object(Some(exit_str)));
        heap.set_field(cmd2, "commandType", JavaValue::Int(7));
        heap.set_field(cmd2, "priority", JavaValue::Int(1));

        // Listener
        let listener_id = heap.alloc_instance("TestListener");

        // 1. Add single command
        context.add_command(disp_id, cmd1, &heap);
        let (s1, s2) = context.get_soft_commands(disp_id, &heap);
        assert_eq!(s1, Some(cmd1));
        assert_eq!(s2, None);

        // 2. Add second command
        context.add_command(disp_id, cmd2, &heap);
        let (s1_both, s2_both) = context.get_soft_commands(disp_id, &heap);
        assert_eq!(s1_both, Some(cmd1)); // OK -> SOFT1
        assert_eq!(s2_both, Some(cmd2)); // Exit -> SOFT2

        // 3. Set listener
        context.set_command_listener(disp_id, Some(listener_id));
        assert_eq!(
            context
                .displayable_commands
                .get(&disp_id)
                .and_then(|e| e.listener),
            Some(listener_id)
        );

        // 4. Replace listener
        let listener2_id = heap.alloc_instance("TestListener2");
        context.set_command_listener(disp_id, Some(listener2_id));
        assert_eq!(
            context
                .displayable_commands
                .get(&disp_id)
                .and_then(|e| e.listener),
            Some(listener2_id)
        );

        // 5. Remove Command 1
        context.remove_command(disp_id, cmd1);
        let (s1_after_rem, s2_after_rem) = context.get_soft_commands(disp_id, &heap);
        assert_eq!(s1_after_rem, None);
        assert_eq!(s2_after_rem, Some(cmd2)); // Exit remains on SOFT2

        // 6. Switch Displayable cleans up or has isolated commands
        let disp2_id = heap.alloc_instance("javax/microedition/lcdui/Canvas");
        let (d2_s1, d2_s2) = context.get_soft_commands(disp2_id, &heap);
        assert_eq!(d2_s1, None);
        assert_eq!(d2_s2, None);
    }

    #[test]
    fn test_data_input_stream_read_utf_modified_utf8_and_exceptions() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut scheduler = Scheduler::new(5000);
        let mut context = VmContext::new(240, 320, 44100);

        // Helper to construct a DataInputStream wrapping a ByteArrayInputStream with given bytes
        let make_dis = |bytes: &[u8], heap: &mut Heap| -> ObjectId {
            let b_arr = heap.alloc_array(ArrayData::Byte(bytes.iter().map(|&b| b as i8).collect()));
            let bais = heap.alloc_instance("java/io/ByteArrayInputStream");
            heap.set_field(bais, "buf", JavaValue::Object(Some(b_arr)));
            heap.set_field(bais, "pos", JavaValue::Int(0));
            heap.set_field(bais, "count", JavaValue::Int(bytes.len() as i32));

            let dis = heap.alloc_instance("java/io/DataInputStream");
            heap.set_field(dis, "in", JavaValue::Object(Some(bais)));
            dis
        };

        // 1. Valid Modified UTF-8 containing ASCII, non-ASCII (Russian 'Привет'), and null character (\u0000 -> 0xC0, 0x80)
        // String: "A\0Б"
        // In Modified UTF-8: 'A' (0x41), '\0' (0xC0, 0x80), 'Б' (0xD0, 0x91) -> 5 bytes total payload
        let mut payload = Vec::new();
        let utflen = 5u16;
        payload.extend_from_slice(&utflen.to_be_bytes());
        payload.push(0x41); // 'A'
        payload.push(0xC0);
        payload.push(0x80); // '\u0000'
        payload.push(0xD0);
        payload.push(0x91); // 'Б'

        let dis1 = make_dis(&payload, &mut heap);
        let res = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readUTF",
            "()Ljava/lang/String;",
            Some(dis1),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(res.is_ok());
        let str_id = res.unwrap().unwrap().as_object().unwrap().unwrap();
        let decoded = heap.get_string_utf8(str_id).unwrap();
        assert_eq!(decoded, "A\0Б");

        // 2. Truncated payload -> throws EOFException
        // Declares 10 bytes, but only 3 bytes provided
        let mut trunc_payload = Vec::new();
        trunc_payload.extend_from_slice(&10u16.to_be_bytes());
        trunc_payload.extend_from_slice(b"abc");
        let dis2 = make_dis(&trunc_payload, &mut heap);
        let res2 = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readUTF",
            "()Ljava/lang/String;",
            Some(dis2),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(res2.is_err());
        assert!(res2.unwrap_err().contains("EXC:java/io/EOFException:"));

        // 3. Malformed Modified UTF-8 bytes -> throws UTFDataFormatException
        let mut bad_payload = Vec::new();
        bad_payload.extend_from_slice(&2u16.to_be_bytes());
        bad_payload.push(0xFF); // Invalid UTF-8 leading byte
        bad_payload.push(0xFF);
        let dis3 = make_dis(&bad_payload, &mut heap);
        let res3 = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readUTF",
            "()Ljava/lang/String;",
            Some(dis3),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(res3.is_err());
        assert!(res3
            .unwrap_err()
            .contains("EXC:java/io/UTFDataFormatException:"));
    }

    #[test]
    fn test_data_input_stream_read_byte_and_read_int_signs_endianness_and_eof() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut scheduler = Scheduler::new(5000);
        let mut context = VmContext::new(240, 320, 44100);

        let make_dis = |bytes: &[u8], heap: &mut Heap| -> ObjectId {
            let b_arr = heap.alloc_array(ArrayData::Byte(bytes.iter().map(|&b| b as i8).collect()));
            let bais = heap.alloc_instance("java/io/ByteArrayInputStream");
            heap.set_field(bais, "buf", JavaValue::Object(Some(b_arr)));
            heap.set_field(bais, "pos", JavaValue::Int(0));
            heap.set_field(bais, "count", JavaValue::Int(bytes.len() as i32));

            let dis = heap.alloc_instance("java/io/DataInputStream");
            heap.set_field(dis, "in", JavaValue::Object(Some(bais)));
            dis
        };

        // 1. readByte signedness: 0xFF must be -1, 0x80 must be -128, 0x7F must be 127
        let bytes = vec![0xFF, 0x80, 0x7F];
        let dis = make_dis(&bytes, &mut heap);

        let r1 = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readByte",
            "()B",
            Some(dis),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap()
        .unwrap();
        assert_eq!(r1.as_int().unwrap(), -1);

        let r2 = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readByte",
            "()B",
            Some(dis),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap()
        .unwrap();
        assert_eq!(r2.as_int().unwrap(), -128);

        let r3 = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readByte",
            "()B",
            Some(dis),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap()
        .unwrap();
        assert_eq!(r3.as_int().unwrap(), 127);

        // EOF on readByte
        let r_eof = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readByte",
            "()B",
            Some(dis),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(r_eof.is_err());
        assert!(r_eof.unwrap_err().contains("EXC:java/io/EOFException:"));

        // 2. readInt: Big-endian test [0x12, 0x34, 0x56, 0x78] = 0x12345678 (305419896)
        let int_bytes = vec![0x12, 0x34, 0x56, 0x78];
        let dis_int = make_dis(&int_bytes, &mut heap);
        let ri = NativeBridge::dispatch(
            "java/io/DataInputStream",
            "readInt",
            "()I",
            Some(dis_int),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap()
        .unwrap();
        assert_eq!(ri.as_int().unwrap(), 0x12345678);

        // 3. readInt EOF at each byte boundary (length 1, 2, 3 instead of 4)
        for partial_len in 0..4 {
            let partial = vec![0xAA; partial_len];
            let dis_p = make_dis(&partial, &mut heap);
            let r_p = NativeBridge::dispatch(
                "java/io/DataInputStream",
                "readInt",
                "()I",
                Some(dis_p),
                &[],
                &mut heap,
                &mut cl,
                &mut scheduler,
                &mut context,
                0,
            );
            assert!(
                r_p.is_err(),
                "readInt must fail with EOFException on partial byte length {}",
                partial_len
            );
            assert!(r_p.unwrap_err().contains("EXC:java/io/EOFException:"));
        }
    }

    #[test]
    fn test_direct_utils_create_image_overloads_and_validation() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut scheduler = Scheduler::new(5000);
        let mut context = VmContext::new(240, 320, 44100);

        // 1. createImage(width, height, ARGBcolor) -> creates mutable image filled with ARGB
        let w = 10;
        let h = 10;
        let argb: i32 = 0x7F112233; // alpha=0x7F, red=0x11, green=0x22, blue=0x33
        let res = NativeBridge::dispatch(
            "com/nokia/mid/ui/DirectUtils",
            "createImage",
            "(III)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Int(w), JavaValue::Int(h), JavaValue::Int(argb)],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(res.is_ok());
        let img_id = res.unwrap().unwrap().as_object().unwrap().unwrap();
        let img = context.images.get(&img_id).unwrap();
        assert!(
            img.is_mutable,
            "Image created via DirectUtils(w,h,argb) must be mutable"
        );
        assert_eq!(img.width, 10);
        assert_eq!(img.height, 10);
        // Check pixel format
        let expected_pixel = make_rgba(0x11, 0x22, 0x33, 0x7F);
        assert_eq!(img.pixels[0], expected_pixel);
        assert_eq!(img.pixels[99], expected_pixel);

        // 2. Negative dimensions throw IllegalArgumentException
        let bad_w = NativeBridge::dispatch(
            "com/nokia/mid/ui/DirectUtils",
            "createImage",
            "(III)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Int(-5), JavaValue::Int(10), JavaValue::Int(argb)],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(bad_w.is_err());
        assert!(bad_w
            .unwrap_err()
            .contains("EXC:java/lang/IllegalArgumentException:"));

        // 3. Array bounds error in createImage(byte[], offset, len) throws ArrayIndexOutOfBoundsException
        let raw_arr = heap.alloc_array(ArrayData::Byte(vec![0; 10]));
        let oob = NativeBridge::dispatch(
            "com/nokia/mid/ui/DirectUtils",
            "createImage",
            "([BII)Ljavax/microedition/lcdui/Image;",
            None,
            &[
                JavaValue::Object(Some(raw_arr)),
                JavaValue::Int(5),
                JavaValue::Int(10),
            ], // 5 + 10 > 10
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(oob.is_err());
        assert!(oob
            .unwrap_err()
            .contains("EXC:java/lang/ArrayIndexOutOfBoundsException:"));
    }

    fn make_dummy_frame() -> j2me_core::vm::frame::Frame {
        j2me_core::vm::frame::Frame::new(
            "Test".to_string(),
            "run".to_string(),
            "()V".to_string(),
            std::sync::Arc::new(vec![
                j2me_core::vm::instruction::Instruction::Nop,
                j2me_core::vm::instruction::Instruction::Return,
            ]),
            1,
            1,
            Vec::new(),
            std::sync::Arc::new(std::collections::HashMap::new()),
        )
    }

    #[test]
    fn test_java_monitor_contract_fixtures_via_vm() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut scheduler = Scheduler::new(5000);
        let mut context = VmContext::new(240, 320, 44100);

        let lock_obj = heap.alloc_instance("java/lang/Object");

        // Spawn Thread 1 (id=1) and Thread 2 (id=2)
        let f1 = make_dummy_frame();
        let f2 = make_dummy_frame();
        let t1 = scheduler.spawn("Worker-1", f1, None);
        let t2 = scheduler.spawn("Worker-2", f2, None);

        // 1. Thread 1 calls wait() without holding lock -> throws IllegalMonitorStateException!
        let bad_wait = NativeBridge::dispatch(
            "java/lang/Object",
            "wait",
            "()V",
            Some(lock_obj),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(bad_wait.is_err());
        assert!(bad_wait
            .unwrap_err()
            .contains("EXC:java/lang/IllegalMonitorStateException:"));

        // 2. Thread 1 acquires lock
        assert!(scheduler.try_acquire_monitor(t1, lock_obj));

        // 3. Negative timeout throws IllegalArgumentException
        let bad_timeout = NativeBridge::dispatch(
            "java/lang/Object",
            "wait",
            "(J)V",
            Some(lock_obj),
            &[JavaValue::Long(-100)],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(bad_timeout.is_err());
        assert!(bad_timeout
            .unwrap_err()
            .contains("EXC:java/lang/IllegalArgumentException:"));

        // 4. Thread 1 calls wait(100ms) -> atomically enters wait_set and releases monitor
        let ok_wait = NativeBridge::dispatch(
            "java/lang/Object",
            "wait",
            "(J)V",
            Some(lock_obj),
            &[JavaValue::Long(100)],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        );
        assert!(ok_wait.is_ok());
        assert_eq!(scheduler.monitors.get(&lock_obj).unwrap().owner, None);
        assert!(matches!(
            scheduler.threads[0].state,
            ThreadState::Waiting { .. }
        ));

        // 5. Thread 2 acquires the released lock
        assert!(scheduler.try_acquire_monitor(t2, lock_obj));

        // 6. Thread 2 calls notify() -> Thread 1 moves to entry_set as Blocked, NOT Ready!
        let ok_notify = NativeBridge::dispatch(
            "java/lang/Object",
            "notify",
            "()V",
            Some(lock_obj),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            1,
        );
        assert!(ok_notify.is_ok());
        assert!(matches!(
            scheduler.threads[0].state,
            ThreadState::Blocked { .. }
        ));
        assert_eq!(scheduler.next_ready_thread_index(), Some(1)); // Only Thread 2 is ready

        // 7. Thread 2 releases lock -> Thread 1 re-acquires lock and transitions to Ready!
        assert!(scheduler.release_monitor(t2, lock_obj));
        assert_eq!(scheduler.monitors.get(&lock_obj).unwrap().owner, Some(t1));
        assert_eq!(scheduler.threads[0].state, ThreadState::Ready);
    }
}
