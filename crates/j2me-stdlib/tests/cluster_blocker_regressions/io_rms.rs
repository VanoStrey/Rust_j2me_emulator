#[allow(unused_imports)]
use j2me_core::heap::object::{ArrayData, Heap, ObjectData};
#[allow(unused_imports)]
use j2me_core::heap::value::JavaValue;
#[allow(unused_imports)]
use j2me_core::threads::green_thread::{GreenThread, ThreadId};
#[allow(unused_imports)]
use j2me_core::threads::scheduler::Scheduler;
#[allow(unused_imports)]
use j2me_core::vm::class_loader::ClassLoader;
#[allow(unused_imports)]
use j2me_core::vm::frame::Frame;
#[allow(unused_imports)]
use j2me_stdlib::bridge::context::{GraphicsTarget, VmContext};
#[allow(unused_imports)]
use j2me_stdlib::bridge::native_bridge::NativeBridge;
#[allow(unused_imports)]
use j2me_stdlib::midp::lcdui::image::Image;
#[allow(unused_imports)]
use j2me_stdlib::nokia::DirectGraphics;
#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::sync::Arc;

#[test]
fn test_cluster1_record_enumeration_contract() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 1. Open RecordStore and add 2 records
    let store_name = "ClusterTestStore";
    let name_id = heap.alloc_string(store_name);
    let store_ref = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "openRecordStore",
        "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
        None,
        &[JavaValue::Object(Some(name_id)), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap();

    let rec1_data = heap.alloc_array(ArrayData::Byte(vec![10, 20, 30]));
    let rec1_id = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "addRecord",
        "([BII)I",
        store_ref,
        &[
            JavaValue::Object(Some(rec1_data)),
            JavaValue::Int(0),
            JavaValue::Int(3),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(rec1_id, 1);

    let rec2_data = heap.alloc_array(ArrayData::Byte(vec![40, 50]));
    let rec2_id = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "addRecord",
        "([BII)I",
        store_ref,
        &[
            JavaValue::Object(Some(rec2_data)),
            JavaValue::Int(0),
            JavaValue::Int(2),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(rec2_id, 2);

    // 2. Enumerate records
    let enum_ref = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "enumerateRecords",
        "(Ljavax/microedition/rms/RecordFilter;Ljavax/microedition/rms/RecordComparator;Z)Ljavax/microedition/rms/RecordEnumeration;",
        store_ref,
        &[JavaValue::NULL, JavaValue::NULL, JavaValue::Int(0)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap();

    // numRecords should be 2
    let num = NativeBridge::dispatch(
        "javax/microedition/rms/RecordEnumeration",
        "numRecords",
        "()I",
        enum_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(num, 2);

    // hasNextElement is true (1), hasPreviousElement is false (0)
    let has_next = NativeBridge::dispatch(
        "javax/microedition/rms/RecordEnumeration",
        "hasNextElement",
        "()Z",
        enum_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(has_next, 1);

    let has_prev = NativeBridge::dispatch(
        "javax/microedition/rms/RecordEnumeration",
        "hasPreviousElement",
        "()Z",
        enum_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(has_prev, 0);

    // previousRecordId at index 0 must throw InvalidRecordIDException
    let prev_err = NativeBridge::dispatch(
        "javax/microedition/rms/RecordEnumeration",
        "previousRecordId",
        "()I",
        enum_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(prev_err.is_err());
    assert!(prev_err
        .unwrap_err()
        .contains("javax/microedition/rms/InvalidRecordIDException"));

    // Advance 1: nextRecordId() -> 1
    let id1 = NativeBridge::dispatch(
        "javax/microedition/rms/RecordEnumeration",
        "nextRecordId",
        "()I",
        enum_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(id1, 1);

    // Advance 2: nextRecord() -> returns byte[]
    let rec2_bytes_obj = NativeBridge::dispatch(
        "javax/microedition/rms/RecordEnumeration",
        "nextRecord",
        "()[B",
        enum_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();

    if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(rec2_bytes_obj) {
        assert_eq!(b, &[40, 50]);
    } else {
        panic!("Expected byte array from nextRecord()");
    }

    // Now at end of records: nextRecordId must throw InvalidRecordIDException (NOT NoSuchElementException!)
    let end_err = NativeBridge::dispatch(
        "javax/microedition/rms/RecordEnumeration",
        "nextRecordId",
        "()I",
        enum_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(end_err.is_err());
    let err_str = end_err.unwrap_err();
    assert!(
        err_str.contains("javax/microedition/rms/InvalidRecordIDException"),
        "Must throw InvalidRecordIDException, got: {}",
        err_str
    );
    assert!(
        !err_str.contains("NoSuchElementException"),
        "Must NOT throw NoSuchElementException!"
    );

    // Test moving backward: previousRecordId() -> 2
    let prev_id = NativeBridge::dispatch(
        "javax/microedition/rms/RecordEnumeration",
        "previousRecordId",
        "()I",
        enum_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(prev_id, 2);
}

#[test]
fn test_phase491_input_stream_reader_contract() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Allocate ByteArrayInputStream with "ABCDEF"
    let raw_bytes: Vec<i8> = vec![
        b'A' as i8, b'B' as i8, b'C' as i8, b'D' as i8, b'E' as i8, b'F' as i8,
    ];
    let arr_id = heap.alloc_array(ArrayData::Byte(raw_bytes));
    let bais_id = heap.alloc_instance("java/io/ByteArrayInputStream");
    heap.set_field(bais_id, "buf", JavaValue::Object(Some(arr_id)));
    heap.set_field(bais_id, "count", JavaValue::Int(6));
    heap.set_field(bais_id, "pos", JavaValue::Int(0));

    // Allocate InputStreamReader
    let reader_id = heap.alloc_instance("java/io/InputStreamReader");
    NativeBridge::dispatch(
        "java/io/InputStreamReader",
        "<init>",
        "(Ljava/io/InputStream;)V",
        Some(reader_id),
        &[JavaValue::Object(Some(bais_id))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("InputStreamReader.<init> must succeed");

    // Single char read: 'A' (65)
    let c1 = NativeBridge::dispatch(
        "java/io/InputStreamReader",
        "read",
        "()I",
        Some(reader_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(c1, b'A' as i32);

    // Read into char buffer of length 4: should read 'B', 'C', 'D' with max_len 3
    let cbuf = heap.alloc_array(ArrayData::Char(vec![0; 4]));
    let n_read = NativeBridge::dispatch(
        "java/io/InputStreamReader",
        "read",
        "([CII)I",
        Some(reader_id),
        &[
            JavaValue::Object(Some(cbuf)),
            JavaValue::Int(1),
            JavaValue::Int(3),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(n_read, 3);

    if let Some(ObjectData::Array(ArrayData::Char(chars))) = heap.get(cbuf) {
        assert_eq!(chars[1], b'B' as u16);
        assert_eq!(chars[2], b'C' as u16);
        assert_eq!(chars[3], b'D' as u16);
    } else {
        panic!("Char array missing");
    }
}

#[test]
fn test_phase50_record_store_delete_and_size_contract() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let store_name = "Phase50RS";
    let name_id = heap.alloc_string(store_name);
    let store_ref = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "openRecordStore",
        "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
        None,
        &[JavaValue::Object(Some(name_id)), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap();

    let rec_data = heap.alloc_array(ArrayData::Byte(vec![1, 2, 3, 4]));
    let rec_id = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "addRecord",
        "([BII)I",
        store_ref,
        &[
            JavaValue::Object(Some(rec_data)),
            JavaValue::Int(0),
            JavaValue::Int(4),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(rec_id, 1);

    // Test getSizeAvailable()I
    let size_avail = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "getSizeAvailable",
        "()I",
        store_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert!(
        size_avail >= 1024 * 1024,
        "Available size should be at least 1MB"
    );

    // Test getSize()I
    let size = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "getSize",
        "()I",
        store_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert!(size >= 4, "Store size must account for record bytes");

    // Test deleteRecord(I)V
    let del_res = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "deleteRecord",
        "(I)V",
        store_ref,
        &[JavaValue::Int(rec_id)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(del_res.is_ok(), "deleteRecord should succeed");
}

#[test]
fn test_phase50_jad_and_property_precedence_contract() {
    use j2me_core::jar::jad::Jad;
    use j2me_core::jar::manifest::Manifest;

    let jad_str = "MIDlet-Name: Heroes Lore\nHO-Demo: PAID\nCustom-Key: jad_val\n";
    let manifest_str =
        "MIDlet-Name: Heroes Lore Uncut\nCustom-Key: manifest_val\nOnly-In-Manifest: true\n";

    let jad = Jad::parse(jad_str);
    let manifest = Manifest::parse(manifest_str);

    // 1. JAD overrides Manifest
    assert_eq!(
        Jad::resolve_property(Some(&jad), Some(&manifest), "Custom-Key"),
        Some("jad_val")
    );
    assert_eq!(
        Jad::resolve_property(Some(&jad), Some(&manifest), "MIDlet-Name"),
        Some("Heroes Lore")
    );

    // 2. Manifest fallback when absent in JAD
    assert_eq!(
        Jad::resolve_property(Some(&jad), Some(&manifest), "Only-In-Manifest"),
        Some("true")
    );

    // 3. Case insensitivity and trimming
    assert_eq!(
        Jad::resolve_property(Some(&jad), Some(&manifest), "  ho-demo  "),
        Some("PAID")
    );
}

#[test]
fn test_record_store_invalid_id_throws_and_set_record_autocreates() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let store_name = "ClusterCTestStore";
    let name_id = heap.alloc_string(store_name);
    let store_ref = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "openRecordStore",
        "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
        None,
        &[JavaValue::Object(Some(name_id)), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap();

    // 1. getRecord(99) on empty store must throw InvalidRecordIDException
    let get_res = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "getRecord",
        "(I)[B",
        store_ref,
        &[JavaValue::Int(99)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(get_res.is_err());
    let err = get_res.unwrap_err();
    assert!(
        err.contains("javax/microedition/rms/InvalidRecordIDException"),
        "Expected InvalidRecordIDException, got: {}",
        err
    );

    // 2. setRecord(1, data, 0, len) on new store autocreates record 1
    let data_arr = heap.alloc_array(ArrayData::Byte(vec![1, 2, 3, 4, 5]));
    let set_res = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "setRecord",
        "(I[BII)V",
        store_ref,
        &[
            JavaValue::Int(1),
            JavaValue::Object(Some(data_arr)),
            JavaValue::Int(0),
            JavaValue::Int(5),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(set_res.is_ok(), "setRecord should succeed and autocreate");

    // 3. getRecord(1) should now return [1, 2, 3, 4, 5]
    let rec_val = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "getRecord",
        "(I)[B",
        store_ref,
        &[JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();

    let rec_id = rec_val.as_object().unwrap().unwrap();
    let bytes = match heap.get(rec_id).unwrap() {
        ObjectData::Array(ArrayData::Byte(b)) => b.iter().map(|&x| x as u8).collect::<Vec<_>>(),
        _ => panic!("Expected byte array"),
    };
    assert_eq!(bytes, vec![1, 2, 3, 4, 5]);
}

#[test]
fn test_record_store_set_record_non_next_id_on_empty_store_throws_invalid_id() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let name_id = heap.alloc_string("HeroOfSpartaRms");
    let store_ref = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "openRecordStore",
        "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
        None,
        &[JavaValue::Object(Some(name_id)), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap();

    // setRecord(5, ...) on an empty store must throw InvalidRecordIDException (not create record 5
    // and break subsequent getNumRecords() == 0 initialization).
    let data_arr = heap.alloc_array(ArrayData::Byte(vec![42]));
    let set_res = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "setRecord",
        "(I[BII)V",
        store_ref,
        &[
            JavaValue::Int(5),
            JavaValue::Object(Some(data_arr)),
            JavaValue::Int(0),
            JavaValue::Int(1),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(
        set_res
            .unwrap_err()
            .contains("javax/microedition/rms/InvalidRecordIDException"),
        "setRecord(5) on empty store must throw InvalidRecordIDException"
    );

    let count = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "getNumRecords",
        "()I",
        store_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(count, 0, "Failed setRecord(5) must leave store empty");
}

#[test]
fn test_record_store_public_api_full_roundtrip_and_reopen() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let store_name = "PublicApiRoundtrip";
    let name_id = heap.alloc_string(store_name);

    // 1. openRecordStore(name, true)
    let rs1 = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "openRecordStore",
        "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
        None,
        &[JavaValue::Object(Some(name_id)), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap();

    // 2. addRecord([10, 20, 30, 40]) -> id 1
    let initial = vec![10i8, 20, 30, 40];
    let arr1 = heap.alloc_array(ArrayData::Byte(initial.clone()));
    let rid = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "addRecord",
        "([BII)I",
        rs1,
        &[
            JavaValue::Object(Some(arr1)),
            JavaValue::Int(0),
            JavaValue::Int(4),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(rid, 1);

    // 3. setRecord(1, [99, 88, 77])
    let updated = vec![99i8, 88, 77];
    let arr2 = heap.alloc_array(ArrayData::Byte(updated.clone()));
    NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "setRecord",
        "(I[BII)V",
        rs1,
        &[
            JavaValue::Int(rid),
            JavaValue::Object(Some(arr2)),
            JavaValue::Int(0),
            JavaValue::Int(3),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // 4. closeRecordStore() and verify closing twice throws RecordStoreNotOpenException
    NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "closeRecordStore",
        "()V",
        rs1,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let double_close = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "closeRecordStore",
        "()V",
        rs1,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(double_close
        .unwrap_err()
        .contains("RecordStoreNotOpenException"));

    // 5. Reopen openRecordStore(name, false) and getRecord(1) -> byte-for-byte match
    let rs2 = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "openRecordStore",
        "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
        None,
        &[JavaValue::Object(Some(name_id)), JavaValue::Int(0)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap();

    let got_id = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "getRecord",
        "(I)[B",
        rs2,
        &[JavaValue::Int(rid)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();

    let bytes = match heap.get(got_id).unwrap() {
        ObjectData::Array(ArrayData::Byte(b)) => b.clone(),
        _ => panic!("Expected byte array"),
    };
    assert_eq!(bytes, updated);
    assert_eq!(context.rms_writes_count, 2);
    assert_eq!(context.rms_reads_count, 1);
    assert_eq!(context.rms_errors_count, 0);
}

#[test]
fn test_resource_lookup_case_insensitive_and_slash_normalization() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Mock a 1x1 PNG at "res/test.png"
    let png_1x1: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    let mut jar = j2me_core::jar::JarArchive {
        manifest: None,
        entries: HashMap::new(),
    };
    jar.entries.insert("res/test.png".to_string(), png_1x1);
    context.jar = Some(jar);

    // 1. Class.getResourceAsStream with "//Res/Test.PNG"
    let path_str = heap.alloc_string("//Res/Test.PNG");
    let class_obj = heap.alloc_instance("java/lang/Class");
    let cname = heap.alloc_string("com/test/Game");
    heap.set_field(class_obj, "name", JavaValue::Object(Some(cname)));

    let stream_val = NativeBridge::dispatch(
        "java/lang/Class",
        "getResourceAsStream",
        "(Ljava/lang/String;)Ljava/io/InputStream;",
        Some(class_obj),
        &[JavaValue::Object(Some(path_str))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();
    assert!(
        stream_val != JavaValue::NULL,
        "Class.getResourceAsStream should find resource via case-insensitive slash-normalized path"
    );

    // 2. Image.createImage(String) with "//Res/Test.PNG"
    let img_val = NativeBridge::dispatch(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(Ljava/lang/String;)Ljavax/microedition/lcdui/Image;",
        None,
        &[JavaValue::Object(Some(path_str))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();
    assert!(
        img_val != JavaValue::NULL,
        "Image.createImage should resolve case-insensitive normalized path"
    );
}

#[test]
fn test_input_stream_read_unsigned_byte_0_to_255() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 1. ByteArrayInputStream with [0xFF (-1 signed), 0x80 (-128 signed), 0x01]
    let byte_arr = heap.alloc_array(ArrayData::Byte(vec![-1, -128, 1]));
    let bais_obj = heap.alloc_instance("java/io/ByteArrayInputStream");
    NativeBridge::dispatch(
        "java/io/ByteArrayInputStream",
        "<init>",
        "([B)V",
        Some(bais_obj),
        &[JavaValue::Object(Some(byte_arr))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let b1 = NativeBridge::dispatch(
        "java/io/ByteArrayInputStream",
        "read",
        "()I",
        Some(bais_obj),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(b1, 255, "Byte 0xFF must be read as unsigned +255, not -1 (EOF)");

    let b2 = NativeBridge::dispatch(
        "java/io/ByteArrayInputStream",
        "read",
        "()I",
        Some(bais_obj),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(b2, 128, "Byte 0x80 must be read as unsigned +128, not -128");

    let b3 = NativeBridge::dispatch(
        "java/io/ByteArrayInputStream",
        "read",
        "()I",
        Some(bais_obj),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(b3, 1);

    let b4 = NativeBridge::dispatch(
        "java/io/ByteArrayInputStream",
        "read",
        "()I",
        Some(bais_obj),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(b4, -1, "EOF must be returned when stream is exhausted");

    // 2. DataInputStream wrapping ByteArrayInputStream with 0xFF
    let byte_arr2 = heap.alloc_array(ArrayData::Byte(vec![-1]));
    let bais_obj2 = heap.alloc_instance("java/io/ByteArrayInputStream");
    NativeBridge::dispatch(
        "java/io/ByteArrayInputStream",
        "<init>",
        "([B)V",
        Some(bais_obj2),
        &[JavaValue::Object(Some(byte_arr2))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let dis_obj = heap.alloc_instance("java/io/DataInputStream");
    NativeBridge::dispatch(
        "java/io/DataInputStream",
        "<init>",
        "(Ljava/io/InputStream;)V",
        Some(dis_obj),
        &[JavaValue::Object(Some(bais_obj2))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let dis_b1 = NativeBridge::dispatch(
        "java/io/DataInputStream",
        "read",
        "()I",
        Some(dis_obj),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(
        dis_b1, 255,
        "DataInputStream.read() for 0xFF must return unsigned +255"
    );
}

#[test]
fn test_phase59_connector_bluetooth_and_wma_stubs() {
    use j2me_stdlib::J2meEmulator;
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;

    let dummy_thread = j2me_core::threads::green_thread::GreenThread::new(
        j2me_core::threads::green_thread::ThreadId(1),
        "TestThread".to_string(),
        j2me_core::vm::frame::Frame::new(
            "Test".to_string(),
            "test".to_string(),
            "()V".to_string(),
            std::sync::Arc::new(Vec::new()),
            1,
            2,
            Vec::new(),
            std::sync::Arc::new(std::collections::HashMap::new()),
        ),
        None,
    );
    emu.scheduler.threads.push(dummy_thread);

    // 1. Connector.open("sms://+123456789")
    let sms_url = emu.heap.alloc_string("sms://+123456789");
    let res = j2me_stdlib::bridge::native_bridge::NativeBridge::dispatch(
        "javax/microedition/io/Connector",
        "open",
        "(Ljava/lang/String;)Ljavax/microedition/io/Connection;",
        None,
        &[j2me_core::heap::value::JavaValue::Object(Some(sms_url))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    );
    assert!(res.is_ok());
    let conn_id = res.unwrap().unwrap().as_object().unwrap().unwrap();
    assert_eq!(
        emu.heap.get(conn_id).unwrap().as_instance().unwrap().class_name,
        "javax/wireless/messaging/MessageConnection"
    );

    // 2. LocalDevice.getLocalDevice()
    let ld_res = j2me_stdlib::bridge::native_bridge::NativeBridge::dispatch(
        "javax/bluetooth/LocalDevice",
        "getLocalDevice",
        "()Ljavax/bluetooth/LocalDevice;",
        None,
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    );
    assert!(ld_res.is_ok());
    let ld_id = ld_res.unwrap().unwrap().as_object().unwrap().unwrap();
    assert_eq!(
        emu.heap.get(ld_id).unwrap().as_instance().unwrap().class_name,
        "javax/bluetooth/LocalDevice"
    );

    // 3. DiscoveryAgent.startInquiry
    let da_res = j2me_stdlib::bridge::native_bridge::NativeBridge::dispatch(
        "javax/bluetooth/DiscoveryAgent",
        "startInquiry",
        "(ILjavax/bluetooth/DiscoveryListener;)Z",
        None,
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    );
    assert!(da_res.is_ok());
    assert_eq!(da_res.unwrap(), Some(j2me_core::heap::value::JavaValue::Int(0)));
}

#[test]
fn test_materialize_guest_input_stream_drains_custom_subclass() {
    use j2me_core::classfile::attributes::{AttributeInfo, CodeAttribute};
    use j2me_core::classfile::class_file::{ClassFile, MethodInfo, ACC_PUBLIC};
    use j2me_core::classfile::constant_pool::{ConstantPool, ConstantPoolEntry};
    use j2me_core::heap::object::ArrayData;
    use j2me_core::heap::value::JavaValue;
    use j2me_stdlib::bridge::native_bridge::NativeBridge;

    let mut emu = j2me_stdlib::J2meEmulator::new(240, 320, 44100);

    // Custom guest InputStream subclass implementing read()I that returns [0x41, 0x42, -1].
    // Uses ConstantPool + bytecode:
    //   aload_0; getfield idx:I; dup; iconst_2; if_icmplt L_read; pop; iconst_m1; ireturn
    //   L_read: dup; iconst_1; iadd; aload_0; swap; putfield idx:I; bipush 0x41; iadd; ireturn
    let cp = ConstantPool {
        entries: vec![
            ConstantPoolEntry::Empty,                                                // 0
            ConstantPoolEntry::Utf8("CustomSeqStream".into()),                       // 1
            ConstantPoolEntry::Utf8("idx".into()),                                   // 2
            ConstantPoolEntry::Utf8("I".into()),                                     // 3
            ConstantPoolEntry::NameAndType { name_index: 2, descriptor_index: 3 },   // 4
            ConstantPoolEntry::Class { name_index: 1 },                              // 5
            ConstantPoolEntry::FieldRef { class_index: 5, name_and_type_index: 4 },  // 6
        ],
    };
    let read_code = vec![
        0x2A,             // 0: aload_0
        0xB4, 0x00, 0x06, // 1: getfield #6 (idx)
        0x59,             // 4: dup
        0x05,             // 5: iconst_2
        0xA1, 0x00, 0x06, // 6: if_icmplt +6 -> 12
        0x57,             // 9: pop
        0x02,             // 10: iconst_m1
        0xAC,             // 11: ireturn
        0x59,             // 12: dup
        0x04,             // 13: iconst_1
        0x60,             // 14: iadd
        0x2A,             // 15: aload_0
        0x5F,             // 16: swap
        0xB5, 0x00, 0x06, // 17: putfield #6 (idx)
        0x10, 0x41,       // 20: bipush 0x41
        0x60,             // 22: iadd
        0xAC,             // 23: ireturn
    ];
    emu.class_loader.define_class(ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: cp,
        access_flags: ACC_PUBLIC,
        this_class: "CustomSeqStream".into(),
        super_class: Some("java/io/InputStream".into()),
        interfaces: vec![],
        fields: vec![j2me_core::classfile::class_file::FieldInfo {
            access_flags: ACC_PUBLIC,
            name: "idx".into(),
            descriptor: "I".into(),
            attributes: vec![],
        }],
        methods: vec![MethodInfo {
            access_flags: ACC_PUBLIC,
            name: "read".into(),
            descriptor: "()I".into(),
            attributes: vec![AttributeInfo::Code(CodeAttribute {
                max_stack: 4,
                max_locals: 1,
                code: read_code,
                exception_table: vec![],
                attributes: vec![],
            })],
        }],
        attributes: vec![],
    });

    let layout = emu.class_loader.get_instance_layout("CustomSeqStream");
    let custom_stream = emu.heap.alloc_instance_with_layout("CustomSeqStream", &layout);
    let dis = emu.heap.alloc_instance("java/io/DataInputStream");

    NativeBridge::dispatch(
        "java/io/DataInputStream",
        "<init>",
        "(Ljava/io/InputStream;)V",
        Some(dis),
        &[JavaValue::Object(Some(custom_stream))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("DataInputStream.<init> must succeed");

    let b0 = NativeBridge::dispatch(
        "java/io/DataInputStream",
        "readUnsignedByte",
        "()I",
        Some(dis),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("first readUnsignedByte must not hit premature EOFException")
    .unwrap();
    assert_eq!(b0, JavaValue::Int(0x41));

    let b1 = NativeBridge::dispatch(
        "java/io/DataInputStream",
        "readUnsignedByte",
        "()I",
        Some(dis),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("second readUnsignedByte must succeed")
    .unwrap();
    assert_eq!(b1, JavaValue::Int(0x42));

    let _unused = ArrayData::Byte(vec![]);
}

#[test]
fn test_data_input_stream_read_on_null_inner_throws_npe() {
    use j2me_core::heap::object::ArrayData;
    use j2me_core::heap::value::JavaValue;
    use j2me_stdlib::bridge::native_bridge::NativeBridge;

    let mut emu = j2me_stdlib::J2meEmulator::new(240, 320, 44100);
    let dis = emu.heap.alloc_instance("java/io/DataInputStream");
    NativeBridge::dispatch(
        "java/io/DataInputStream",
        "<init>",
        "(Ljava/io/InputStream;)V",
        Some(dis),
        &[JavaValue::NULL],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("new DataInputStream(null) must construct");

    let r0 = NativeBridge::dispatch(
        "java/io/DataInputStream",
        "read",
        "()I",
        Some(dis),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect_err("DataInputStream(null).read() must throw NullPointerException");
    assert!(r0.contains("NullPointerException"), "got {r0}");

    let buf = emu.heap.alloc_array(ArrayData::Byte(vec![0; 4]));
    let r1 = NativeBridge::dispatch(
        "java/io/DataInputStream",
        "read",
        "([BII)I",
        Some(dis),
        &[
            JavaValue::Object(Some(buf)),
            JavaValue::Int(0),
            JavaValue::Int(4),
        ],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect_err("DataInputStream(null).read(byte[],int,int) must throw NullPointerException");
    assert!(r1.contains("NullPointerException"), "got {r1}");
}

#[test]
fn test_connector_open_bluetooth_btl2cap_and_btspp_server_notifiers() {
    let mut emu = j2me_stdlib::J2meEmulator::new(240, 320, 44100);
    let url_l2cap = emu
        .heap
        .alloc_string("btl2cap://localhost:00000000000010008000006057028A06;name=bt");
    let notifier = NativeBridge::dispatch(
        "javax/microedition/io/Connector",
        "open",
        "(Ljava/lang/String;)Ljavax/microedition/io/Connection;",
        None,
        &[JavaValue::Object(Some(url_l2cap))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();
    assert_eq!(
        emu.heap.get(notifier).unwrap().as_instance().unwrap().class_name,
        "javax/bluetooth/L2CAPConnectionNotifier"
    );

    let l2cap_conn = NativeBridge::dispatch(
        "javax/bluetooth/L2CAPConnectionNotifier",
        "acceptAndOpen",
        "()Ljavax/bluetooth/L2CAPConnection;",
        Some(notifier),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();
    assert_eq!(
        emu.heap.get(l2cap_conn).unwrap().as_instance().unwrap().class_name,
        "javax/bluetooth/L2CAPConnection"
    );

    let url_spp = emu.heap.alloc_string("btspp://localhost:1;name=srv");
    let spp_notifier = NativeBridge::dispatch(
        "javax/microedition/io/Connector",
        "open",
        "(Ljava/lang/String;)Ljavax/microedition/io/Connection;",
        None,
        &[JavaValue::Object(Some(url_spp))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();
    assert_eq!(
        emu.heap.get(spp_notifier).unwrap().as_instance().unwrap().class_name,
        "javax/microedition/io/StreamConnectionNotifier"
    );
    assert_eq!(emu.context.unhandled_native_calls, 0);
}
