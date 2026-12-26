//! Zero-allocation inline fast paths for `java/lang/*` and `java/util/*` hot calls.

use crate::bridge::context::VmContext;
use crate::bridge::native_bridge::{wall_clock_ms, NativeBridge};
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;

impl NativeBridge {
    /// Returns the backing `java.lang.String` of a `StringBuffer`/`StringBuilder` and marks
    /// `shared = 1` (copy-on-write) so any subsequent mutation allocates a fresh string instead
    /// of mutating the already-returned immutable `String`.
    #[inline(always)]
    pub(in crate::bridge) fn string_buffer_to_string(
        heap: &mut Heap,
        r_id: ObjectId,
    ) -> ObjectId {
        if let Some(sid) = heap.get_field(r_id, "str").as_object().ok().flatten() {
            heap.set_field(r_id, "shared", JavaValue::Int(1));
            sid
        } else {
            let sid = heap.alloc_string("");
            heap.set_field(r_id, "str", JavaValue::Object(Some(sid)));
            heap.set_field(r_id, "shared", JavaValue::Int(1));
            sid
        }
    }

    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    pub(in crate::bridge) fn dispatch_inline_lang(
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        context: &mut VmContext,
        current_time_ms: u64,
    ) -> Option<Result<Option<JavaValue>, String>> {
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
                        let sid = Self::string_buffer_to_string(heap, r_id);
                        return Some(Ok(Some(JavaValue::Object(Some(sid)))));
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
        None
    }
}
