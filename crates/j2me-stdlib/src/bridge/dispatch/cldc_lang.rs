//! CLDC 1.1 java/lang: String, StringBuffer, boxed primitives, WeakReference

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
    /// Replaces a `StringBuffer`/`StringBuilder`'s backing string with a newly allocated
    /// unshared `java.lang.String`, keeping `utf16_len`/`len_sid` synchronized and clearing
    /// `shared = 0` so subsequent `append()` calls can mutate in place without CoW copies.
    fn set_string_buffer_content(heap: &mut Heap, r_id: ObjectId, content: &str) {
        let new_sid = heap.alloc_string(content);
        let utf16_len = if content.is_ascii() {
            content.len() as i32
        } else {
            content.encode_utf16().count() as i32
        };
        heap.set_field(r_id, "str", JavaValue::Object(Some(new_sid)));
        heap.set_field(r_id, "utf16_len", JavaValue::Int(utf16_len));
        heap.set_field(r_id, "len_sid", JavaValue::Object(Some(new_sid)));
        heap.set_field(r_id, "shared", JavaValue::Int(0));
    }

    #[allow(clippy::too_many_arguments, clippy::ptr_arg, clippy::needless_borrow, clippy::collapsible_match, unused_variables)]
    pub(in crate::bridge) fn dispatch_cldc_lang(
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
                                    return Some(Err("EXC:java/lang/StringIndexOutOfBoundsException: offset is negative".to_string()));
                                }
                                let offset = offset_i as usize;
                                let actual_len = match len_i {
                                    Some(l) => {
                                        if l < 0 {
                                            return Some(Err("EXC:java/lang/StringIndexOutOfBoundsException: length is negative".to_string()));
                                        }
                                        l as usize
                                    }
                                    None => b.len().saturating_sub(offset),
                                };
                                if offset + actual_len > b.len() {
                                    return Some(Err("EXC:java/lang/StringIndexOutOfBoundsException: offset + length exceeds byte array length".to_string()));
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
                                    return Some(Err("EXC:java/lang/StringIndexOutOfBoundsException: offset is negative".to_string()));
                                }
                                let offset = offset_i as usize;
                                let actual_len = match len_i {
                                    Some(l) => {
                                        if l < 0 {
                                            return Some(Err("EXC:java/lang/StringIndexOutOfBoundsException: length is negative".to_string()));
                                        }
                                        l as usize
                                    }
                                    None => c.len().saturating_sub(offset),
                                };
                                if offset + actual_len > c.len() {
                                    return Some(Err("EXC:java/lang/StringIndexOutOfBoundsException: offset + length exceeds char array length".to_string()));
                                }
                                let chars: String =
                                    String::from_utf16_lossy(&c[offset..offset + actual_len]);
                                heap.set_string(r_id, &chars);
                            }
                            Some(ObjectData::Instance(inst))
                                if inst.class_name == "java/lang/StringBuffer"
                                    || inst.class_name == "java/lang/StringBuilder" =>
                            {
                                let s = heap
                                    .get_field(obj_id, "str")
                                    .as_object()
                                    .ok()
                                    .flatten()
                                    .and_then(|sid| heap.get_string_utf8(sid))
                                    .unwrap_or_default();
                                heap.set_string(r_id, &s);
                            }
                            _ => {
                                let s = heap.get_string_utf8(obj_id).unwrap_or_default();
                                heap.set_string(r_id, &s);
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "length" => {
                    let r_id = match receiver {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };
                    let len = heap.get_string_length(r_id).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(len as i32))));
                }
                "charAt" => {
                    let r_id = match receiver {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };
                    let idx_i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if idx_i < 0 {
                        let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }
                    if let Some(ch) = heap.get_string_char_at(r_id, idx_i as usize) {
                        return Some(Ok(Some(JavaValue::Int(ch as i32))));
                    } else {
                        let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                            exc.0
                        )));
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
                            return Some(Err(format!(
                                "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                exc.0
                            )));
                        }
                        let sub = &s[start_i as usize..end_i as usize];
                        let sid = heap.alloc_string(sub);
                        return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                    } else {
                        let utf16: Vec<u16> = s.encode_utf16().collect();
                        let end_i = end_opt.unwrap_or(utf16.len() as i32);
                        if start_i < 0
                            || end_i < 0
                            || (start_i as usize) > (end_i as usize)
                            || (end_i as usize) > utf16.len()
                        {
                            let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                            return Some(Err(format!(
                                "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                exc.0
                            )));
                        }
                        let sub = String::from_utf16_lossy(&utf16[start_i as usize..end_i as usize]);
                        let sid = heap.alloc_string(&sub);
                        return Some(Ok(Some(JavaValue::Object(Some(sid)))));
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
                            return Some(Err(format!(
                                "EXC:java/lang/NullPointerException:{}",
                                exc.0
                            )));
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
                            return Some(Err(format!(
                                "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                exc.0
                            )));
                        }
                        let count = (src_end - src_begin) as usize;
                        match heap.get_mut(dst_id) {
                            Some(ObjectData::Array(ArrayData::Char(dst_chars))) => {
                                let dst_idx = dst_begin as usize;
                                if dst_idx + count > dst_chars.len() {
                                    let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                        exc.0
                                    )));
                                }
                                for (i, &byte) in b[src_begin as usize..src_end as usize].iter().enumerate() {
                                    dst_chars[dst_idx + i] = byte as u16;
                                }
                            }
                            _ => {
                                let exc = heap.alloc_instance("java/lang/ArrayStoreException");
                                return Some(Err(format!(
                                    "EXC:java/lang/ArrayStoreException:{}",
                                    exc.0
                                )));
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
                            return Some(Err(format!(
                                "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                exc.0
                            )));
                        }
                        let count = (src_end - src_begin) as usize;
                        match heap.get_mut(dst_id) {
                            Some(ObjectData::Array(ArrayData::Char(dst_chars))) => {
                                let dst_idx = dst_begin as usize;
                                if dst_idx + count > dst_chars.len() {
                                    let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                                        exc.0
                                    )));
                                }
                                dst_chars[dst_idx..dst_idx + count]
                                    .copy_from_slice(&utf16[src_begin as usize..src_end as usize]);
                            }
                            _ => {
                                let exc = heap.alloc_instance("java/lang/ArrayStoreException");
                                return Some(Err(format!(
                                    "EXC:java/lang/ArrayStoreException:{}",
                                    exc.0
                                )));
                            }
                        }
                    }
                    return Some(Ok(None));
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
                        return Some(Ok(Some(JavaValue::Int(pos))));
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
                        return Some(Ok(Some(JavaValue::Int(found))));
                    }
                    return Some(Ok(Some(JavaValue::Int(-1))));
                }
                "lastIndexOf" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let utf16: Vec<u16> = s.encode_utf16().collect();
                    let len = utf16.len();
                    let from_opt = args.get(1).and_then(|v| v.as_int().ok());
                    if let Ok(ch) = args.first().copied().unwrap_or(JavaValue::Int(0)).as_int() {
                        let max_idx = match from_opt {
                            Some(f) if f < 0 => return Some(Ok(Some(JavaValue::Int(-1)))),
                            Some(f) => (f as usize).min(len.saturating_sub(1)),
                            None => len.saturating_sub(1),
                        };
                        if len == 0 {
                            return Some(Ok(Some(JavaValue::Int(-1))));
                        }
                        let ch_u16 = ch as u16;
                        let pos = (0..=max_idx)
                            .rev()
                            .find(|&i| utf16[i] == ch_u16)
                            .map(|i| i as i32)
                            .unwrap_or(-1);
                        return Some(Ok(Some(JavaValue::Int(pos))));
                    } else if let Ok(str_opt) = args.first().copied().unwrap_or(JavaValue::NULL).as_object() {
                        let Some(str_id) = str_opt else {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        };
                        let target: Vec<u16> = heap
                            .get_string_utf8(str_id)
                            .unwrap_or_default()
                            .encode_utf16()
                            .collect();
                        let from_i = from_opt.unwrap_or(len as i32);
                        if from_i < 0 {
                            return Some(Ok(Some(JavaValue::Int(-1))));
                        }
                        if target.is_empty() {
                            return Some(Ok(Some(JavaValue::Int((from_i as usize).min(len) as i32))));
                        }
                        if target.len() > len {
                            return Some(Ok(Some(JavaValue::Int(-1))));
                        }
                        let max_start = (from_i as usize).min(len - target.len());
                        let pos = (0..=max_start)
                            .rev()
                            .find(|&i| utf16[i..i + target.len()] == target[..])
                            .map(|i| i as i32)
                            .unwrap_or(-1);
                        return Some(Ok(Some(JavaValue::Int(pos))));
                    }
                    return Some(Ok(Some(JavaValue::Int(-1))));
                }
                "startsWith" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let prefix_id = args[0].as_object().ok().flatten();
                    let prefix = prefix_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    return Some(Ok(Some(JavaValue::Int(if s.starts_with(&prefix) {
                        1
                    } else {
                        0
                    }))));
                }
                "endsWith" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let suffix_id = args[0].as_object().ok().flatten();
                    let suffix = suffix_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    return Some(Ok(Some(JavaValue::Int(if s.ends_with(&suffix) {
                        1
                    } else {
                        0
                    }))));
                }
                "equals" => {
                    let s1 = receiver.and_then(|r| heap.get_string_utf8(r));
                    let s2 = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id));
                    let eq = s1.is_some() && s1 == s2;
                    return Some(Ok(Some(JavaValue::Int(if eq { 1 } else { 0 }))));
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
                    return Some(Ok(Some(JavaValue::Int(if eq { 1 } else { 0 }))));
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
                    return Some(Ok(Some(JavaValue::Int(s1.cmp(&s2) as i32))));
                }
                "toCharArray" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let chars: Vec<u16> = s.encode_utf16().collect();
                    let aid = heap.alloc_array(ArrayData::Char(chars));
                    return Some(Ok(Some(JavaValue::Object(Some(aid)))));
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
                    return Some(Ok(Some(JavaValue::Object(Some(aid)))));
                }
                "valueOf" => {
                    let s = if let Some(first) = args.first() {
                        match first {
                            JavaValue::Int(i) => {
                                if descriptor.contains('C') {
                                    String::from_utf16_lossy(&[*i as u16])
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
                                        String::from_utf16_lossy(slice)
                                    } else {
                                        String::from_utf16_lossy(chars)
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
                                                    return Some(Ok(None));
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
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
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
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "toLowerCase" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let sid = heap.alloc_string(&s.to_lowercase());
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "toUpperCase" => {
                    let s = receiver
                        .and_then(|r| heap.get_string_utf8(r))
                        .unwrap_or_default();
                    let sid = heap.alloc_string(&s.to_uppercase());
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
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
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "intern" => {
                    if let Some(r_id) = receiver {
                        let interned = heap.intern_existing_string(r_id);
                        return Some(Ok(Some(JavaValue::Object(Some(interned)))));
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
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
                            return Some(Ok(Some(JavaValue::Int(0))));
                        };

                    if toffset_raw < 0 || ooffset_raw < 0 || len_raw < 0 {
                        return Some(Ok(Some(JavaValue::Int(0))));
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
                        return Some(Ok(Some(JavaValue::Int(0))));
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
                        return Some(Ok(Some(JavaValue::Int(0))));
                    }
                    return Some(Ok(Some(JavaValue::Int(1))));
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
                        return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                    } else {
                        return Some(Ok(Some(JavaValue::Object(Some(r_id)))));
                    }
                }
                _ => {}
            }
        }

        // 11. java/lang/StringBuffer & java/lang/StringBuilder
        if cls == "java/lang/StringBuffer" || cls == "java/lang/StringBuilder" {
            match method_name {
                "<init>" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let mut init_cap: i32 = 16;
                    let mut init_utf16_len: i32 = 0;
                    let init_s = if descriptor == "(I)V" {
                        let cap = args.first().and_then(|v| v.as_int().ok()).unwrap_or(16);
                        if cap < 0 {
                            let exc = heap.alloc_instance("java/lang/NegativeArraySizeException");
                            return Some(Err(format!(
                                "EXC:java/lang/NegativeArraySizeException:{}",
                                exc.0
                            )));
                        }
                        init_cap = cap;
                        String::new()
                    } else if let Some(arg) = args.first() {
                        if let Ok(Some(sid)) = arg.as_object() {
                            let s = heap.get_string_utf8(sid).unwrap_or_default();
                            init_utf16_len = if s.is_ascii() {
                                s.len() as i32
                            } else {
                                s.encode_utf16().count() as i32
                            };
                            init_cap = init_utf16_len.saturating_add(16);
                            s
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    };
                    let sid = heap.alloc_string(&init_s);
                    heap.set_field(r_id, "str", JavaValue::Object(Some(sid)));
                    heap.set_field(r_id, "cap", JavaValue::Int(init_cap));
                    heap.set_field(r_id, "utf16_len", JavaValue::Int(init_utf16_len));
                    heap.set_field(r_id, "len_sid", JavaValue::Object(Some(sid)));
                    heap.set_field(r_id, "shared", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "append" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let app = if let Some(first) = args.first() {
                        match first {
                            JavaValue::Int(i) => {
                                if descriptor.contains('C') {
                                    String::from_utf16_lossy(&[*i as u16])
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
                                        String::from_utf16_lossy(slice)
                                    } else {
                                        String::from_utf16_lossy(chars)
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
                    let app_utf16 = if app.is_ascii() {
                        app.len() as i32
                    } else {
                        app.encode_utf16().count() as i32
                    };
                    let existing_sid = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten();
                    let is_shared = heap.get_field(r_id, "shared").as_int().unwrap_or(0) != 0;
                    let cached_sid = heap
                        .get_field(r_id, "len_sid")
                        .as_object()
                        .ok()
                        .flatten();
                    let cached_len_valid = existing_sid.is_some() && existing_sid == cached_sid;
                    let prev_utf16 = if cached_len_valid {
                        heap.get_field(r_id, "utf16_len").as_int().unwrap_or(0)
                    } else {
                        existing_sid
                            .and_then(|id| heap.get_string_length(id))
                            .unwrap_or(0) as i32
                    };
                    let needed = prev_utf16.saturating_add(app_utf16);
                    let cur_cap = heap.get_field(r_id, "cap").as_int().unwrap_or(16);
                    if needed > cur_cap {
                        let next_cap = needed.max(cur_cap.saturating_mul(2).saturating_add(2));
                        heap.set_field(r_id, "cap", JavaValue::Int(next_cap));
                    }
                    let final_sid = if let (Some(sid), false) = (existing_sid, is_shared) {
                        if let Some(ObjectData::String(s)) = heap.get_mut(sid) {
                            s.push_str(&app);
                            sid
                        } else {
                            let new_sid = heap.alloc_string(&app);
                            heap.set_field(r_id, "str", JavaValue::Object(Some(new_sid)));
                            new_sid
                        }
                    } else {
                        let mut new_str = existing_sid
                            .and_then(|id| heap.get_string_utf8(id))
                            .unwrap_or_default();
                        new_str.push_str(&app);
                        let new_sid = heap.alloc_string(&new_str);
                        heap.set_field(r_id, "str", JavaValue::Object(Some(new_sid)));
                        heap.set_field(r_id, "shared", JavaValue::Int(0));
                        new_sid
                    };
                    heap.set_field(r_id, "utf16_len", JavaValue::Int(needed));
                    heap.set_field(r_id, "len_sid", JavaValue::Object(Some(final_sid)));
                    return Some(Ok(Some(JavaValue::Object(Some(r_id)))));
                }
                "toString" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let sid = Self::string_buffer_to_string(heap, r_id);
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "length" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let existing_sid = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten();
                    let cached_sid = heap
                        .get_field(r_id, "len_sid")
                        .as_object()
                        .ok()
                        .flatten();
                    if existing_sid.is_some() && existing_sid == cached_sid {
                        let len = heap.get_field(r_id, "utf16_len").as_int().unwrap_or(0);
                        return Some(Ok(Some(JavaValue::Int(len))));
                    }
                    let len = existing_sid
                        .and_then(|id| heap.get_string_length(id))
                        .unwrap_or(0) as i32;
                    return Some(Ok(Some(JavaValue::Int(len))));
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
                    Self::set_string_buffer_content(heap, r_id, &updated);
                    return Some(Ok(None));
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
                    let idx_i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if idx_i < 0 {
                        let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }
                    if let Some(ch) = cur_s.chars().nth(idx_i as usize) {
                        return Some(Ok(Some(JavaValue::Int(ch as u32 as i32))));
                    } else {
                        let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }
                }
                "getChars" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let src_begin = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let src_end = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dst_arr_id = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let dst_begin = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let Some(aid) = dst_arr_id else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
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
                        return Some(Err(format!(
                            "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }

                    if let Some(ObjectData::Array(ArrayData::Char(ref mut chars))) =
                        heap.get_mut(aid)
                    {
                        let count = (src_end - src_begin) as usize;
                        let src_slice = &utf16_chars[src_begin as usize..src_end as usize];
                        chars[dst_begin as usize..dst_begin as usize + count]
                            .copy_from_slice(src_slice);
                    }
                    return Some(Ok(None));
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
                    Self::set_string_buffer_content(heap, r_id, &new_s);
                    return Some(Ok(Some(JavaValue::Object(Some(r_id)))));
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
                    Self::set_string_buffer_content(heap, r_id, &new_s);
                    return Some(Ok(Some(JavaValue::Object(Some(r_id)))));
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
                                    String::from_utf16_lossy(&[*i as u16])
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
                    Self::set_string_buffer_content(heap, r_id, &new_s);
                    return Some(Ok(Some(JavaValue::Object(Some(r_id)))));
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
                    Self::set_string_buffer_content(heap, r_id, &rev);
                    return Some(Ok(Some(JavaValue::Object(Some(r_id)))));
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
                    let mut utf16: Vec<u16> = cur_s.encode_utf16().collect();
                    if idx_raw < 0 || (idx_raw as usize) >= utf16.len() {
                        let exc = heap.alloc_instance("java/lang/StringIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/StringIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }
                    utf16[idx_raw as usize] = ch_code as u16;
                    let updated = String::from_utf16_lossy(&utf16);
                    Self::set_string_buffer_content(heap, r_id, &updated);
                    return Some(Ok(None));
                }
                "ensureCapacity" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let min_cap = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let cur_cap = heap.get_field(r_id, "cap").as_int().unwrap_or(16);
                    if min_cap > cur_cap {
                        let next_cap = min_cap.max(cur_cap.saturating_mul(2).saturating_add(2));
                        heap.set_field(r_id, "cap", JavaValue::Int(next_cap));
                    }
                    return Some(Ok(None));
                }
                "capacity" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let cur_len = heap
                        .get_field(r_id, "str")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_length(id))
                        .unwrap_or(0) as i32;
                    let cap = heap
                        .get_field(r_id, "cap")
                        .as_int()
                        .unwrap_or_else(|_| cur_len.saturating_add(16).max(16))
                        .max(cur_len);
                    return Some(Ok(Some(JavaValue::Int(cap))));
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
                    return Some(Ok(None));
                }
                "intValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "byteValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int((v as i8) as i32))));
                }
                "shortValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int((v as i16) as i32))));
                }
                "longValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Long(v as i64))));
                }
                "floatValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Float(v as f32))));
                }
                "doubleValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Double(v as f64))));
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
                    return Some(Ok(Some(JavaValue::Object(Some(obj)))));
                }
                "parseInt" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = match str_id.and_then(|id| heap.get_string_utf8(id)) {
                        Some(s) => s,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NumberFormatException");
                            return Some(Err(format!(
                                "EXC:java/lang/NumberFormatException:{}",
                                exc.0
                            )));
                        }
                    };
                    let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10);
                    let trimmed = s.trim();
                    if !(2..=36).contains(&radix) || trimmed.is_empty() {
                        let exc = heap.alloc_instance("java/lang/NumberFormatException");
                        return Some(Err(format!(
                            "EXC:java/lang/NumberFormatException:{}",
                            exc.0
                        )));
                    }
                    match i32::from_str_radix(trimmed, radix as u32) {
                        Ok(val) => return Some(Ok(Some(JavaValue::Int(val)))),
                        Err(_) => {
                            let exc = heap.alloc_instance("java/lang/NumberFormatException");
                            return Some(Err(format!(
                                "EXC:java/lang/NumberFormatException:{}",
                                exc.0
                            )));
                        }
                    }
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
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "toHexString" => {
                    let i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = format!("{:x}", i as u32);
                    let sid = heap.alloc_string(&s);
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "toOctalString" => {
                    let i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = format!("{:o}", i as u32);
                    let sid = heap.alloc_string(&s);
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "toBinaryString" => {
                    let i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = format!("{:b}", i as u32);
                    let sid = heap.alloc_string(&s);
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "equals" => {
                    let other = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let eq = if let (Some(r), Some(o)) = (receiver, other) {
                        heap.get_field(r, "value").as_int() == heap.get_field(o, "value").as_int()
                    } else {
                        false
                    };
                    return Some(Ok(Some(JavaValue::Int(if eq { 1 } else { 0 }))));
                }
                "hashCode" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(v))));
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
                    return Some(Ok(None));
                }
                "longValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_long().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Long(v))));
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
                    return Some(Ok(Some(JavaValue::Object(Some(obj)))));
                }
                "parseLong" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = match str_id.and_then(|id| heap.get_string_utf8(id)) {
                        Some(s) => s,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NumberFormatException");
                            return Some(Err(format!(
                                "EXC:java/lang/NumberFormatException:{}",
                                exc.0
                            )));
                        }
                    };
                    let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10);
                    let trimmed = s.trim();
                    if !(2..=36).contains(&radix) || trimmed.is_empty() {
                        let exc = heap.alloc_instance("java/lang/NumberFormatException");
                        return Some(Err(format!(
                            "EXC:java/lang/NumberFormatException:{}",
                            exc.0
                        )));
                    }
                    match i64::from_str_radix(trimmed, radix as u32) {
                        Ok(val) => return Some(Ok(Some(JavaValue::Long(val)))),
                        Err(_) => {
                            let exc = heap.alloc_instance("java/lang/NumberFormatException");
                            return Some(Err(format!(
                                "EXC:java/lang/NumberFormatException:{}",
                                exc.0
                            )));
                        }
                    }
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
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "toHexString" => {
                    let l = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                    let s = format!("{:x}", l as u64);
                    let sid = heap.alloc_string(&s);
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "toOctalString" => {
                    let l = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                    let s = format!("{:o}", l as u64);
                    let sid = heap.alloc_string(&s);
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "toBinaryString" => {
                    let l = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                    let s = format!("{:b}", l as u64);
                    let sid = heap.alloc_string(&s);
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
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
                    return Some(Ok(None));
                }
                "booleanValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(v))));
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
                    return Some(Ok(Some(JavaValue::Object(Some(obj)))));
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
                    return Some(Ok(None));
                }
                "byteValue" | "shortValue" | "charValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "toLowerCase" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let low = std::char::from_u32(c)
                        .map(|ch| ch.to_ascii_lowercase() as i32)
                        .unwrap_or(c as i32);
                    return Some(Ok(Some(JavaValue::Int(low))));
                }
                "toUpperCase" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let up = std::char::from_u32(c)
                        .map(|ch| ch.to_ascii_uppercase() as i32)
                        .unwrap_or(c as i32);
                    return Some(Ok(Some(JavaValue::Int(up))));
                }
                "isDigit" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let d = std::char::from_u32(c)
                        .map(|ch| ch.is_ascii_digit())
                        .unwrap_or(false);
                    return Some(Ok(Some(JavaValue::Int(if d { 1 } else { 0 }))));
                }
                "isLowerCase" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let low = std::char::from_u32(c)
                        .map(|ch| ch.is_lowercase())
                        .unwrap_or(false);
                    return Some(Ok(Some(JavaValue::Int(if low { 1 } else { 0 }))));
                }
                "isUpperCase" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    let up = std::char::from_u32(c)
                        .map(|ch| ch.is_uppercase())
                        .unwrap_or(false);
                    return Some(Ok(Some(JavaValue::Int(if up { 1 } else { 0 }))));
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
                    return Some(Ok(Some(JavaValue::Int(res))));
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
                    return Some(Ok(Some(JavaValue::Int(res))));
                }
                "parseShort" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = str_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10) as u32;
                    let val = i16::from_str_radix(s.trim(), radix).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(val as i32))));
                }
                "parseByte" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = str_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let radix = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(10) as u32;
                    let val = i8::from_str_radix(s.trim(), radix).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(val as i32))));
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
                    return Some(Ok(None));
                }
                "floatValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Float(v))));
                }
                "doubleValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Double(v as f64))));
                }
                "intValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Int(v as i32))));
                }
                "longValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Long(v as i64))));
                }
                "byteValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Int(v as i32 as i8 as i32))));
                }
                "shortValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Int(v as i32 as i16 as i32))));
                }
                "parseFloat" => {
                    let sid = match args.first().and_then(|v| v.as_object().ok()).flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };
                    let s = heap.get_string_utf8(sid).unwrap_or_default();
                    let trimmed = s.trim().trim_end_matches(['f', 'F', 'd', 'D']);
                    match trimmed.parse::<f32>() {
                        Ok(f) => return Some(Ok(Some(JavaValue::Float(f)))),
                        Err(_) => {
                            let exc = heap.alloc_instance("java/lang/NumberFormatException");
                            return Some(Err(format!(
                                "EXC:java/lang/NumberFormatException:{}",
                                exc.0
                            )));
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
                                    return Some(Err(format!(
                                        "EXC:java/lang/NumberFormatException:{}",
                                        exc.0
                                    )));
                                }
                            }
                        }
                        _ => 0.0,
                    };
                    let obj = heap.alloc_instance("java/lang/Float");
                    heap.set_field(obj, "value", JavaValue::Float(f));
                    return Some(Ok(Some(JavaValue::Object(Some(obj)))));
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
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "floatToIntBits" => {
                    let f = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let bits = if f.is_nan() {
                        0x7fc00000u32 as i32
                    } else {
                        f.to_bits() as i32
                    };
                    return Some(Ok(Some(JavaValue::Int(bits))));
                }
                "intBitsToFloat" => {
                    let bits = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as u32;
                    return Some(Ok(Some(JavaValue::Float(f32::from_bits(bits)))));
                }
                "isNaN" => {
                    let f = if let Some(r_id) = receiver {
                        heap.get_field(r_id, "value").as_float().unwrap_or(0.0)
                    } else {
                        args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0)
                    };
                    return Some(Ok(Some(JavaValue::Int(if f.is_nan() { 1 } else { 0 }))));
                }
                "isInfinite" => {
                    let f = if let Some(r_id) = receiver {
                        heap.get_field(r_id, "value").as_float().unwrap_or(0.0)
                    } else {
                        args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0)
                    };
                    return Some(Ok(Some(JavaValue::Int(if f.is_infinite() { 1 } else { 0 }))));
                }
                "hashCode" => {
                    let f = receiver
                        .and_then(|id| heap.get_field(id, "value").as_float().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Int(f.to_bits() as i32))));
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
                    return Some(Ok(Some(JavaValue::Int(if eq { 1 } else { 0 }))));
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
                    return Some(Ok(None));
                }
                "doubleValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Double(v))));
                }
                "floatValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Float(v as f32))));
                }
                "intValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Int(v as i32))));
                }
                "longValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Long(v as i64))));
                }
                "byteValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Int(v as i32 as i8 as i32))));
                }
                "shortValue" => {
                    let v = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    return Some(Ok(Some(JavaValue::Int(v as i32 as i16 as i32))));
                }
                "parseDouble" => {
                    let sid = match args.first().and_then(|v| v.as_object().ok()).flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };
                    let s = heap.get_string_utf8(sid).unwrap_or_default();
                    let trimmed = s.trim().trim_end_matches(['f', 'F', 'd', 'D']);
                    match trimmed.parse::<f64>() {
                        Ok(d) => return Some(Ok(Some(JavaValue::Double(d)))),
                        Err(_) => {
                            let exc = heap.alloc_instance("java/lang/NumberFormatException");
                            return Some(Err(format!(
                                "EXC:java/lang/NumberFormatException:{}",
                                exc.0
                            )));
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
                                    return Some(Err(format!(
                                        "EXC:java/lang/NumberFormatException:{}",
                                        exc.0
                                    )));
                                }
                            }
                        }
                        _ => 0.0,
                    };
                    let obj = heap.alloc_instance("java/lang/Double");
                    heap.set_field(obj, "value", JavaValue::Double(d));
                    return Some(Ok(Some(JavaValue::Object(Some(obj)))));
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
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "doubleToLongBits" => {
                    let d = args.first().and_then(|v| v.as_double().ok()).unwrap_or(0.0);
                    let bits = if d.is_nan() {
                        0x7ff8000000000000u64 as i64
                    } else {
                        d.to_bits() as i64
                    };
                    return Some(Ok(Some(JavaValue::Long(bits))));
                }
                "longBitsToDouble" => {
                    let bits = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0) as u64;
                    return Some(Ok(Some(JavaValue::Double(f64::from_bits(bits)))));
                }
                "isNaN" => {
                    let d = if let Some(r_id) = receiver {
                        heap.get_field(r_id, "value").as_double().unwrap_or(0.0)
                    } else {
                        args.first().and_then(|v| v.as_double().ok()).unwrap_or(0.0)
                    };
                    return Some(Ok(Some(JavaValue::Int(if d.is_nan() { 1 } else { 0 }))));
                }
                "isInfinite" => {
                    let d = if let Some(r_id) = receiver {
                        heap.get_field(r_id, "value").as_double().unwrap_or(0.0)
                    } else {
                        args.first().and_then(|v| v.as_double().ok()).unwrap_or(0.0)
                    };
                    return Some(Ok(Some(JavaValue::Int(if d.is_infinite() { 1 } else { 0 }))));
                }
                "hashCode" => {
                    let d = receiver
                        .and_then(|id| heap.get_field(id, "value").as_double().ok())
                        .unwrap_or(0.0);
                    let bits = d.to_bits();
                    return Some(Ok(Some(JavaValue::Int((bits ^ (bits >> 32)) as i32))));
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
                    return Some(Ok(Some(JavaValue::Int(if eq { 1 } else { 0 }))));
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
                    return Some(Ok(None));
                }
                "get" => {
                    return Some(Ok(Some(heap.get_field(r, "referent"))));
                }
                "clear" => {
                    heap.set_field(r, "referent", JavaValue::Object(None));
                    return Some(Ok(None));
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

    fn new_shared_buffer(
        heap: &mut Heap,
        loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        text: &str,
    ) -> (ObjectId, ObjectId) {
        let sb = heap.alloc_instance("java/lang/StringBuffer");
        let init = heap.alloc_string(text);
        let _ = NativeBridge::dispatch_cldc_lang(
            "java/lang/StringBuffer",
            "java/lang/StringBuffer",
            "<init>",
            "(Ljava/lang/String;)V",
            Some(sb),
            &[JavaValue::Object(Some(init))],
            heap,
            loader,
            scheduler,
            context,
            0,
        );
        let snap = NativeBridge::string_buffer_to_string(heap, sb);
        assert_eq!(heap.get_field(sb, "shared").as_int(), Ok(1));
        (sb, snap)
    }

    #[test]
    fn string_buffer_mutators_reset_shared_and_preserve_cow_snapshot() {
        let mut heap = Heap::new();
        let mut loader = ClassLoader::new();
        let mut scheduler = Scheduler::default();
        let mut context = VmContext::new(240, 320, 44100);

        // setLength
        let (sb, snap) = new_shared_buffer(&mut heap, &mut loader, &mut scheduler, &mut context, "abcdef");
        let _ = NativeBridge::dispatch_cldc_lang(
            "java/lang/StringBuffer",
            "java/lang/StringBuffer",
            "setLength",
            "(I)V",
            Some(sb),
            &[JavaValue::Int(3)],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(heap.get_field(sb, "shared").as_int(), Ok(0));
        assert_eq!(heap.get_string_utf8(snap).as_deref(), Some("abcdef"));

        // delete
        let (sb, snap) = new_shared_buffer(&mut heap, &mut loader, &mut scheduler, &mut context, "abcdef");
        let _ = NativeBridge::dispatch_cldc_lang(
            "java/lang/StringBuffer",
            "java/lang/StringBuffer",
            "delete",
            "(II)Ljava/lang/StringBuffer;",
            Some(sb),
            &[JavaValue::Int(1), JavaValue::Int(4)],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(heap.get_field(sb, "shared").as_int(), Ok(0));
        assert_eq!(heap.get_string_utf8(snap).as_deref(), Some("abcdef"));

        // deleteCharAt
        let (sb, snap) = new_shared_buffer(&mut heap, &mut loader, &mut scheduler, &mut context, "abcdef");
        let _ = NativeBridge::dispatch_cldc_lang(
            "java/lang/StringBuffer",
            "java/lang/StringBuffer",
            "deleteCharAt",
            "(I)Ljava/lang/StringBuffer;",
            Some(sb),
            &[JavaValue::Int(2)],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(heap.get_field(sb, "shared").as_int(), Ok(0));
        assert_eq!(heap.get_string_utf8(snap).as_deref(), Some("abcdef"));

        // insert
        let (sb, snap) = new_shared_buffer(&mut heap, &mut loader, &mut scheduler, &mut context, "ac");
        let b_str = heap.alloc_string("b");
        let _ = NativeBridge::dispatch_cldc_lang(
            "java/lang/StringBuffer",
            "java/lang/StringBuffer",
            "insert",
            "(ILjava/lang/String;)Ljava/lang/StringBuffer;",
            Some(sb),
            &[JavaValue::Int(1), JavaValue::Object(Some(b_str))],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(heap.get_field(sb, "shared").as_int(), Ok(0));
        assert_eq!(heap.get_string_utf8(snap).as_deref(), Some("ac"));

        // reverse
        let (sb, snap) = new_shared_buffer(&mut heap, &mut loader, &mut scheduler, &mut context, "abc");
        let _ = NativeBridge::dispatch_cldc_lang(
            "java/lang/StringBuffer",
            "java/lang/StringBuffer",
            "reverse",
            "()Ljava/lang/StringBuffer;",
            Some(sb),
            &[],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(heap.get_field(sb, "shared").as_int(), Ok(0));
        assert_eq!(heap.get_string_utf8(snap).as_deref(), Some("abc"));

        // setCharAt
        let (sb, snap) = new_shared_buffer(&mut heap, &mut loader, &mut scheduler, &mut context, "abc");
        let _ = NativeBridge::dispatch_cldc_lang(
            "java/lang/StringBuffer",
            "java/lang/StringBuffer",
            "setCharAt",
            "(IC)V",
            Some(sb),
            &[JavaValue::Int(0), JavaValue::Int('Z' as i32)],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(heap.get_field(sb, "shared").as_int(), Ok(0));
        assert_eq!(heap.get_string_utf8(snap).as_deref(), Some("abc"));
    }
}
