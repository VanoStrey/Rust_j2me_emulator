//! RMS (RecordStore/RecordEnumeration), GCF/HttpConnection, Bluetooth, PIM, XML, Sensor, WMA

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
    pub(in crate::bridge) fn dispatch_rms_io_extra(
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
        // 26. RMS (Record Management System)
        if cls == "javax/microedition/io/PushRegistry" {
            match method_name {
                "listConnections" => {
                    let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
                    return Some(Ok(Some(JavaValue::Object(Some(arr)))));
                }
                "getMIDlet" | "getFilter" => return Some(Ok(Some(JavaValue::NULL))),
                "registerConnection" => {
                    // SPEC-NOOP: JSR-118 PushRegistry has no inbound push daemon in sandbox
                    return Some(Ok(None));
                }
                "unregisterConnection" => {
                    // SPEC-NOOP: no registered connections to remove in sandbox
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "registerAlarm" => {
                    // SPEC-NOOP: no previous alarm time registered in sandbox
                    return Some(Ok(Some(JavaValue::Long(0))));
                }
                _ => {}
            }
        }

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
                            heap.set_field(rs_id, "open_count", JavaValue::Int(1));
                            return Some(Ok(Some(JavaValue::Object(Some(rs_id)))));
                        }
                        Err(e) => {
                            if create {
                                context.rms_errors_count += 1;
                            }
                            let exc_id = heap.alloc_instance(
                                "javax/microedition/rms/RecordStoreNotFoundException",
                            );
                            let msg_id = heap.alloc_string(&e);
                            heap.set_field(
                                exc_id,
                                "detailMessage",
                                JavaValue::Object(Some(msg_id)),
                            );
                            return Some(Err(format!(
                                "EXC:javax/microedition/rms/RecordStoreNotFoundException:{}",
                                exc_id.0
                            )));
                        }
                    }
                }
                "closeRecordStore" => {
                    if let Some(r_id) = receiver {
                        let open_count = heap.get_field(r_id, "open_count").as_int().unwrap_or(0);
                        if open_count <= 0 {
                            let exc_id = heap.alloc_instance(
                                "javax/microedition/rms/RecordStoreNotOpenException",
                            );
                            let msg_id = heap.alloc_string("RecordStore is already closed");
                            heap.set_field(
                                exc_id,
                                "detailMessage",
                                JavaValue::Object(Some(msg_id)),
                            );
                            return Some(Err(format!(
                                "EXC:javax/microedition/rms/RecordStoreNotOpenException:{}",
                                exc_id.0
                            )));
                        }
                        heap.set_field(r_id, "open_count", JavaValue::Int(open_count - 1));
                    }
                    return Some(Ok(None));
                }
                "setMode" => {
                    if let Some(r) = receiver {
                        if let Some(auth) = args.first() {
                            heap.set_field(r, "authmode", *auth);
                        }
                        if let Some(writable) = args.get(1) {
                            heap.set_field(r, "writable", *writable);
                        }
                    }
                    return Some(Ok(None));
                }
                "deleteRecordStore" => {
                    let name_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let name = name_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    if !context.rms.delete(&name) {
                        let exc_id = heap.alloc_instance(
                            "javax/microedition/rms/RecordStoreNotFoundException",
                        );
                        let msg_id = heap.alloc_string(&format!("RecordStore '{}' not found", name));
                        heap.set_field(
                            exc_id,
                            "detailMessage",
                            JavaValue::Object(Some(msg_id)),
                        );
                        return Some(Err(format!(
                            "EXC:javax/microedition/rms/RecordStoreNotFoundException:{}",
                            exc_id.0
                        )));
                    }
                    return Some(Ok(None));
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
                    return Some(Ok(Some(JavaValue::Object(Some(enum_id)))));
                }
                "getNumRecords" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let count = context
                        .rms
                        .open(&name, false)
                        .map(|s| s.get_num_records())
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(count))));
                }
                "getNextRecordID" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let next_id = context
                        .rms
                        .open(&name, false)
                        .map(|s| s.next_id)
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(next_id))));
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
                        return Some(Err(format!(
                            "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                            exc.0
                        )));
                    }

                    if args.len() >= 3 {
                        let byte_arr_id = match args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                            Some(id) => id,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                            }
                        };
                        let offset = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                        if offset < 0 {
                            let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                            return Some(Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0)));
                        }

                        if let Ok(store) = context.rms.open(&name, false) {
                            if let Some(data) = store.get_record(record_id) {
                                if let Some(dst_obj) = heap.get_mut(byte_arr_id) {
                                    if let Some(ArrayData::Byte(b)) = dst_obj.as_array_mut() {
                                        let u_offset = offset as usize;
                                        if u_offset
                                            .checked_add(data.len())
                                            .is_none_or(|end| end > b.len())
                                        {
                                            let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                            return Some(Err(format!("EXC:java/lang/ArrayIndexOutOfBoundsException:{}", exc.0)));
                                        }
                                        for (i, &byte) in data.iter().enumerate() {
                                            b[u_offset + i] = byte as i8;
                                        }
                                        return Some(Ok(Some(JavaValue::Int(data.len() as i32))));
                                    }
                                }
                            }
                        }
                        let exc = heap
                            .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                        return Some(Err(format!(
                            "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                            exc.0
                        )));
                    }

                    if let Ok(store) = context.rms.open(&name, false) {
                        if let Some(data) = store.get_record(record_id) {
                            let byte_arr = heap.alloc_array(ArrayData::Byte(
                                data.iter().map(|&b| b as i8).collect(),
                            ));
                            return Some(Ok(Some(JavaValue::Object(Some(byte_arr)))));
                        }
                    }
                    let exc = heap
                        .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Some(Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc.0
                    )));
                }
                "addRecord" => {
                    context.rms_accessed_ok = true;
                    context.rms_writes_count += 1;
                    context.last_native_call = Some("RecordStore.addRecord".to_string());
                    let name = Self::get_rms_name(receiver, heap);
                    let byte_arr_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let raw_offset = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let raw_len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if raw_offset < 0 || raw_len < 0 {
                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }
                    let offset = raw_offset as usize;
                    let len = raw_len as usize;

                    let slice: Vec<u8> = if let Some(id) = byte_arr_id {
                        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(id) {
                            let end = match offset.checked_add(len) {
                                Some(e) if e <= b.len() => e,
                                _ => {
                                    let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                        exc.0
                                    )));
                                }
                            };
                            b[offset..end].iter().map(|&x| x as u8).collect()
                        } else {
                            Vec::new()
                        }
                    } else {
                        Vec::new()
                    };

                    if let Ok(store) = context.rms.open(&name, true) {
                        let rid = store.add_record(&slice);
                        return Some(Ok(Some(JavaValue::Int(rid))));
                    }
                    context.rms_errors_count += 1;
                    let exc = heap.alloc_instance("javax/microedition/rms/RecordStoreException");
                    return Some(Err(format!(
                        "EXC:javax/microedition/rms/RecordStoreException:{}",
                        exc.0
                    )));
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
                        return Some(Err(format!(
                            "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                            exc.0
                        )));
                    }
                    let byte_arr_id = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    let raw_offset = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let raw_len = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if raw_offset < 0 || raw_len < 0 {
                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }
                    let offset = raw_offset as usize;
                    let len = raw_len as usize;

                    let slice: Vec<u8> = if let Some(id) = byte_arr_id {
                        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(id) {
                            let end = match offset.checked_add(len) {
                                Some(e) if e <= b.len() => e,
                                _ => {
                                    let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                        exc.0
                                    )));
                                }
                            };
                            b[offset..end].iter().map(|&x| x as u8).collect()
                        } else {
                            Vec::new()
                        }
                    } else {
                        Vec::new()
                    };

                    if let Ok(store) = context.rms.open(&name, true) {
                        if store.records.contains_key(&record_id) {
                            store.set_record(record_id, &slice);
                        } else if record_id == store.next_id {
                            store.records.insert(record_id, slice);
                            store.next_id = store.next_id.max(record_id + 1);
                            store.version += 1;
                        } else {
                            let exc = heap
                                .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                            return Some(Err(format!(
                                "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                                exc.0
                            )));
                        }
                    }
                    return Some(Ok(None));
                }
                "getRecordSize" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let record_id = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if record_id < 1 {
                        let exc = heap
                            .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                        return Some(Err(format!(
                            "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                            exc.0
                        )));
                    }
                    if let Ok(store) = context.rms.open(&name, false) {
                        if let Some(data) = store.get_record(record_id) {
                            return Some(Ok(Some(JavaValue::Int(data.len() as i32))));
                        }
                    }
                    let exc = heap
                        .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Some(Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc.0
                    )));
                }
                "deleteRecord" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let record_id = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Ok(store) = context.rms.open(&name, false) {
                        if !store.delete_record(record_id) {
                            let exc = heap
                                .alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                            return Some(Err(format!(
                                "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                                exc.0
                            )));
                        }
                    }
                    return Some(Ok(None));
                }
                "getSizeAvailable" => {
                    // MIDP 2.0: available storage size in bytes
                    return Some(Ok(Some(JavaValue::Int(1_048_576))));
                }
                "getSize" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let size = if let Ok(store) = context.rms.open(&name, false) {
                        store.records.values().map(|v| v.len()).sum::<usize>() as i32
                    } else {
                        0
                    };
                    return Some(Ok(Some(JavaValue::Int(size))));
                }
                "listRecordStores" => {
                    let names: Vec<String> = context.rms.stores.keys().cloned().collect();
                    if names.is_empty() {
                        return Some(Ok(Some(JavaValue::NULL)));
                    }
                    let mut str_objs = Vec::new();
                    for n in names {
                        let sid = heap.alloc_string(&n);
                        str_objs.push(Some(sid));
                    }
                    let arr_id = heap.alloc_array_typed(
                        ArrayData::Reference(str_objs),
                        "[Ljava/lang/String;".to_string(),
                    );
                    return Some(Ok(Some(JavaValue::Object(Some(arr_id)))));
                }
                "getVersion" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let ver = context
                        .rms
                        .open(&name, false)
                        .map(|s| s.version)
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(ver))));
                }
                "getLastModified" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let lm = context
                        .rms
                        .open(&name, false)
                        .map(|s| s.last_modified as i64)
                        .unwrap_or(scheduler.current_time_ms as i64);
                    return Some(Ok(Some(JavaValue::Long(lm))));
                }
                "getName" => {
                    let name = Self::get_rms_name(receiver, heap);
                    let sid = heap.alloc_string(&name);
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "addRecordListener" | "removeRecordListener" => {
                    return Some(Ok(None));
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
                "numRecords" => return Some(Ok(Some(JavaValue::Int(ids.len() as i32)))),
                "hasNextElement" => {
                    return Some(Ok(Some(JavaValue::Int(if index < ids.len() { 1 } else { 0 }))))
                }
                "hasPreviousElement" => {
                    return Some(Ok(Some(JavaValue::Int(if index > 0 && !ids.is_empty() {
                        1
                    } else {
                        0
                    }))))
                }
                "nextRecordId" => {
                    if index < ids.len() {
                        let rid = ids[index];
                        if let Some(r) = receiver {
                            heap.set_field(r, "index", JavaValue::Int((index + 1) as i32));
                        }
                        return Some(Ok(Some(JavaValue::Int(rid))));
                    }
                    let exc_id =
                        heap.alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Some(Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc_id.0
                    )));
                }
                "previousRecordId" => {
                    if index > 0 && !ids.is_empty() {
                        let prev_idx = index - 1;
                        let rid = ids[prev_idx];
                        if let Some(r) = receiver {
                            heap.set_field(r, "index", JavaValue::Int(prev_idx as i32));
                        }
                        return Some(Ok(Some(JavaValue::Int(rid))));
                    }
                    let exc_id =
                        heap.alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Some(Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc_id.0
                    )));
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
                            return Some(Ok(Some(JavaValue::Int(data.len() as i32))));
                        } else {
                            let byte_arr = heap.alloc_array(ArrayData::Byte(
                                data.iter().map(|&b| b as i8).collect(),
                            ));
                            return Some(Ok(Some(JavaValue::Object(Some(byte_arr)))));
                        }
                    }
                    let exc_id =
                        heap.alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Some(Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc_id.0
                    )));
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
                            return Some(Ok(Some(JavaValue::Int(data.len() as i32))));
                        } else {
                            let byte_arr = heap.alloc_array(ArrayData::Byte(
                                data.iter().map(|&b| b as i8).collect(),
                            ));
                            return Some(Ok(Some(JavaValue::Object(Some(byte_arr)))));
                        }
                    }
                    let exc_id =
                        heap.alloc_instance("javax/microedition/rms/InvalidRecordIDException");
                    return Some(Err(format!(
                        "EXC:javax/microedition/rms/InvalidRecordIDException:{}",
                        exc_id.0
                    )));
                }
                "reset" => {
                    if let Some(r) = receiver {
                        heap.set_field(r, "index", JavaValue::Int(0));
                    }
                    return Some(Ok(None));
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
                    return Some(Ok(None));
                }
                "destroy" => {
                    if let Some(r) = receiver {
                        heap.set_field(r, "ids", JavaValue::Object(None));
                        heap.set_field(r, "index", JavaValue::Int(0));
                    }
                    return Some(Ok(None));
                }
                "keepUpdated" => {
                    let flag = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        heap.set_field(r, "keepUpdated", JavaValue::Int(flag));
                    }
                    return Some(Ok(None));
                }
                "isKeptUpdated" => {
                    let flag = receiver
                        .and_then(|r| heap.get_field(r, "keepUpdated").as_int().ok())
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(flag))));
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
                            return Some(Ok(Some(JavaValue::Object(Some(dis_id)))));
                        }
                        return Some(Ok(Some(JavaValue::Object(Some(stream_id)))));
                    }
                    if method_name == "openOutputStream" || method_name == "openDataOutputStream" {
                        let stream_id = heap.alloc_instance("java/io/ByteArrayOutputStream");
                        let empty_buf = heap.alloc_array(ArrayData::Byte(Vec::new()));
                        heap.set_field(stream_id, "buf", JavaValue::Object(Some(empty_buf)));
                        heap.set_field(stream_id, "count", JavaValue::Int(0));
                        if method_name == "openDataOutputStream" {
                            let dos_id = heap.alloc_instance("java/io/DataOutputStream");
                            heap.set_field(dos_id, "out", JavaValue::Object(Some(stream_id)));
                            return Some(Ok(Some(JavaValue::Object(Some(dos_id)))));
                        }
                        return Some(Ok(Some(JavaValue::Object(Some(stream_id)))));
                    }

                    let conn_cls = if url.starts_with("file://") {
                        "javax/microedition/io/file/FileConnection"
                    } else if url.starts_with("sms://") {
                        "javax/wireless/messaging/MessageConnection"
                    } else if url.starts_with("btl2cap://localhost") {
                        "javax/bluetooth/L2CAPConnectionNotifier"
                    } else if url.starts_with("btl2cap://") {
                        "javax/bluetooth/L2CAPConnection"
                    } else if url.starts_with("btspp://localhost") {
                        "javax/microedition/io/StreamConnectionNotifier"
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
                    return Some(Ok(Some(JavaValue::Object(Some(conn_id)))));
                }
                _ => {}
            }
        }

        // 26b-2. javax/microedition/io Connection Stubs (HttpConnection, SocketConnection, StreamConnection)
        if cls == "javax/microedition/io/StreamConnectionNotifier" {
            match method_name {
                "acceptAndOpen" => {
                    let conn_id = heap.alloc_instance("javax/microedition/io/StreamConnection");
                    return Some(Ok(Some(JavaValue::Object(Some(conn_id)))));
                }
                // SPEC-NOOP: clean close on virtual StreamConnectionNotifier
                "close" => return Some(Ok(None)),
                _ => {}
            }
        }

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
                    return Some(Ok(None));
                }
                "getResponseCode" => return Some(Ok(Some(JavaValue::Int(200)))),
                "getResponseMessage" => {
                    let s = heap.alloc_string("OK");
                    return Some(Ok(Some(JavaValue::Object(Some(s)))));
                }
                "getLength" => return Some(Ok(Some(JavaValue::Long(0)))),
                "getType" | "getEncoding" | "getHeaderField" | "getHeaderFieldKey"
                | "getRequestProperty" => return Some(Ok(Some(JavaValue::Object(None)))),
                "getExpiration" | "getDate" | "getLastModified" | "getHeaderFieldDate" => {
                    return Some(Ok(Some(JavaValue::Long(0))));
                }
                "getHeaderFieldInt" | "getSocketOption" => return Some(Ok(Some(JavaValue::Int(0)))),
                "getPort" | "getLocalPort" => return Some(Ok(Some(JavaValue::Int(80)))),
                "getAddress" | "getLocalAddress" => {
                    let s = heap.alloc_string("127.0.0.1");
                    return Some(Ok(Some(JavaValue::Object(Some(s)))));
                }
                "getURL" => {
                    let s = heap.alloc_string("http://127.0.0.1/");
                    return Some(Ok(Some(JavaValue::Object(Some(s)))));
                }
                "getHost" | "getProtocol" => {
                    let s = heap.alloc_string("localhost");
                    return Some(Ok(Some(JavaValue::Object(Some(s)))));
                }
                "openInputStream" | "openDataInputStream" => {
                    let is_http = receiver.is_some_and(|r| {
                        matches!(
                            heap.get(r),
                            Some(ObjectData::Instance(inst))
                                if inst.class_name == "javax/microedition/io/HttpConnection"
                        )
                    });
                    if is_http {
                        let exc = heap.alloc_instance("java/io/IOException");
                        let msg = heap.alloc_string("Network unavailable");
                        heap.set_field(exc, "detailMessage", JavaValue::Object(Some(msg)));
                        return Some(Err(format!("EXC:java/io/IOException:{}", exc.0)));
                    }
                    let stream_id = heap.alloc_instance("java/io/ByteArrayInputStream");
                    let empty_buf = heap.alloc_array(ArrayData::Byte(Vec::new()));
                    heap.set_field(stream_id, "buf", JavaValue::Object(Some(empty_buf)));
                    heap.set_field(stream_id, "pos", JavaValue::Int(0));
                    heap.set_field(stream_id, "count", JavaValue::Int(0));
                    if method_name == "openDataInputStream" {
                        let dis_id = heap.alloc_instance("java/io/DataInputStream");
                        heap.set_field(dis_id, "in", JavaValue::Object(Some(stream_id)));
                        return Some(Ok(Some(JavaValue::Object(Some(dis_id)))));
                    }
                    return Some(Ok(Some(JavaValue::Object(Some(stream_id)))));
                }
                "openOutputStream" | "openDataOutputStream" => {
                    let stream_id = heap.alloc_instance("java/io/ByteArrayOutputStream");
                    let empty_buf = heap.alloc_array(ArrayData::Byte(Vec::new()));
                    heap.set_field(stream_id, "buf", JavaValue::Object(Some(empty_buf)));
                    heap.set_field(stream_id, "count", JavaValue::Int(0));
                    if method_name == "openDataOutputStream" {
                        let dos_id = heap.alloc_instance("java/io/DataOutputStream");
                        heap.set_field(dos_id, "out", JavaValue::Object(Some(stream_id)));
                        return Some(Ok(Some(JavaValue::Object(Some(dos_id)))));
                    }
                    return Some(Ok(Some(JavaValue::Object(Some(stream_id)))));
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
                        return Some(Ok(Some(JavaValue::Object(Some(ld_id)))));
                    }
                    "getDiscoveryAgent" => {
                        let da_id = heap.alloc_instance("javax/bluetooth/DiscoveryAgent");
                        return Some(Ok(Some(JavaValue::Object(Some(da_id)))));
                    }
                    "getBluetoothAddress" => {
                        let addr = heap.alloc_string("001122334455");
                        return Some(Ok(Some(JavaValue::Object(Some(addr)))));
                    }
                    "getFriendlyName" => {
                        let name = heap.alloc_string("RustJ2ME");
                        return Some(Ok(Some(JavaValue::Object(Some(name)))));
                    }
                    "getProperty" => {
                        let val = heap.alloc_string("1.1");
                        return Some(Ok(Some(JavaValue::Object(Some(val)))));
                    }
                    "getDiscoverable" => return Some(Ok(Some(JavaValue::Int(0)))),
                    "setDiscoverable" => return Some(Ok(Some(JavaValue::Int(1)))),
                    "getDeviceClass" => {
                        let dc_id = heap.alloc_instance("javax/bluetooth/DeviceClass");
                        return Some(Ok(Some(JavaValue::Object(Some(dc_id)))));
                    }
                    _ => {}
                },
                "javax/bluetooth/DiscoveryAgent" => match method_name {
                    "startInquiry" => return Some(Ok(Some(JavaValue::Int(0)))),
                    "cancelInquiry" => return Some(Ok(Some(JavaValue::Int(1)))),
                    "searchServices" => return Some(Ok(Some(JavaValue::Int(1)))),
                    "cancelServiceSearch" => return Some(Ok(Some(JavaValue::Int(1)))),
                    "selectService" => {
                        let s = heap.alloc_string("btspp://localhost:1");
                        return Some(Ok(Some(JavaValue::Object(Some(s)))));
                    }
                    _ => {}
                },
                "javax/bluetooth/RemoteDevice" => match method_name {
                    "getRemoteDevice" => {
                        let rd_id = heap.alloc_instance("javax/bluetooth/RemoteDevice");
                        return Some(Ok(Some(JavaValue::Object(Some(rd_id)))));
                    }
                    "getBluetoothAddress" => {
                        let addr = heap.alloc_string("001122334466");
                        return Some(Ok(Some(JavaValue::Object(Some(addr)))));
                    }
                    "getFriendlyName" => {
                        let name = heap.alloc_string("RemotePeer");
                        return Some(Ok(Some(JavaValue::Object(Some(name)))));
                    }
                    "isAuthenticated" | "isAuthorized" | "isEncrypted" => {
                        return Some(Ok(Some(JavaValue::Int(1))));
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
                        return Some(Ok(None));
                    }
                    "toString" => {
                        if let Some(r_id) = receiver {
                            let val = heap.get_field(r_id, "value");
                            if matches!(val, JavaValue::Object(Some(_))) {
                                return Some(Ok(Some(val)));
                            }
                        }
                        let s = heap.alloc_string("0000110100001000800000805f9b34fb");
                        return Some(Ok(Some(JavaValue::Object(Some(s)))));
                    }
                    "equals" => return Some(Ok(Some(JavaValue::Int(0)))),
                    _ => {}
                },
                "javax/bluetooth/DeviceClass" => match method_name {
                    "getMajorDeviceClass" => return Some(Ok(Some(JavaValue::Int(0x0200)))),
                    "getMinorDeviceClass" | "getServiceClasses" => {
                        return Some(Ok(Some(JavaValue::Int(0))));
                    }
                    _ => {}
                },
                "javax/bluetooth/ServiceRecord" => match method_name {
                    "getConnectionURL" => {
                        let s = heap.alloc_string("btspp://localhost:1");
                        return Some(Ok(Some(JavaValue::Object(Some(s)))));
                    }
                    "getHostDevice" => {
                        let rd_id = heap.alloc_instance("javax/bluetooth/RemoteDevice");
                        return Some(Ok(Some(JavaValue::Object(Some(rd_id)))));
                    }
                    "getAttributeValue" => {
                        let de_id = heap.alloc_instance("javax/bluetooth/DataElement");
                        return Some(Ok(Some(JavaValue::Object(Some(de_id)))));
                    }
                    "setAttributeValue" | "setDeviceServiceClasses" | "populateRecord" => {
                        return Some(Ok(Some(JavaValue::Int(1))));
                    }
                    "getAttributeIDs" => {
                        let arr = heap.alloc_array(ArrayData::Int(Vec::new()));
                        return Some(Ok(Some(JavaValue::Object(Some(arr)))));
                    }
                    _ => {}
                },
                "javax/bluetooth/L2CAPConnectionNotifier" => match method_name {
                    "acceptAndOpen" => {
                        let conn_id = heap.alloc_instance("javax/bluetooth/L2CAPConnection");
                        return Some(Ok(Some(JavaValue::Object(Some(conn_id)))));
                    }
                    "close" => return Some(Ok(None)),
                    _ => {}
                },
                "javax/bluetooth/L2CAPConnection" => match method_name {
                    "getReceiveMTU" | "getTransmitMTU" => return Some(Ok(Some(JavaValue::Int(672)))),
                    "ready" | "receive" => return Some(Ok(Some(JavaValue::Int(0)))),
                    "send" | "close" => return Some(Ok(None)),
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
                        return Some(Ok(None));
                    }
                }
                    "getLong" => return Some(Ok(Some(JavaValue::Long(0)))),
                    "getDataType" | "getBoolean" | "getSize" => {
                        return Some(Ok(Some(JavaValue::Int(0))));
                    }
                    "getValue" => return Some(Ok(Some(JavaValue::NULL))),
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
                        return Some(Ok(Some(JavaValue::Object(Some(l_id)))));
                    }
                    "listPIMLists" => {
                        let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
                        return Some(Ok(Some(JavaValue::Object(Some(arr)))));
                    }
                    _ => {}
                },
                "javax/microedition/pim/PIMList" => match method_name {
                    "items" | "itemsByCategory" => {
                        let e_id = heap.alloc_instance("java/util/Enumeration");
                        return Some(Ok(Some(JavaValue::Object(Some(e_id)))));
                    }
                    "close" => return Some(Ok(None)),
                    _ => {}
                },
                "javax/microedition/pim/PIMItem" => match method_name {
                    "countValues" => return Some(Ok(Some(JavaValue::Int(0)))),
                    "getStringArray" => {
                        let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
                        return Some(Ok(Some(JavaValue::Object(Some(arr)))));
                    }
                    "getString" => {
                        let s = heap.alloc_string("");
                        return Some(Ok(Some(JavaValue::Object(Some(s)))));
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if cls == "javax/microedition/media/control/VideoControl" {
            match method_name {
                "initDisplayMode" | "getSnapshot" => return Some(Ok(Some(JavaValue::NULL))),
                "setDisplayLocation" | "setDisplaySize" | "setVisible"
                | "setDisplayFullScreen" => return Some(Ok(None)),
                "getDisplayWidth" | "getDisplayHeight" | "getDisplayX" | "getDisplayY"
                | "getSourceWidth" | "getSourceHeight" => return Some(Ok(Some(JavaValue::Int(0)))),
                _ => {}
            }
        }

        if cls.starts_with("javax/xml/parsers/") {
            match cls.as_str() {
                "javax/xml/parsers/SAXParserFactory" => match method_name {
                    "newInstance" => {
                        let f_id = heap.alloc_instance("javax/xml/parsers/SAXParserFactory");
                        return Some(Ok(Some(JavaValue::Object(Some(f_id)))));
                    }
                    "newSAXParser" => {
                        let p_id = heap.alloc_instance("javax/xml/parsers/SAXParser");
                        return Some(Ok(Some(JavaValue::Object(Some(p_id)))));
                    }
                    "setValidating" | "setNamespaceAware" => return Some(Ok(None)),
                    _ => {}
                },
                "javax/xml/parsers/SAXParser" => match method_name {
                    "parse" => return Some(Ok(None)),
                    "isValidating" | "isNamespaceAware" => return Some(Ok(Some(JavaValue::Int(0)))),
                    _ => {}
                },
                _ => {}
            }
        }

        // 26c2. javax/microedition/sensor/* (JSR-256)
        if cls == "javax/microedition/sensor/SensorManager" && method_name == "findSensors" {
            let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
            return Some(Ok(Some(JavaValue::Object(Some(arr)))));
        }

        // 26c2b. javax/microedition/location/Location (JSR-179) & M3G Image.getReferences fallback
        if cls == "javax/microedition/location/Location" && method_name == "getQualifiedCoordinates" {
            return Some(Ok(Some(JavaValue::NULL)));
        }
        if cls == "javax/microedition/lcdui/Image"
            && method_name == "getReferences"
            && descriptor.contains("m3g/Object3D")
        {
            return Some(Ok(Some(JavaValue::Int(0))));
        }

        // 26c3. javax/microedition/pim/* (JSR-75 PIM - 19 games in catalog)
        if cls == "javax/microedition/pim/PIM" {
            match method_name {
                "getInstance" => {
                    let pim_id = heap.alloc_instance("javax/microedition/pim/PIM");
                    return Some(Ok(Some(JavaValue::Object(Some(pim_id)))));
                }
                "listPIMLists" => {
                    let arr = heap.alloc_array_typed(
                        ArrayData::Reference(Vec::new()),
                        "[Ljava/lang/String;".to_string(),
                    );
                    return Some(Ok(Some(JavaValue::Object(Some(arr)))));
                }
                _ => {}
            }
        }

        // 26d. javax/wireless/messaging/* (WMA) Stubs
        if cls.starts_with("javax/wireless/messaging/") {
            match cls.as_str() {
                "javax/wireless/messaging/MessageConnection" => match method_name {
                    "newMessage" => {
                        let msg_id = heap.alloc_instance("javax/wireless/messaging/TextMessage");
                        return Some(Ok(Some(JavaValue::Object(Some(msg_id)))));
                    }
                    "send" | "close" | "setMessageListener" => return Some(Ok(None)),
                    "numberOfSegments" => return Some(Ok(Some(JavaValue::Int(1)))),
                    "receive" => {
                        let msg_id = heap.alloc_instance("javax/wireless/messaging/TextMessage");
                        return Some(Ok(Some(JavaValue::Object(Some(msg_id)))));
                    }
                    _ => {}
                },
                "javax/wireless/messaging/TextMessage" => match method_name {
                    "setPayloadText" | "setAddress" => return Some(Ok(None)),
                    "getPayloadText" => {
                        let s = heap.alloc_string("");
                        return Some(Ok(Some(JavaValue::Object(Some(s)))));
                    }
                    "getAddress" => {
                        let s = heap.alloc_string("sms://+10000000000");
                        return Some(Ok(Some(JavaValue::Object(Some(s)))));
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        // 26e. Vendor Extensions: Siemens & Motorola Multimedia
        if cls.starts_with("com/siemens/mp/") || cls.starts_with("com/motorola/multimedia/") {
            match method_name {
                "playTone" => {
                    context.audio_api_invoked = true;
                    let note = args.first().and_then(|v| v.as_int().ok()).unwrap_or(60);
                    let dur = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(200);
                    if dur > 0 {
                        context.audio.synthesize_tone(note.clamp(0, 127), dur, 80);
                    }
                    return Some(Ok(None));
                }
                "vibrate" | "triggerVibrator" | "startVibrate" => {
                    let ms = args
                        .first()
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(150)
                        .max(0);
                    context.vibration_active = ms > 0;
                    return Some(Ok(None));
                }
                "stopVibrate" => {
                    context.vibration_active = false;
                    return Some(Ok(None));
                }
                "setLightOn" | "backlightOn" => {
                    context.lights_level = 100;
                    return Some(Ok(None));
                }
                "setLightOff" | "backlightOff" => {
                    context.lights_level = 0;
                    return Some(Ok(None));
                }
                "play" | "setColor" => {
                    return Some(Ok(None));
                }
                "getMelody" => {
                    let m_id = heap.alloc_instance("com/siemens/mp/game/Melody");
                    return Some(Ok(Some(JavaValue::Object(Some(m_id)))));
                }
                _ => {}
            }
        }


        None
    }
}
