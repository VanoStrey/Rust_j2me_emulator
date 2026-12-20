//! CLDC 1.1 java/util & security: Calendar, TimeZone, Date, MessageDigest, Vector, Hashtable, Random, Timer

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
    #[allow(clippy::too_many_arguments)]
    fn find_equal_pos(
        arr_id: ObjectId,
        target: Option<ObjectId>,
        start: usize,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Result<Option<usize>, String> {
        let len = match heap.get(arr_id) {
            Some(ObjectData::Array(ArrayData::Reference(v))) => v.len(),
            _ => return Ok(None),
        };
        for i in start..len {
            let item = match heap.get(arr_id) {
                Some(ObjectData::Array(ArrayData::Reference(v))) => v.get(i).copied().flatten(),
                _ => return Ok(None),
            };
            if Self::java_objects_equal_vm(
                target,
                item,
                heap,
                class_loader,
                scheduler,
                context,
                thread_idx,
            )? {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    #[allow(clippy::too_many_arguments)]
    fn find_hash_equal_pos(
        arr_id: ObjectId,
        hashes_id: Option<ObjectId>,
        target: Option<ObjectId>,
        target_hash: i32,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Result<Option<usize>, String> {
        let len = match heap.get(arr_id) {
            Some(ObjectData::Array(ArrayData::Reference(v))) => v.len(),
            _ => return Ok(None),
        };
        for i in 0..len {
            if let Some(hid) = hashes_id {
                if let Some(ObjectData::Array(ArrayData::Int(hv))) = heap.get(hid) {
                    if let Some(&stored_hash) = hv.get(i) {
                        if stored_hash != target_hash {
                            continue;
                        }
                    }
                }
            }
            let item = match heap.get(arr_id) {
                Some(ObjectData::Array(ArrayData::Reference(v))) => v.get(i).copied().flatten(),
                _ => return Ok(None),
            };
            if Self::java_objects_equal_vm(
                target,
                item,
                heap,
                class_loader,
                scheduler,
                context,
                thread_idx,
            )? {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    #[allow(clippy::too_many_arguments)]
    fn find_equal_rpos(
        arr_id: ObjectId,
        target: Option<ObjectId>,
        max_inclusive: Option<usize>,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Result<Option<usize>, String> {
        let len = match heap.get(arr_id) {
            Some(ObjectData::Array(ArrayData::Reference(v))) => v.len(),
            _ => return Ok(None),
        };
        if len == 0 {
            return Ok(None);
        }
        let end = max_inclusive.map(|m| m.min(len - 1)).unwrap_or(len - 1);
        for i in (0..=end).rev() {
            let item = match heap.get(arr_id) {
                Some(ObjectData::Array(ArrayData::Reference(v))) => v.get(i).copied().flatten(),
                _ => return Ok(None),
            };
            if Self::java_objects_equal_vm(
                target,
                item,
                heap,
                class_loader,
                scheduler,
                context,
                thread_idx,
            )? {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    #[allow(clippy::too_many_arguments, clippy::ptr_arg, clippy::needless_borrow, clippy::collapsible_match, unused_variables)]
    pub(in crate::bridge) fn dispatch_cldc_util(
        cls: &String,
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
        // 12b. java/util/Calendar
        // 14.1 java/util/Enumeration (checked first to avoid cascading is_instance_of checks on tight loops)
        if cls == "java/util/VectorEnumerator"
            || cls == "java/util/HashtableEnumerator"
            || cls.ends_with("Enumerator")
            || cls == "java/util/Enumeration"
        {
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
                    return Some(Ok(Some(JavaValue::Int(if cursor >= 0 && (cursor as usize) < len {
                        1
                    } else {
                        0
                    }))));
                }
                "nextElement" => {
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
                    if cursor >= 0 {
                        if let Some(aid) = arr_id {
                            if let Some(ObjectData::Array(ArrayData::Reference(v))) = heap.get(aid)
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

        if cls == "java/util/Calendar" || class_loader.is_instance_of(&cls, "java/util/Calendar") {
            match method_name {
                "getInstance" => {
                    let cal = heap.alloc_instance("java/util/Calendar");
                    return Some(Ok(Some(JavaValue::Object(Some(cal)))));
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
                    return Some(Ok(Some(JavaValue::Int(val))));
                }
                "setTime" => {
                    if let (Some(r_id), Some(d_id)) =
                        (receiver, args.first().and_then(|v| v.as_object().ok()).flatten())
                    {
                        let ms = context.dates.get(&d_id).copied().unwrap_or_else(|| {
                            heap.get_field(d_id, "fastTime").as_long().unwrap_or(0)
                        });
                        heap.set_field(r_id, "timeMs", JavaValue::Long(ms));
                    }
                    return Some(Ok(None));
                }
                "setTimeInMillis" => {
                    if let (Some(r_id), Some(Ok(ms))) = (receiver, args.first().map(|v| v.as_long())) {
                        heap.set_field(r_id, "timeMs", JavaValue::Long(ms));
                    }
                    return Some(Ok(None));
                }
                "set" => {
                    return Some(Ok(None));
                }
                "setTimeZone" => {
                    if let (Some(r_id), Some(tz)) = (receiver, args.first().copied()) {
                        heap.set_field(r_id, "timeZone", tz);
                    }
                    return Some(Ok(None));
                }
                "getTimeZone" => {
                    if let Some(r_id) = receiver {
                        let existing = heap.get_field(r_id, "timeZone");
                        if matches!(existing, JavaValue::Object(Some(_))) {
                            return Some(Ok(Some(existing)));
                        }
                    }
                    let tz_id = heap.alloc_instance("java/util/TimeZone");
                    let s_obj = heap.alloc_string("UTC");
                    heap.set_field(tz_id, "ID", JavaValue::Object(Some(s_obj)));
                    if let Some(r_id) = receiver {
                        heap.set_field(r_id, "timeZone", JavaValue::Object(Some(tz_id)));
                    }
                    return Some(Ok(Some(JavaValue::Object(Some(tz_id)))));
                }
                "getTime" => {
                    let date_id = heap.alloc_instance("java/util/Date");
                    let default_now = crate::bridge::native_bridge::wall_clock_ms(scheduler.current_time_ms) as i64;
                    let ms = receiver
                        .and_then(|r_id| heap.get_field(r_id, "timeMs").as_long().ok())
                        .unwrap_or(default_now);
                    heap.set_field(date_id, "fastTime", JavaValue::Long(ms));
                    context.dates.insert(date_id, ms);
                    return Some(Ok(Some(JavaValue::Object(Some(date_id)))));
                }
                "getTimeInMillis" => {
                    let default_now = crate::bridge::native_bridge::wall_clock_ms(scheduler.current_time_ms) as i64;
                    let ms = receiver
                        .and_then(|r_id| heap.get_field(r_id, "timeMs").as_long().ok())
                        .unwrap_or(default_now);
                    return Some(Ok(Some(JavaValue::Long(ms))));
                }
                "before" | "after" => {
                    let default_now = crate::bridge::native_bridge::wall_clock_ms(scheduler.current_time_ms) as i64;
                    let self_ms = receiver
                        .and_then(|r_id| heap.get_field(r_id, "timeMs").as_long().ok())
                        .unwrap_or(default_now);
                    let other_ms = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|oid| {
                            heap.get_field(oid, "timeMs")
                                .as_long()
                                .ok()
                                .or_else(|| context.dates.get(&oid).copied())
                                .or_else(|| heap.get_field(oid, "fastTime").as_long().ok())
                        });
                    let res = match other_ms {
                        Some(o) => {
                            if method_name == "before" {
                                self_ms < o
                            } else {
                                self_ms > o
                            }
                        }
                        None => false,
                    };
                    return Some(Ok(Some(JavaValue::Int(if res { 1 } else { 0 }))));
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
                        return Some(Ok(None));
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
                    return Some(Ok(Some(JavaValue::Object(Some(tz_id)))));
                }
                "getID" => {
                    if let Some(r_id) = receiver {
                        let id_val = heap.get_field(r_id, "ID");
                        if matches!(id_val, JavaValue::Object(Some(_))) {
                            return Some(Ok(Some(id_val)));
                        }
                    }
                    let s_obj = heap.alloc_string("UTC");
                    return Some(Ok(Some(JavaValue::Object(Some(s_obj)))));
                }
                "getRawOffset" | "getOffset" => return Some(Ok(Some(JavaValue::Int(0)))),
                "useDaylightTime" => return Some(Ok(Some(JavaValue::Int(0)))),
                "getAvailableIDs" => {
                    let utc = heap.alloc_string("UTC");
                    let arr = heap.alloc_array(ArrayData::Reference(vec![Some(utc)]));
                    return Some(Ok(Some(JavaValue::Object(Some(arr)))));
                }
                _ => {}
            }
        }

        // 12c. java/util/Date
        if cls == "java/util/Date" || class_loader.is_instance_of(&cls, "java/util/Date") {
            let r_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let default_now = crate::bridge::native_bridge::wall_clock_ms(scheduler.current_time_ms) as i64;
                    let time = args
                        .first()
                        .and_then(|first| first.as_long().ok())
                        .unwrap_or(default_now);
                    heap.set_field(r_id, "fastTime", JavaValue::Long(time));
                    context.dates.insert(r_id, time);
                    return Some(Ok(None));
                }
                "getTime" => {
                    let default_now = crate::bridge::native_bridge::wall_clock_ms(scheduler.current_time_ms) as i64;
                    let time = context.dates.get(&r_id).copied().unwrap_or_else(|| {
                        heap.get_field(r_id, "fastTime")
                            .as_long()
                            .unwrap_or(default_now)
                    });
                    return Some(Ok(Some(JavaValue::Long(time))));
                }
                "setTime" => {
                    let time = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                    heap.set_field(r_id, "fastTime", JavaValue::Long(time));
                    context.dates.insert(r_id, time);
                    return Some(Ok(None));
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
                    return Some(Ok(Some(JavaValue::Object(Some(md_id)))));
                }
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Some(Ok(None));
                    }
                }
                "update" => {
                    let state = context.message_digests.entry(r_id).or_default();
                    if args.len() == 1 {
                        if let Ok(v) = args[0].as_int() {
                            state.buffer.push(v as u8);
                            return Some(Ok(None));
                        } else if let Ok(arr_opt) = args[0].as_object() {
                            let arr_id = match arr_opt {
                                Some(id) => id,
                                None => {
                                    let exc = heap.alloc_instance("java/lang/NullPointerException");
                                    return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                                }
                            };
                            if let Some(ObjectData::Array(ArrayData::Byte(bytes))) = heap.get(arr_id) {
                                state.buffer.extend(bytes.iter().map(|&b| b as u8));
                            }
                            return Some(Ok(None));
                        }
                    } else if args.len() >= 3 {
                        let arr_id = match args[0].as_object().ok().flatten() {
                            Some(id) => id,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                            }
                        };
                        let offset = args[1].as_int().unwrap_or(0);
                        let len = args[2].as_int().unwrap_or(0);
                        if offset < 0 || len < 0 {
                            let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                            return Some(Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0)));
                        }
                        if let Some(ObjectData::Array(ArrayData::Byte(bytes))) = heap.get(arr_id) {
                            let u_offset = offset as usize;
                            let u_len = len as usize;
                            if u_offset + u_len > bytes.len() {
                                let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Some(Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0)));
                            }
                            state
                                .buffer
                                .extend(bytes[u_offset..u_offset + u_len].iter().map(|&b| b as u8));
                        }
                        return Some(Ok(None));
                    }
                    return Some(Ok(None));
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
                                    return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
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
                                    return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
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
                                return Some(Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0)));
                            }
                            if let Some(dst_obj) = heap.get_mut(arr_id) {
                                if let Some(ArrayData::Byte(target_bytes)) = dst_obj.as_array_mut() {
                                    let u_offset = offset as usize;
                                    if u_offset + digest_bytes.len() > target_bytes.len() {
                                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                        return Some(Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0)));
                                    }
                                    for (i, &b) in digest_bytes.iter().enumerate() {
                                        target_bytes[u_offset + i] = b as i8;
                                    }
                                    return Some(Ok(Some(JavaValue::Int(digest_bytes.len() as i32))));
                                }
                            }
                            return Some(Ok(Some(JavaValue::Int(0))));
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
                    return Some(Ok(Some(JavaValue::Object(Some(out_arr)))));
                }
                "reset" => {
                    if let Some(state) = context.message_digests.get_mut(&r_id) {
                        state.buffer.clear();
                    }
                    return Some(Ok(None));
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
                    return Some(Ok(None));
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
                    return Some(Ok(None));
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
                            return Some(Ok(Some(JavaValue::Object(elem))));
                        }
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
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
                    return Some(Ok(None));
                }
                "size" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let count = heap.get_field(r_id, "elementCount").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(count))));
                }
                "isEmpty" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let count = heap.get_field(r_id, "elementCount").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(if count == 0 { 1 } else { 0 }))));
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
                    return Some(Ok(None));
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
                    return Some(Ok(None));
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
                    return Some(Ok(None));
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
                        let pos = match Self::find_equal_pos(
                            eid,
                            elem,
                            0,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(p) => p,
                            Err(e) => return Some(Err(e)),
                        };
                        if let Some(p) = pos {
                            if let Some(ObjectData::Array(ArrayData::Reference(v))) =
                                heap.get_mut(eid)
                            {
                                v.remove(p);
                                let count = v.len() as i32;
                                heap.set_field(r_id, "elementCount", JavaValue::Int(count));
                                return Some(Ok(Some(JavaValue::Int(1))));
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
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
                        match Self::find_equal_pos(
                            eid,
                            elem,
                            0,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(Some(_)) => return Some(Ok(Some(JavaValue::Int(1)))),
                            Ok(None) => {}
                            Err(e) => return Some(Err(e)),
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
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
                        match Self::find_equal_pos(
                            eid,
                            elem,
                            start_from,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(Some(i)) => return Some(Ok(Some(JavaValue::Int(i as i32)))),
                            Ok(None) => {}
                            Err(e) => return Some(Err(e)),
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(-1))));
                }
                "lastIndexOf" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let elem = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let max_idx = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .map(|i| i.max(0) as usize);
                    let ed_id = heap
                        .get_field(r_id, "elementData")
                        .as_object()
                        .ok()
                        .flatten();
                    if let Some(eid) = ed_id {
                        if let Some(idx_limit) = max_idx {
                            let len = match heap.get(eid) {
                                Some(ObjectData::Array(ArrayData::Reference(v))) => v.len(),
                                _ => 0,
                            };
                            if idx_limit >= len {
                                let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                                return Some(Err(format!(
                                    "EXC:java/lang/IndexOutOfBoundsException:{}",
                                    exc.0
                                )));
                            }
                        }
                        match Self::find_equal_rpos(
                            eid,
                            elem,
                            max_idx,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(Some(pos)) => return Some(Ok(Some(JavaValue::Int(pos as i32)))),
                            Ok(None) => {}
                            Err(e) => return Some(Err(e)),
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(-1))));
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
                                return Some(Ok(Some(JavaValue::Object(first))));
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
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
                                return Some(Ok(Some(JavaValue::Object(last))));
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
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
                    return Some(Ok(None));
                }
                "elements" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let enum_obj = heap.alloc_instance("java/util/VectorEnumerator");
                    heap.set_field(enum_obj, "target", JavaValue::Object(Some(r_id)));
                    heap.set_field(enum_obj, "cursor", JavaValue::Int(0));
                    return Some(Ok(Some(JavaValue::Object(Some(enum_obj)))));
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
                    return Some(Ok(Some(JavaValue::Int(cap as i32))));
                }
                "ensureCapacity" | "trimToSize" => {
                    return Some(Ok(None));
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
                    return Some(Ok(None));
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
                    return Some(Ok(Some(JavaValue::Object(elem))));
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
                                return Some(Ok(Some(JavaValue::Object(item))));
                            }
                        }
                    }
                    let exc = heap.alloc_instance("java/util/EmptyStackException");
                    return Some(Err(format!("EXC:java/util/EmptyStackException:{}", exc.0)));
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
                                return Some(Ok(Some(JavaValue::Object(item))));
                            }
                        }
                    }
                    let exc = heap.alloc_instance("java/util/EmptyStackException");
                    return Some(Err(format!("EXC:java/util/EmptyStackException:{}", exc.0)));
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
                            return Some(Ok(Some(JavaValue::Int(if v.is_empty() { 1 } else { 0 }))));
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(1))));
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
                                    return Some(Ok(Some(JavaValue::Int((idx + 1) as i32))));
                                }
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(-1))));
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
                        let hashes_id = heap.alloc_array(ArrayData::Int(Vec::new()));
                        heap.set_field(r_id, "keys", JavaValue::Object(Some(keys_id)));
                        heap.set_field(r_id, "vals", JavaValue::Object(Some(vals_id)));
                        heap.set_field(r_id, "hashes", JavaValue::Object(Some(hashes_id)));
                    }
                    return Some(Ok(None));
                }
                "put" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let key = args[0].as_object().ok().flatten();
                    let val = args[1].as_object().ok().flatten();
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();
                    let hashes_id = heap.get_field(r_id, "hashes").as_object().ok().flatten();

                    if let (Some(kid), Some(vid)) = (keys_id, vals_id) {
                        let target_hash = match Self::java_object_hashcode_vm(
                            key,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(h) => h,
                            Err(e) => return Some(Err(e)),
                        };
                        let found_idx = match Self::find_hash_equal_pos(
                            kid,
                            hashes_id,
                            key,
                            target_hash,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(idx) => idx,
                            Err(e) => return Some(Err(e)),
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
                            if let Some(hid) = hashes_id {
                                if let Some(ObjectData::Array(ArrayData::Int(h_vec))) =
                                    heap.get_mut(hid)
                                {
                                    h_vec.push(target_hash);
                                }
                            }
                        }
                        return Some(Ok(Some(JavaValue::Object(replaced))));
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "get" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let key = args[0].as_object().ok().flatten();
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();
                    let hashes_id = heap.get_field(r_id, "hashes").as_object().ok().flatten();

                    if let (Some(kid), Some(vid)) = (keys_id, vals_id) {
                        let target_hash = match Self::java_object_hashcode_vm(
                            key,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(h) => h,
                            Err(e) => return Some(Err(e)),
                        };
                        let found_idx = match Self::find_hash_equal_pos(
                            kid,
                            hashes_id,
                            key,
                            target_hash,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(idx) => idx,
                            Err(e) => return Some(Err(e)),
                        };
                        if let Some(i) = found_idx {
                            if let Some(ObjectData::Array(ArrayData::Reference(v_vec))) =
                                heap.get(vid)
                            {
                                return Some(Ok(Some(JavaValue::Object(
                                    v_vec.get(i).copied().flatten(),
                                ))));
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "containsKey" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let key = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let hashes_id = heap.get_field(r_id, "hashes").as_object().ok().flatten();
                    if let Some(kid) = keys_id {
                        let target_hash = match Self::java_object_hashcode_vm(
                            key,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(h) => h,
                            Err(e) => return Some(Err(e)),
                        };
                        match Self::find_hash_equal_pos(
                            kid,
                            hashes_id,
                            key,
                            target_hash,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(Some(_)) => return Some(Ok(Some(JavaValue::Int(1)))),
                            Ok(None) => {}
                            Err(e) => return Some(Err(e)),
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "contains" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let val = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();
                    if let Some(vid) = vals_id {
                        match Self::find_equal_pos(
                            vid,
                            val,
                            0,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(Some(_)) => return Some(Ok(Some(JavaValue::Int(1)))),
                            Ok(None) => {}
                            Err(e) => return Some(Err(e)),
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "remove" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let key = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();
                    let hashes_id = heap.get_field(r_id, "hashes").as_object().ok().flatten();

                    if let (Some(kid), Some(vid)) = (keys_id, vals_id) {
                        let target_hash = match Self::java_object_hashcode_vm(
                            key,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(h) => h,
                            Err(e) => return Some(Err(e)),
                        };
                        let found_idx = match Self::find_hash_equal_pos(
                            kid,
                            hashes_id,
                            key,
                            target_hash,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(idx) => idx,
                            Err(e) => return Some(Err(e)),
                        };

                        if let Some(idx) = found_idx {
                            if let Some(ObjectData::Array(ArrayData::Reference(k_vec))) =
                                heap.get_mut(kid)
                            {
                                k_vec.remove(idx);
                            }
                            if let Some(hid) = hashes_id {
                                if let Some(ObjectData::Array(ArrayData::Int(h_vec))) =
                                    heap.get_mut(hid)
                                {
                                    if idx < h_vec.len() {
                                        h_vec.remove(idx);
                                    }
                                }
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
                            return Some(Ok(Some(JavaValue::Object(removed_val))));
                        }
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "size" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let len = keys_id
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(len as i32))));
                }
                "isEmpty" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let len = keys_id
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(if len == 0 { 1 } else { 0 }))));
                }
                "clear" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();
                    let hashes_id = heap.get_field(r_id, "hashes").as_object().ok().flatten();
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
                    if let Some(hid) = hashes_id {
                        if let Some(ObjectData::Array(ArrayData::Int(h))) = heap.get_mut(hid) {
                            h.clear();
                        }
                    }
                    return Some(Ok(None));
                }
                "keys" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let keys_id = heap.get_field(r_id, "keys").as_object().ok().flatten();
                    let enum_obj = heap.alloc_instance("java/util/HashtableEnumerator");
                    heap.set_field(enum_obj, "array", JavaValue::Object(keys_id));
                    heap.set_field(enum_obj, "cursor", JavaValue::Int(0));
                    return Some(Ok(Some(JavaValue::Object(Some(enum_obj)))));
                }
                "elements" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let vals_id = heap.get_field(r_id, "vals").as_object().ok().flatten();
                    let enum_obj = heap.alloc_instance("java/util/HashtableEnumerator");
                    heap.set_field(enum_obj, "array", JavaValue::Object(vals_id));
                    heap.set_field(enum_obj, "cursor", JavaValue::Int(0));
                    return Some(Ok(Some(JavaValue::Object(Some(enum_obj)))));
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
                    let raw_seed = args
                        .first()
                        .and_then(|v| v.as_long().ok())
                        .map(|l| l as u64)
                        .unwrap_or(context.rng_seed);
                    let seed = (raw_seed ^ 0x5DEECE66D) & ((1u64 << 48) - 1);
                    if let Some(r_id) = receiver {
                        heap.set_field(r_id, "seed", JavaValue::Long(seed as i64));
                    }
                    return Some(Ok(None));
                }
                "setSeed" => {
                    let raw_seed = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0) as u64;
                    let seed = (raw_seed ^ 0x5DEECE66D) & ((1u64 << 48) - 1);
                    if let Some(r_id) = receiver {
                        heap.set_field(r_id, "seed", JavaValue::Long(seed as i64));
                    }
                    return Some(Ok(None));
                }
                "next" => {
                    let bits = args.first().and_then(|v| v.as_int().ok()).unwrap_or(32) as u32;
                    return Some(Ok(Some(JavaValue::Int(next_bits(bits, heap, receiver, context)))));
                }
                "nextInt" => {
                    if let Some(first) = args.first() {
                        let n = first.as_int().unwrap_or(1);
                        if n <= 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            )));
                        }
                        let raw_val = next_bits(31, heap, receiver, context);
                        return Some(Ok(Some(JavaValue::Int((raw_val % n).abs()))));
                    }
                    return Some(Ok(Some(JavaValue::Int(next_bits(32, heap, receiver, context)))));
                }
                "nextLong" => {
                    let hi = next_bits(32, heap, receiver, context) as i64;
                    let lo = next_bits(32, heap, receiver, context) as i64;
                    return Some(Ok(Some(JavaValue::Long((hi << 32) | (lo & 0xFFFF_FFFF)))));
                }
                "nextFloat" => {
                    let v = (next_bits(24, heap, receiver, context) as u32) as f32 / ((1u32 << 24) as f32);
                    return Some(Ok(Some(JavaValue::Float(v))));
                }
                "nextDouble" => {
                    let hi = (next_bits(26, heap, receiver, context) as u64) << 27;
                    let lo = next_bits(27, heap, receiver, context) as u64;
                    let v = (hi + lo) as f64 / ((1u64 << 53) as f64);
                    return Some(Ok(Some(JavaValue::Double(v))));
                }
                "nextBoolean" => {
                    let b = next_bits(1, heap, receiver, context) != 0;
                    return Some(Ok(Some(JavaValue::Int(if b { 1 } else { 0 }))));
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
                    return Some(Ok(None));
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
                        return Some(Ok(None));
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
                                    return Some(Err(format!(
                                        "EXC:java/lang/IllegalStateException:{}",
                                        exc_id.0
                                    )));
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
                            return Some(Err(format!(
                                "EXC:java/lang/IllegalStateException:{}",
                                exc_id.0
                            )));
                        }
                        if let Some(ObjectData::Instance(inst)) = heap.get_mut(task_id) {
                            inst.fields.insert("__task_state".to_string(), JavaValue::Int(1));
                        }
                    }
                    return Some(Ok(None));
                }
                "cancel" => {
                    if let Some(timer_id) = receiver {
                        context.timers.cancel_timer(timer_id);
                    }
                    return Some(Ok(None));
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
                        return Some(Ok(None));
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
                    return Some(Ok(Some(JavaValue::Int(if res { 1 } else { 0 }))));
                }
                "scheduledExecutionTime" => {
                    let t = receiver
                        .and_then(|id| context.timers.scheduled_execution_time(id))
                        .unwrap_or(scheduler.current_time_ms);
                    return Some(Ok(Some(JavaValue::Long(t as i64))));
                }
                "run" => return Some(Ok(None)),
                _ => {}
            }
        }


        None
    }
}
