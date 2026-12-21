use crate::bridge::context::{GraphicsTarget, VmContext};
use crate::nokia::direct_graphics::DirectGraphics;
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;

#[derive(Debug, PartialEq, Eq)]
pub enum ArrayCopyError {
    NullPointer,
    IndexOutOfBounds,
    ArrayStore,
}

/// Deterministic Unix epoch base (2006-01-01T00:00:00Z in ms) added to Java wall-clock
/// APIs (`System.currentTimeMillis()`, `Date`, `Calendar`) so games initializing
/// `long lastTime = 0` and checking `System.currentTimeMillis() - lastTime >= 3000`
/// on boot see a realistic positive epoch timestamp while `scheduler.current_time_ms`
/// remains a zero-based monotonic tick clock.
pub const J2ME_EPOCH_BASE_MS: u64 = 1_136_073_600_000;

/// Maps the virtual scheduler clock to Java wall-clock milliseconds.
/// Values that already look like an absolute epoch timestamp are passed through.
#[inline]
pub fn wall_clock_ms(virtual_ms: u64) -> u64 {
    if virtual_ms >= J2ME_EPOCH_BASE_MS {
        virtual_ms
    } else {
        J2ME_EPOCH_BASE_MS.saturating_add(virtual_ms)
    }
}

#[inline]
pub(in crate::bridge) fn graphics_target_name(target: GraphicsTarget) -> &'static str {
    match target {
        GraphicsTarget::Display => "Display",
        GraphicsTarget::GameCanvas(_) => "GameCanvas",
        GraphicsTarget::Image(_) => "Image",
    }
}

#[inline]
pub(in crate::bridge) fn is_builtin_interface(cls: &str) -> bool {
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
            } else if inst.class_name == "java/io/ByteArrayOutputStream" {
                let buf_id = heap.get_field(oid, "buf").as_object().ok().flatten();
                let raw: Vec<u8> = buf_id
                    .and_then(|id| heap.get(id))
                    .and_then(|o| match o {
                        ObjectData::Array(ArrayData::Byte(b)) => {
                            Some(b.iter().map(|&x| x as u8).collect())
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                Self::decode_string_bytes(&raw, None)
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

    /// Zero-allocation fast path for hot native calls inside `step_slice_with_native`.
    /// Returns `None` to fall back cleanly to `StepResult::NativeCall` for rare/scheduler/error paths.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_inline(
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        context: &mut VmContext,
        current_time_ms: u64,
    ) -> Option<Result<Option<JavaValue>, String>> {
        if class_name.contains('.') {
            return None;
        }
        if class_name == "java/lang/Object" && method_name == "<init>" {
            return Some(Ok(None));
        }
        if class_name == "java/lang/Math" {
            let res = match method_name {
                "max" if args.len() == 2 => match (args[0], args[1]) {
                    (JavaValue::Int(a), JavaValue::Int(b)) => Some(JavaValue::Int(a.max(b))),
                    (JavaValue::Long(a), JavaValue::Long(b)) => Some(JavaValue::Long(a.max(b))),
                    (JavaValue::Float(a), JavaValue::Float(b)) => Some(JavaValue::Float(a.max(b))),
                    (JavaValue::Double(a), JavaValue::Double(b)) => Some(JavaValue::Double(a.max(b))),
                    _ => None,
                },
                "min" if args.len() == 2 => match (args[0], args[1]) {
                    (JavaValue::Int(a), JavaValue::Int(b)) => Some(JavaValue::Int(a.min(b))),
                    (JavaValue::Long(a), JavaValue::Long(b)) => Some(JavaValue::Long(a.min(b))),
                    (JavaValue::Float(a), JavaValue::Float(b)) => Some(JavaValue::Float(a.min(b))),
                    (JavaValue::Double(a), JavaValue::Double(b)) => Some(JavaValue::Double(a.min(b))),
                    _ => None,
                },
                "abs" if args.len() == 1 => match args[0] {
                    JavaValue::Int(v) => Some(JavaValue::Int(v.wrapping_abs())),
                    JavaValue::Long(v) => Some(JavaValue::Long(v.wrapping_abs())),
                    JavaValue::Float(v) => Some(JavaValue::Float(v.abs())),
                    JavaValue::Double(v) => Some(JavaValue::Double(v.abs())),
                    _ => None,
                },
                "sin" if args.len() == 1 => args[0].as_double().ok().map(|a| JavaValue::Double(a.sin())),
                "cos" if args.len() == 1 => args[0].as_double().ok().map(|a| JavaValue::Double(a.cos())),
                "tan" if args.len() == 1 => args[0].as_double().ok().map(|a| JavaValue::Double(a.tan())),
                "sqrt" if args.len() == 1 => args[0].as_double().ok().map(|a| JavaValue::Double(a.sqrt())),
                "floor" if args.len() == 1 => args[0].as_double().ok().map(|a| JavaValue::Double(a.floor())),
                "ceil" if args.len() == 1 => args[0].as_double().ok().map(|a| JavaValue::Double(a.ceil())),
                "toRadians" if args.len() == 1 => args[0].as_double().ok().map(|a| JavaValue::Double(a.to_radians())),
                "toDegrees" if args.len() == 1 => args[0].as_double().ok().map(|a| JavaValue::Double(a.to_degrees())),
                _ => None,
            };
            if let Some(val) = res {
                return Some(Ok(Some(val)));
            }
            return None;
        }
        if class_name == "java/lang/StringBuffer" && args.is_empty() {
            if let Some(r_id) = receiver {
                match method_name {
                    "<init>" => {
                        let sid = heap.alloc_string("");
                        heap.set_field(r_id, "str", JavaValue::Object(Some(sid)));
                        heap.set_field(r_id, "cap", JavaValue::Int(16));
                        heap.set_field(r_id, "utf16_len", JavaValue::Int(0));
                        heap.set_field(r_id, "len_sid", JavaValue::Object(Some(sid)));
                        heap.set_field(r_id, "shared", JavaValue::Int(0));
                        return Some(Ok(None));
                    }
                    "toString" => {
                        if let Some(sid) = heap.get_field(r_id, "str").as_object().ok().flatten() {
                            heap.set_field(r_id, "shared", JavaValue::Int(1));
                            return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                        }
                    }
                    "length" => {
                        let sid = heap.get_field(r_id, "str").as_object().ok().flatten();
                        let len_sid = heap.get_field(r_id, "len_sid").as_object().ok().flatten();
                        let len = if sid.is_some() && sid == len_sid {
                            heap.get_field(r_id, "utf16_len").as_int().unwrap_or(0)
                        } else {
                            sid.and_then(|id| heap.get_string_length(id)).unwrap_or(0) as i32
                        };
                        return Some(Ok(Some(JavaValue::Int(len))));
                    }
                    _ => {}
                }
            }
        }
        if class_name == "java/lang/String" {
            if let Some(obj_id) = receiver {
                match method_name {
                    "length" if args.is_empty() => {
                        if let Some(ObjectData::String(s)) = heap.get(obj_id) {
                            return Some(Ok(Some(JavaValue::Int(s.encode_utf16().count() as i32))));
                        }
                    }
                    "isEmpty" if args.is_empty() => {
                        if let Some(ObjectData::String(s)) = heap.get(obj_id) {
                            return Some(Ok(Some(JavaValue::Int(if s.is_empty() { 1 } else { 0 }))));
                        }
                    }
                    "hashCode" if args.is_empty() => {
                        if let Some(ObjectData::String(s)) = heap.get(obj_id) {
                            let mut h: i32 = 0;
                            for u in s.encode_utf16() {
                                h = h.wrapping_mul(31).wrapping_add(u as i32);
                            }
                            return Some(Ok(Some(JavaValue::Int(h))));
                        }
                    }
                    "charAt" if args.len() == 1 && descriptor == "(I)C" => {
                        if let (Some(ObjectData::String(s)), Ok(idx)) =
                            (heap.get(obj_id), args[0].as_int())
                        {
                            if idx >= 0 {
                                if let Some(u) = s.encode_utf16().nth(idx as usize) {
                                    return Some(Ok(Some(JavaValue::Int(u as i32))));
                                }
                            }
                        }
                    }
                    "equals" if args.len() == 1 && descriptor == "(Ljava/lang/Object;)Z" => {
                        if let Some(ObjectData::String(s1)) = heap.get(obj_id) {
                            let eq = match args[0] {
                                JavaValue::Object(Some(other_id)) if other_id == obj_id => true,
                                JavaValue::Object(Some(other_id)) => matches!(
                                    heap.get(other_id),
                                    Some(ObjectData::String(s2)) if s1 == s2
                                ),
                                _ => false,
                            };
                            return Some(Ok(Some(JavaValue::Int(if eq { 1 } else { 0 }))));
                        }
                    }
                    "indexOf" if args.len() == 1 && descriptor == "(I)I" => {
                        if let (Some(ObjectData::String(s)), Ok(ch)) =
                            (heap.get(obj_id), args[0].as_int())
                        {
                            if (0..=0xFFFF).contains(&ch) {
                                let target = ch as u16;
                                let pos = s
                                    .encode_utf16()
                                    .position(|u| u == target)
                                    .map(|i| i as i32)
                                    .unwrap_or(-1);
                                return Some(Ok(Some(JavaValue::Int(pos))));
                            }
                            return Some(Ok(Some(JavaValue::Int(-1))));
                        }
                    }
                    _ => {}
                }
            }
            return None;
        }
        if class_name == "java/io/DataInputStream" {
            match method_name {
                "read" if args.is_empty() => {
                    return match Self::data_stream_read_bytes::<1>(heap, receiver) {
                        Ok([val]) => Some(Ok(Some(JavaValue::Int(val as i32)))),
                        Err(e) if e.contains("java/io/EOFException") => {
                            Some(Ok(Some(JavaValue::Int(-1))))
                        }
                        Err(e) => Some(Err(e)),
                    };
                }
                "readByte" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<1>(heap, receiver)
                            .map(|[b]| Some(JavaValue::Int(b as i8 as i32))),
                    );
                }
                "readUnsignedByte" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<1>(heap, receiver)
                            .map(|[b]| Some(JavaValue::Int(b as i32))),
                    );
                }
                "readBoolean" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<1>(heap, receiver)
                            .map(|[b]| Some(JavaValue::Int(if b != 0 { 1 } else { 0 }))),
                    );
                }
                "readShort" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<2>(heap, receiver)
                            .map(|bs| Some(JavaValue::Int(i16::from_be_bytes(bs) as i32))),
                    );
                }
                "readUnsignedShort" | "readChar" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<2>(heap, receiver)
                            .map(|bs| Some(JavaValue::Int(u16::from_be_bytes(bs) as i32))),
                    );
                }
                "readInt" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<4>(heap, receiver)
                            .map(|bs| Some(JavaValue::Int(i32::from_be_bytes(bs)))),
                    );
                }
                "readLong" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<8>(heap, receiver)
                            .map(|bs| Some(JavaValue::Long(i64::from_be_bytes(bs)))),
                    );
                }
                _ => return None,
            }
        }
        if class_name == "java/lang/Integer" {
            match method_name {
                "<init>" if descriptor == "(I)V" => {
                    if let Some(r_id) = receiver {
                        let v = args.first().copied().unwrap_or(JavaValue::Int(0));
                        heap.set_field(r_id, "value", v);
                    }
                    return Some(Ok(None));
                }
                "intValue" if args.is_empty() => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "byteValue" if args.is_empty() => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int((v as i8) as i32))));
                }
                "shortValue" if args.is_empty() => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int((v as i16) as i32))));
                }
                "longValue" if args.is_empty() => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Long(v as i64))));
                }
                "valueOf" if descriptor == "(I)Ljava/lang/Integer;" && args.len() == 1 => {
                    let v = args[0].as_int().unwrap_or(0);
                    let obj = heap.alloc_instance("java/lang/Integer");
                    heap.set_field(obj, "value", JavaValue::Int(v));
                    return Some(Ok(Some(JavaValue::Object(Some(obj)))));
                }
                _ => return None,
            }
        }
        if class_name == "java/lang/System" {
            match method_name {
                "currentTimeMillis" => {
                    if context.time_polls_this_tick >= 63 {
                        return None;
                    }
                    context.time_polls_this_tick = context.time_polls_this_tick.saturating_add(1);
                    return Some(Ok(Some(JavaValue::Long(
                        wall_clock_ms(current_time_ms) as i64,
                    ))));
                }
                "identityHashCode" => {
                    let h = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .map(|id| id.0 as i32)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(h))));
                }
                "arraycopy" if args.len() >= 5 => {
                    if Self::handle_arraycopy(args, heap).is_ok() {
                        return Some(Ok(None));
                    }
                    return None;
                }
                _ => return None,
            }
        }
        if method_name == "repaint" && (descriptor == "()V" || descriptor == "(IIII)V") {
            if let Some(disp_id) = receiver.or(context.current_displayable) {
                if context.current_displayable == Some(disp_id) {
                    context.repaint_requested = true;
                    context.request_repaint(disp_id);
                }
            }
            return Some(Ok(None));
        }
        if class_name == "com/nokia/mid/ui/DirectUtils" && method_name == "getDirectGraphics" {
            let g_id = args
                .first()
                .and_then(|v| v.as_object().ok())
                .flatten()
                .unwrap_or(ObjectId(0));
            if let Some((&dg_id, _)) = context.dg_to_graphics.iter().find(|(_, &v)| v == g_id) {
                if matches!(heap.get(dg_id), Some(ObjectData::Instance(inst)) if inst.class_name == "com/nokia/mid/ui/DirectGraphics") {
                    return Some(Ok(Some(JavaValue::Object(Some(dg_id)))));
                }
            }
            let dg_id = heap.alloc_instance("com/nokia/mid/ui/DirectGraphics");
            context.dg_to_graphics.insert(dg_id, g_id);
            return Some(Ok(Some(JavaValue::Object(Some(dg_id)))));
        }
        if class_name == "java/io/ByteArrayInputStream" && args.is_empty() {
            if let Some(id) = receiver {
                let r_id = Self::resolve_stream_source(heap, id);
                let pos = heap.get_field(r_id, "pos").as_int().unwrap_or(0);
                let count = heap.get_field(r_id, "count").as_int().unwrap_or(0);
                match method_name {
                    "read" => {
                        if pos >= count || pos < 0 {
                            return Some(Ok(Some(JavaValue::Int(-1))));
                        }
                        if let Some(bid) = heap.get_field(r_id, "buf").as_object().ok().flatten() {
                            if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(bid) {
                                if (pos as usize) < b.len() {
                                    let val = b[pos as usize] as u8 as i32;
                                    heap.set_field(r_id, "pos", JavaValue::Int(pos + 1));
                                    return Some(Ok(Some(JavaValue::Int(val))));
                                }
                            }
                        }
                        return Some(Ok(Some(JavaValue::Int(-1))));
                    }
                    "available" => {
                        return Some(Ok(Some(JavaValue::Int((count - pos).max(0)))));
                    }
                    _ => {}
                }
            }
        }
        if class_name == "javax/microedition/media/Player" && method_name == "getState" && args.is_empty() {
            let state = receiver
                .and_then(|r| context.players.get(&r))
                .map(|p| p.state)
                .unwrap_or(crate::media::manager::STATE_UNREALIZED);
            return Some(Ok(Some(JavaValue::Int(state))));
        }
        if class_name == "java/util/VectorEnumerator" && args.is_empty() {
            if let Some(r_id) = receiver {
                let cursor = heap.get_field(r_id, "cursor").as_int().unwrap_or(0);
                let arr_id = heap
                    .get_field(r_id, "array")
                    .as_object()
                    .ok()
                    .flatten()
                    .or_else(|| {
                        let target = heap.get_field(r_id, "target").as_object().ok().flatten()?;
                        heap.get_field(target, "elementData")
                            .as_object()
                            .ok()
                            .flatten()
                    });
                match method_name {
                    "hasMoreElements" => {
                        let len = arr_id
                            .and_then(|id| heap.get(id))
                            .and_then(|o| o.as_array())
                            .map(|a| a.len())
                            .unwrap_or(0);
                        return Some(Ok(Some(JavaValue::Int(
                            if cursor >= 0 && (cursor as usize) < len {
                                1
                            } else {
                                0
                            },
                        ))));
                    }
                    "nextElement" => {
                        if cursor >= 0 {
                            if let Some(aid) = arr_id {
                                if let Some(ObjectData::Array(ArrayData::Reference(v))) =
                                    heap.get(aid)
                                {
                                    let cur = cursor as usize;
                                    if cur < v.len() {
                                        let elem = v[cur];
                                        heap.set_field(r_id, "cursor", JavaValue::Int(cursor + 1));
                                        return Some(Ok(Some(JavaValue::Object(elem))));
                                    }
                                }
                            }
                        }
                        let exc = heap.alloc_instance("java/util/NoSuchElementException");
                        return Some(Err(format!(
                            "EXC:java/util/NoSuchElementException:{}",
                            exc.0
                        )));
                    }
                    _ => {}
                }
            }
        }
        if class_name == "java/util/Vector" && args.is_empty() {
            if let Some(r_id) = receiver {
                let count = heap.get_field(r_id, "elementCount").as_int().unwrap_or(0);
                match method_name {
                    "size" => return Some(Ok(Some(JavaValue::Int(count)))),
                    "isEmpty" => {
                        return Some(Ok(Some(JavaValue::Int(if count == 0 { 1 } else { 0 }))))
                    }
                    _ => {}
                }
            }
        }
        if class_name == "javax/microedition/lcdui/Image" {
            match method_name {
                "getWidth" if args.is_empty() => {
                    let w = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.width)
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(w))));
                }
                "getHeight" if args.is_empty() => {
                    let h = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.height)
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(h))));
                }
                "isMutable" if args.is_empty() => {
                    let m = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.is_mutable)
                        .unwrap_or(false);
                    return Some(Ok(Some(JavaValue::Int(if m { 1 } else { 0 }))));
                }
                _ => {}
            }
        }
        if class_name == "javax/microedition/lcdui/Font" && args.is_empty() {
            match method_name {
                "getHeight" | "getBaselinePosition" => {
                    let font = if let Some(fid) = receiver {
                        let face = heap.get_field(fid, "face").as_int().unwrap_or(0);
                        let style = heap.get_field(fid, "style").as_int().unwrap_or(0);
                        let size = heap.get_field(fid, "size").as_int().unwrap_or(0);
                        crate::midp::lcdui::font::FontSpec::new(face, style, size)
                    } else {
                        crate::midp::lcdui::font::FontSpec::default()
                    };
                    let val = if method_name == "getHeight" {
                        font.get_height()
                    } else {
                        font.get_baseline_position()
                    };
                    return Some(Ok(Some(JavaValue::Int(val))));
                }
                "getStyle" => {
                    let style = receiver
                        .map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(style))));
                }
                "getSize" => {
                    let size = receiver
                        .map(|fid| heap.get_field(fid, "size").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(size))));
                }
                _ => {}
            }
        }
        if matches!(
            class_name,
            "javax/microedition/lcdui/Graphics"
                | "javax/microedition/lcdui/Image"
                | "javax/microedition/lcdui/Font"
                | "com/nokia/mid/ui/DirectGraphics"
                | "javax/microedition/lcdui/game/Sprite"
                | "javax/microedition/lcdui/game/Layer"
                | "javax/microedition/lcdui/game/TiledLayer"
                | "javax/microedition/lcdui/game/LayerManager"
        ) {
            return Self::dispatch_lcdui_graphics(
                class_name,
                class_name,
                method_name,
                descriptor,
                receiver,
                args,
                heap,
                class_loader,
                context,
            );
        }
        None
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
        if class_name == "java/lang/Object" && method_name == "<init>" {
            return Ok(None);
        }
        let cls = j2me_core::vm::class_loader::normalize_class_name(class_name);
        let cls_s = cls.as_ref();
        let is_app_class = class_loader.classes.contains_key(cls_s);
        macro_rules! try_mod {
            ($call:expr) => {
                if let Some(res) = $call {
                    return res;
                }
            };
        }
        if matches!(
            method_name,
            "getClass" | "wait" | "notify" | "notifyAll"
        ) || (is_app_class && matches!(method_name, "hashCode" | "equals" | "toString"))
        {
            try_mod!(Self::dispatch_cldc_core(
                &cls,
                class_name,
                method_name,
                descriptor,
                receiver,
                args,
                heap,
                class_loader,
                scheduler,
                context,
                thread_idx
            ));
        }

        if !is_app_class {
            if cls_s.ends_with("Exception") || cls_s.ends_with("Error") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            }
            if cls_s.starts_with("java/lang/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_lang(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("java/util/") || cls_s.starts_with("java/security/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_util(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("java/io/") {
                if cls_s == "java/io/PrintStream" {
                    try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                }
                try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s == "javax/microedition/lcdui/Graphics" {
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
            } else if cls_s == "javax/microedition/lcdui/Image" || cls_s == "javax/microedition/lcdui/Font" {
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("javax/microedition/lcdui/game/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
            } else if cls_s.starts_with("javax/microedition/lcdui/") || cls_s.starts_with("javax/microedition/midlet/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("javax/microedition/m3g/") {
                try_mod!(Self::dispatch_m3g(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("com/mascotcapsule/") {
                try_mod!(Self::dispatch_mascot(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("javax/microedition/rms/") {
                try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("javax/microedition/media/") {
                try_mod!(Self::dispatch_vendor_media(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("javax/microedition/io/") || cls_s.starts_with("javax/bluetooth/") || cls_s.starts_with("javax/wireless/") {
                try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_lang(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_util(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
                try_mod!(Self::dispatch_vendor_media(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_m3g(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_mascot(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            }
        } else if let Some(base) = class_loader.nearest_builtin_super(&cls) {
            if matches!(
                base.as_str(),
                "javax/microedition/lcdui/game/Sprite"
                    | "javax/microedition/lcdui/game/TiledLayer"
                    | "javax/microedition/lcdui/game/Layer"
                    | "javax/microedition/lcdui/game/LayerManager"
            ) {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
            } else if base == "javax/microedition/lcdui/game/GameCanvas" {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
            } else if base.starts_with("javax/microedition/lcdui/")
                || base.starts_with("javax/microedition/midlet/")
                || base.starts_with("com/nokia/mid/ui/")
            {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if base.starts_with("java/io/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if base.starts_with("java/util/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_util(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if base.starts_with("java/lang/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_lang(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_lang(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_util(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
                try_mod!(Self::dispatch_vendor_media(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_m3g(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_mascot(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            }
        } else if class_loader.has_builtin_non_object_super(&cls)
            || cls.ends_with("Enumerator")
            || cls.ends_with("InputStream")
            || cls.ends_with("/Timer")
        {
            try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_cldc_lang(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_cldc_util(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
            try_mod!(Self::dispatch_vendor_media(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_m3g(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_mascot(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
        }

        // Targeted fallbacks for remaining JSR-179 & M3G Image.getReferences callers
        if cls == "javax/microedition/location/LocationProvider"
            && matches!(method_name, "getInstance" | "getLastKnownLocation")
        {
            return Ok(Some(JavaValue::NULL));
        }
        if cls == "javax/microedition/lcdui/Image"
            && method_name == "getReferences"
            && descriptor.contains("m3g/Object3D")
        {
            return Ok(Some(JavaValue::Int(0)));
        }

        // Universal java.lang.Object fallback for built-in classes that didn't override equals/hashCode/toString
        if (method_name == "equals" && descriptor == "(Ljava/lang/Object;)Z")
            || (method_name == "hashCode" && descriptor == "()I")
            || (method_name == "toString" && descriptor == "()Ljava/lang/String;")
        {
            try_mod!(Self::dispatch_cldc_core(
                &cls,
                class_name,
                method_name,
                descriptor,
                receiver,
                args,
                heap,
                class_loader,
                scheduler,
                context,
                thread_idx
            ));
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

    pub(in crate::bridge) fn handle_arraycopy(args: &[JavaValue], heap: &mut Heap) -> Result<(), ArrayCopyError> {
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

    pub(in crate::bridge) fn get_rms_name(receiver: Option<ObjectId>, heap: &Heap) -> String {
        receiver
            .and_then(|r| heap.get_field(r, "name").as_object().ok().flatten())
            .and_then(|id| heap.get_string_utf8(id))
            .unwrap_or_else(|| "default".to_string())
    }

    pub(in crate::bridge) fn decode_modified_utf8(bytes: &[u8]) -> Result<String, ()> {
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

    /// If `stream_id` is a custom guest Java `InputStream` subclass (without a native `buf` byte[]),
    /// synchronously drain its `read([BII)I` / `read([B)I` / `read()I` bytecode into a native
    /// `ByteArrayInputStream` so `DataInputStream` and `Image.createImage(InputStream)` work
    /// transparently on XOR/compressed/sliced custom streams.
    pub(in crate::bridge) fn materialize_guest_input_stream(
        stream_id: ObjectId,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Option<ObjectId> {
        let resolved = Self::resolve_stream_source(heap, stream_id);
        if let Some(buf_id) = heap.get_field(resolved, "buf").as_object().ok().flatten() {
            if heap.get(buf_id).map(|o| o.as_array().is_some()).unwrap_or(false) {
                return None;
            }
        }
        let cls_name = match heap.get(stream_id) {
            Some(ObjectData::Instance(inst)) => inst.class_name.clone(),
            _ => return None,
        };
        if cls_name == "java/io/InputStream"
            || cls_name == "java/io/ByteArrayInputStream"
            || cls_name == "java/io/DataInputStream"
        {
            return None;
        }

        // Prefer bulk read([BII)I or read([B)I for speed; fall back to read()I.
        let mode = class_loader
            .find_method(&cls_name, "read", "([BII)I")
            .map(|m| (3u8, m))
            .or_else(|| class_loader.find_method(&cls_name, "read", "([B)I").map(|m| (1u8, m)))
            .or_else(|| class_loader.find_method(&cls_name, "read", "()I").map(|m| (0u8, m)))?;

        let (arity, predecoded) = mode;
        let mut out_bytes: Vec<i8> = Vec::new();
        let chunk_arr_id = if arity > 0 {
            Some(heap.alloc_array(ArrayData::Byte(vec![0i8; 4096])))
        } else {
            None
        };

        const MAX_OUT_BYTES: usize = 4 * 1024 * 1024;
        const MAX_TOTAL_SLICES: usize = 500_000;
        let mut total_slices = 0usize;

        while out_bytes.len() < MAX_OUT_BYTES && total_slices < MAX_TOTAL_SLICES {
            let sentinel = j2me_core::vm::frame::Frame::new(
                "<native_stream_sentinel>".to_string(),
                "drain".to_string(),
                "()V".to_string(),
                std::sync::Arc::new(vec![
                    j2me_core::vm::instruction::Instruction::InvokeStatic {
                        class_name: "<native_stream_sentinel>".to_string(),
                        method_name: "done".to_string(),
                        descriptor: "()V".to_string(),
                    },
                ]),
                1,
                4,
                Vec::new(),
                std::sync::Arc::new(std::collections::HashMap::new()),
            );
            let mut method_frame = j2me_core::vm::frame::Frame::new(
                predecoded.class_name.clone(),
                predecoded.name.clone(),
                predecoded.descriptor.clone(),
                std::sync::Arc::clone(&predecoded.instructions),
                predecoded.max_locals.max(4),
                predecoded.max_stack.max(4),
                predecoded.exception_table.clone(),
                std::sync::Arc::clone(&predecoded.pc_map),
            );
            method_frame.method_id = predecoded.method_id;
            method_frame.set_local(0, JavaValue::Object(Some(stream_id)));
            if arity == 1 {
                if let Some(arr_id) = chunk_arr_id {
                    method_frame.set_local(1, JavaValue::Object(Some(arr_id)));
                }
            } else if arity == 3 {
                if let Some(arr_id) = chunk_arr_id {
                    method_frame.set_local(1, JavaValue::Object(Some(arr_id)));
                    method_frame.set_local(2, JavaValue::Int(0));
                    method_frame.set_local(3, JavaValue::Int(4096));
                }
            }

            let mut tmp_thread = j2me_core::threads::green_thread::GreenThread::new(
                j2me_core::threads::green_thread::ThreadId(u32::MAX),
                "stream-drain".to_string(),
                sentinel,
                None,
            );
            tmp_thread.strict_mode = context.strict_mode;
            tmp_thread.call_stack.push(method_frame);

            let mut ret_val: Option<i32> = None;
            let mut failed = false;
            while tmp_thread.call_stack.len() > 1 && total_slices < MAX_TOTAL_SLICES {
                total_slices += 1;
                let step = j2me_core::vm::interpreter::Interpreter::step_slice(
                    &mut tmp_thread,
                    class_loader,
                    heap,
                    5000,
                );
                match step {
                    j2me_core::vm::interpreter::StepResult::Continue
                    | j2me_core::vm::interpreter::StepResult::QuantumYield
                    | j2me_core::vm::interpreter::StepResult::Yield
                    | j2me_core::vm::interpreter::StepResult::MonitorEnter(_)
                    | j2me_core::vm::interpreter::StepResult::MonitorExit(_) => {}
                    j2me_core::vm::interpreter::StepResult::NativeCall {
                        class_name,
                        method_name,
                        descriptor,
                        receiver,
                        args,
                    } => {
                        if class_name == "<native_stream_sentinel>" {
                            break;
                        }
                        match Self::dispatch(
                            &class_name,
                            &method_name,
                            &descriptor,
                            receiver,
                            &args,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(Some(v)) => {
                                if let Some(f) = tmp_thread.call_stack.last_mut() {
                                    f.push(v);
                                }
                            }
                            Ok(None) => {}
                            Err(_) => {
                                failed = true;
                                break;
                            }
                        }
                    }
                    _ => {
                        failed = true;
                        break;
                    }
                }
            }

            if failed || tmp_thread.call_stack.len() != 1 {
                break;
            }
            if let Some(f) = tmp_thread.call_stack.first_mut() {
                if let Ok(v) = f.pop_int() {
                    ret_val = Some(v);
                }
            }
            match ret_val {
                Some(n) if arity == 0 => {
                    if n < 0 {
                        break;
                    }
                    out_bytes.push((n & 0xFF) as u8 as i8);
                }
                Some(n) if n > 0 => {
                    let count = (n as usize).min(4096);
                    if let Some(arr_id) = chunk_arr_id {
                        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(arr_id) {
                            out_bytes.extend_from_slice(&b[..count.min(b.len())]);
                        }
                    }
                }
                _ => break,
            }
        }

        let len = out_bytes.len() as i32;
        let arr_id = heap.alloc_array(ArrayData::Byte(out_bytes));
        let bais_id = heap.alloc_instance("java/io/ByteArrayInputStream");
        heap.set_field(bais_id, "buf", JavaValue::Object(Some(arr_id)));
        heap.set_field(bais_id, "pos", JavaValue::Int(0));
        heap.set_field(bais_id, "mark", JavaValue::Int(0));
        heap.set_field(bais_id, "count", JavaValue::Int(len));
        Some(bais_id)
    }

    /// Reads up to `max_bytes` from a custom guest `InputStream` subclass by invoking its
    /// overridden `read()I` method synchronously, used by inherited `InputStream.read([B)/([BII)/skip(J)`.
    pub(in crate::bridge) fn read_guest_input_stream_chunk(
        stream_id: ObjectId,
        max_bytes: usize,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Option<Vec<i8>> {
        let cls_name = match heap.get(stream_id) {
            Some(ObjectData::Instance(inst)) => inst.class_name.clone(),
            _ => return None,
        };
        let predecoded = class_loader.find_method(&cls_name, "read", "()I")?;
        let capped = max_bytes.min(1024 * 1024);
        let mut out_bytes = Vec::with_capacity(capped.min(4096));
        let mut total_slices = 0usize;
        const MAX_TOTAL_SLICES: usize = 500_000;

        while out_bytes.len() < capped && total_slices < MAX_TOTAL_SLICES {
            let sentinel = j2me_core::vm::frame::Frame::new(
                "<native_stream_sentinel>".to_string(),
                "drain".to_string(),
                "()V".to_string(),
                std::sync::Arc::new(vec![
                    j2me_core::vm::instruction::Instruction::InvokeStatic {
                        class_name: "<native_stream_sentinel>".to_string(),
                        method_name: "done".to_string(),
                        descriptor: "()V".to_string(),
                    },
                ]),
                1,
                4,
                Vec::new(),
                std::sync::Arc::new(std::collections::HashMap::new()),
            );
            let mut method_frame = j2me_core::vm::frame::Frame::new(
                predecoded.class_name.clone(),
                predecoded.name.clone(),
                predecoded.descriptor.clone(),
                std::sync::Arc::clone(&predecoded.instructions),
                predecoded.max_locals.max(2),
                predecoded.max_stack.max(4),
                predecoded.exception_table.clone(),
                std::sync::Arc::clone(&predecoded.pc_map),
            );
            method_frame.method_id = predecoded.method_id;
            method_frame.set_local(0, JavaValue::Object(Some(stream_id)));

            let mut tmp_thread = j2me_core::threads::green_thread::GreenThread::new(
                j2me_core::threads::green_thread::ThreadId(u32::MAX),
                "stream-chunk".to_string(),
                sentinel,
                None,
            );
            tmp_thread.strict_mode = context.strict_mode;
            tmp_thread.call_stack.push(method_frame);

            let mut failed = false;
            while tmp_thread.call_stack.len() > 1 && total_slices < MAX_TOTAL_SLICES {
                total_slices += 1;
                let step = j2me_core::vm::interpreter::Interpreter::step_slice(
                    &mut tmp_thread,
                    class_loader,
                    heap,
                    5000,
                );
                match step {
                    j2me_core::vm::interpreter::StepResult::Continue
                    | j2me_core::vm::interpreter::StepResult::QuantumYield
                    | j2me_core::vm::interpreter::StepResult::Yield
                    | j2me_core::vm::interpreter::StepResult::MonitorEnter(_)
                    | j2me_core::vm::interpreter::StepResult::MonitorExit(_) => {}
                    j2me_core::vm::interpreter::StepResult::NativeCall {
                        class_name,
                        method_name,
                        descriptor,
                        receiver,
                        args,
                    } => {
                        if class_name == "<native_stream_sentinel>" {
                            break;
                        }
                        match Self::dispatch(
                            &class_name,
                            &method_name,
                            &descriptor,
                            receiver,
                            &args,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(Some(v)) => {
                                if let Some(f) = tmp_thread.call_stack.last_mut() {
                                    f.push(v);
                                }
                            }
                            Ok(None) => {}
                            Err(_) => {
                                failed = true;
                                break;
                            }
                        }
                    }
                    _ => {
                        failed = true;
                        break;
                    }
                }
            }

            if failed || tmp_thread.call_stack.len() != 1 {
                break;
            }
            let byte_val = tmp_thread
                .call_stack
                .first_mut()
                .and_then(|f| f.pop_int().ok())
                .unwrap_or(-1);
            if byte_val < 0 {
                break;
            }
            out_bytes.push((byte_val & 0xFF) as u8 as i8);
        }
        Some(out_bytes)
    }

    /// Reads `N` big-endian bytes from a `DataInputStream` with a single stream/field resolution
    /// (avoids 2×/4×/8× redundant heap & HashMap lookups for `readShort`/`readInt`/`readLong`).
    #[inline]
    pub(in crate::bridge) fn data_stream_read_bytes<const N: usize>(
        heap: &mut Heap,
        dis_id: Option<ObjectId>,
    ) -> Result<[u8; N], String> {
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

        if pos < 0 || pos.saturating_add(N as i32) > count {
            let exc_id = heap.alloc_instance("java/io/EOFException");
            return Err(format!("EXC:java/io/EOFException:{}", exc_id.0));
        }

        let start = pos as usize;
        let end = start + N;
        let mut out = [0u8; N];
        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(buf_id) {
            if end > b.len() {
                let exc_id = heap.alloc_instance("java/io/EOFException");
                return Err(format!("EXC:java/io/EOFException:{}", exc_id.0));
            }
            for (dst, &src) in out.iter_mut().zip(&b[start..end]) {
                *dst = src as u8;
            }
            heap.set_field(in_stream, "pos", JavaValue::Int(pos + N as i32));
            return Ok(out);
        }

        let exc_id = heap.alloc_instance("java/io/IOException");
        Err(format!("EXC:java/io/IOException:{}", exc_id.0))
    }

    /// Reads `len` bytes from a `DataInputStream` in a single stream/field lookup.
    pub(in crate::bridge) fn data_stream_read_vec(
        heap: &mut Heap,
        dis_id: Option<ObjectId>,
        len: usize,
    ) -> Result<Vec<u8>, String> {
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

        let len_i32 = match i32::try_from(len) {
            Ok(v) => v,
            Err(_) => {
                let exc_id = heap.alloc_instance("java/io/EOFException");
                return Err(format!("EXC:java/io/EOFException:{}", exc_id.0));
            }
        };
        if pos < 0 || pos.saturating_add(len_i32) > count {
            let exc_id = heap.alloc_instance("java/io/EOFException");
            return Err(format!("EXC:java/io/EOFException:{}", exc_id.0));
        }

        let start = pos as usize;
        let end = start + len;
        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(buf_id) {
            if end > b.len() {
                let exc_id = heap.alloc_instance("java/io/EOFException");
                return Err(format!("EXC:java/io/EOFException:{}", exc_id.0));
            }
            let out: Vec<u8> = b[start..end].iter().map(|&v| v as u8).collect();
            heap.set_field(in_stream, "pos", JavaValue::Int(pos + len_i32));
            return Ok(out);
        }

        let exc_id = heap.alloc_instance("java/io/IOException");
        Err(format!("EXC:java/io/IOException:{}", exc_id.0))
    }

    #[inline]
    pub(in crate::bridge) fn data_stream_read_u8(
        heap: &mut Heap,
        dis_id: Option<ObjectId>,
    ) -> Result<u8, String> {
        Self::data_stream_read_bytes::<1>(heap, dis_id).map(|[b]| b)
    }

    pub(in crate::bridge) fn stream_read_bytes(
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

    pub(in crate::bridge) fn output_stream_write_bytes(heap: &mut Heap, receiver: Option<ObjectId>, bytes: &[i8]) {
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

    pub(in crate::bridge) fn output_stream_write_byte(heap: &mut Heap, receiver: Option<ObjectId>, b: i8) {
        Self::output_stream_write_bytes(heap, receiver, &[b]);
    }

    pub(in crate::bridge) fn decode_string_bytes(bytes: &[u8], enc: Option<&str>) -> String {
        crate::cldc::encoding::decode_bytes(bytes, enc.unwrap_or("UTF-8"))
    }

    pub(in crate::bridge) fn encode_string_bytes(s: &str, enc: Option<&str>) -> Vec<u8> {
        // Default CLDC/MIDP platform encoding (`microedition.encoding = ISO-8859-1`,
        // or CP1251 when Cyrillic is present): strictly 1 byte per char.
        let default_enc = if s
            .chars()
            .any(|c| (0x0400..=0x045F).contains(&(c as u32)))
        {
            "windows-1251"
        } else {
            "ISO-8859-1"
        };
        crate::cldc::encoding::encode_string(s, enc.unwrap_or(default_enc))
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

    /// Compares two Java objects for equality, invoking a guest class's overridden
    /// `equals(Ljava/lang/Object;)Z` method when present.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::bridge) fn java_objects_equal_vm(
        a: Option<ObjectId>,
        b: Option<ObjectId>,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Result<bool, String> {
        if Self::java_objects_equal(heap, a, b) {
            return Ok(true);
        }
        let (Some(id_a), Some(id_b)) = (a, b) else {
            return Ok(false);
        };
        if heap.get_string_utf8(id_a).is_some() || heap.get_string_utf8(id_b).is_some() {
            return Ok(false);
        }
        let Some(cls_a) = heap
            .get(id_a)
            .and_then(|o| o.as_instance())
            .map(|i| i.class_name.clone())
        else {
            return Ok(false);
        };
        let Some(predecoded) = class_loader.find_method(&cls_a, "equals", "(Ljava/lang/Object;)Z")
        else {
            return Ok(false);
        };
        if predecoded.instructions.is_empty() || predecoded.class_name == "java/lang/Object" {
            return Ok(false);
        }

        Self::eval_vm_int_method(
            predecoded,
            &[JavaValue::Object(Some(id_a)), JavaValue::Object(Some(id_b))],
            0,
            heap,
            class_loader,
            scheduler,
            context,
            thread_idx,
        )
        .map(|v| v != 0)
    }

    /// Evaluates `key.hashCode()` for Hashtable bucketing (fast paths for null, String, Integer/Long, Object).
    pub(in crate::bridge) fn java_object_hashcode_vm(
        key: Option<ObjectId>,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Result<i32, String> {
        let Some(id) = key else {
            return Ok(0);
        };
        if let Some(s) = heap.get_string_utf8(id) {
            let h = s
                .encode_utf16()
                .fold(0i32, |acc, c| acc.wrapping_mul(31).wrapping_add(c as i32));
            return Ok(h);
        }
        let Some(cls_name) = heap
            .get(id)
            .and_then(|o| o.as_instance())
            .map(|i| i.class_name.clone())
        else {
            return Ok(id.0 as i32);
        };
        if cls_name == "java/lang/Integer" {
            return Ok(heap.get_field(id, "value").as_int().unwrap_or(id.0 as i32));
        }
        if cls_name == "java/lang/Long" {
            let v = heap.get_field(id, "value").as_long().unwrap_or(0) as u64;
            return Ok(((v ^ (v >> 32)) as u32) as i32);
        }
        let Some(predecoded) = class_loader.find_method(&cls_name, "hashCode", "()I") else {
            return Ok(0);
        };
        if predecoded.instructions.is_empty() || predecoded.class_name == "java/lang/Object" {
            return Ok(0);
        }
        Self::eval_vm_int_method(
            predecoded,
            &[JavaValue::Object(Some(id))],
            id.0 as i32,
            heap,
            class_loader,
            scheduler,
            context,
            thread_idx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_vm_int_method(
        predecoded: std::sync::Arc<j2me_core::vm::class_loader::PredecodedMethod>,
        locals: &[JavaValue],
        default_ret: i32,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Result<i32, String> {
        std::thread_local! {
            static EVAL_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        }
        let depth = EVAL_DEPTH.with(|d| d.get());
        if depth >= 8 {
            return Ok(default_ret);
        }
        EVAL_DEPTH.with(|d| d.set(depth + 1));
        struct DepthGuard;
        impl Drop for DepthGuard {
            fn drop(&mut self) {
                EVAL_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
            }
        }
        let _guard = DepthGuard;

        let sentinel = j2me_core::vm::frame::Frame::new(
            "<native_equals_sentinel>".to_string(),
            "done".to_string(),
            "()V".to_string(),
            std::sync::Arc::new(vec![
                j2me_core::vm::instruction::Instruction::InvokeStatic {
                    class_name: "<native_equals_sentinel>".to_string(),
                    method_name: "done".to_string(),
                    descriptor: "()V".to_string(),
                },
            ]),
            1,
            4,
            Vec::new(),
            std::sync::Arc::new(std::collections::HashMap::new()),
        );
        let mut method_frame = j2me_core::vm::frame::Frame::new(
            predecoded.class_name.clone(),
            predecoded.name.clone(),
            predecoded.descriptor.clone(),
            std::sync::Arc::clone(&predecoded.instructions),
            predecoded.max_locals.max(locals.len().max(1)),
            predecoded.max_stack.max(4),
            predecoded.exception_table.clone(),
            std::sync::Arc::clone(&predecoded.pc_map),
        );
        method_frame.method_id = predecoded.method_id;
        for (idx, val) in locals.iter().enumerate() {
            method_frame.set_local(idx, *val);
        }

        let mut tmp_thread = j2me_core::threads::green_thread::GreenThread::new(
            j2me_core::threads::green_thread::ThreadId(u32::MAX),
            "equals-eval".to_string(),
            sentinel,
            None,
        );
        tmp_thread.strict_mode = context.strict_mode;
        tmp_thread.call_stack.push(method_frame);

        let mut slices = 0usize;
        const MAX_EQUALS_SLICES: usize = 200;
        while tmp_thread.call_stack.len() > 1 && slices < MAX_EQUALS_SLICES {
            slices += 1;
            let step = j2me_core::vm::interpreter::Interpreter::step_slice(
                &mut tmp_thread,
                class_loader,
                heap,
                5000,
            );
            match step {
                j2me_core::vm::interpreter::StepResult::Continue
                | j2me_core::vm::interpreter::StepResult::QuantumYield
                | j2me_core::vm::interpreter::StepResult::Yield
                | j2me_core::vm::interpreter::StepResult::MonitorEnter(_)
                | j2me_core::vm::interpreter::StepResult::MonitorExit(_) => {}
                j2me_core::vm::interpreter::StepResult::NativeCall {
                    class_name,
                    method_name,
                    descriptor,
                    receiver,
                    args,
                } => {
                    if class_name == "<native_equals_sentinel>" {
                        break;
                    }
                    match Self::dispatch(
                        &class_name,
                        &method_name,
                        &descriptor,
                        receiver,
                        &args,
                        heap,
                        class_loader,
                        scheduler,
                        context,
                        thread_idx,
                    ) {
                        Ok(Some(v)) => {
                            if let Some(f) = tmp_thread.call_stack.last_mut() {
                                f.push(v);
                            }
                        }
                        Ok(None) => {}
                        Err(e) => return Err(e),
                    }
                }
                j2me_core::vm::interpreter::StepResult::UnhandledException(exc_id) => {
                    let exc_cls = heap
                        .get(exc_id)
                        .and_then(|o| o.as_instance())
                        .map(|i| i.class_name.clone())
                        .unwrap_or_else(|| "java/lang/RuntimeException".to_string());
                    return Err(format!("EXC:{}:{}", exc_cls, exc_id.0));
                }
                _ => return Ok(default_ret),
            }
        }

        if tmp_thread.call_stack.len() != 1 {
            return Ok(default_ret);
        }
        Ok(tmp_thread
            .call_stack
            .first_mut()
            .and_then(|f| f.pop_int().ok())
            .unwrap_or(default_ret))
    }
}

#[cfg(test)]
mod vm_tests {
    use super::*;
    use crate::midp::lcdui::image::make_rgba;
    use j2me_core::threads::green_thread::ThreadState;
    use j2me_core::vm::frame::Frame;
    use std::sync::Arc;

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
