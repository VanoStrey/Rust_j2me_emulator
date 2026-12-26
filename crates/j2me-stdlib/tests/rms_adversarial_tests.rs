use j2me_stdlib::J2meEmulator;

#[test]
fn test_rms_fuzzing_malformed_and_truncated_headers() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;

    // Create 2 stores with multiple records
    emu.context.rms.open("ConfigStore", true).unwrap();
    let s1_mut = emu.context.rms.stores.get_mut("ConfigStore").unwrap();
    s1_mut.add_record(b"volume=10;sound=on");
    s1_mut.add_record(b"difficulty=hard;lang=ru");

    emu.context.rms.open("HeroData", true).unwrap();
    let s2_mut = emu.context.rms.stores.get_mut("HeroData").unwrap();
    s2_mut.add_record(&[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08]);

    let valid_bytes = emu.export_rms();
    assert!(valid_bytes.len() > 30);

    // 1. Truncation at every single byte offset (0 to valid_bytes.len() - 1)
    for cut_len in 0..valid_bytes.len() {
        let truncated = &valid_bytes[..cut_len];
        let mut test_emu = J2meEmulator::new(240, 320, 44100);
        let res = test_emu.import_rms(truncated);
        assert!(
            res.is_err(),
            "Expected Err on truncated slice of length {}, got Ok",
            cut_len
        );
    }

    // 2. Corrupted Magic Headers
    let bad_magics = [b"RMS0", b"RMS2", b"JAVA", b"XXXX", b"\0\0\0\0"];
    for bad_magic in &bad_magics {
        let mut corrupted = valid_bytes.clone();
        corrupted[0..4].copy_from_slice(*bad_magic);
        let mut test_emu = J2meEmulator::new(240, 320, 44100);
        let res = test_emu.import_rms(&corrupted);
        assert!(res.is_err(), "Expected Err for bad magic {:?}", bad_magic);
    }

    // 3. Trailing Garbage Bytes
    for extra_len in [1, 7, 32, 256] {
        let mut with_trailing = valid_bytes.clone();
        with_trailing.extend(vec![0xAA; extra_len]);
        let mut test_emu = J2meEmulator::new(240, 320, 44100);
        let res = test_emu.import_rms(&with_trailing);
        assert!(
            res.is_err(),
            "Expected Err on trailing bytes (+{}), got Ok",
            extra_len
        );
    }
}

#[test]
fn test_rms_full_destruction_and_recreation_cycle() {
    let exported_bytes = {
        // Scope 1: Emulator Instance 1
        let mut emu1 = J2meEmulator::new(240, 320, 44100);
        emu1.is_running = true;

        emu1.context.rms.open("SaveGame_01", true).unwrap();
        let s1_mut = emu1.context.rms.stores.get_mut("SaveGame_01").unwrap();
        let rec1_id = s1_mut.add_record(b"PlayerName:Kael;Level:42;Gold:9999");
        assert_eq!(rec1_id, 1);

        emu1.context.rms.open("SystemSettings", true).unwrap();
        let s2_mut = emu1.context.rms.stores.get_mut("SystemSettings").unwrap();
        let rec2_id = s2_mut.add_record(&[0xFF, 0xFE, 0x00, 0x12, 0x34]);
        assert_eq!(rec2_id, 1);

        let bytes = emu1.export_rms();
        assert!(!bytes.is_empty());
        bytes
        // emu1 is dropped here! Complete memory deallocation.
    };

    // Scope 2: Brand New Emulator Instance 2
    let mut emu2 = J2meEmulator::new(240, 320, 44100);
    emu2.is_running = true;

    // Verify emu2 starts with empty RMS
    assert!(emu2.context.rms.stores.is_empty());

    // Import exported bytes into emu2
    emu2.import_rms(&exported_bytes).expect("Failed to import RMS into emu2");

    // Verify stores reconstructed with exact parity
    assert_eq!(emu2.context.rms.stores.len(), 2);

    let store1 = emu2.context.rms.stores.get("SaveGame_01").expect("SaveGame_01 missing");
    assert_eq!(store1.records.len(), 1);
    assert_eq!(store1.records.get(&1).unwrap(), b"PlayerName:Kael;Level:42;Gold:9999");

    let store2 = emu2.context.rms.stores.get("SystemSettings").expect("SystemSettings missing");
    assert_eq!(store2.records.len(), 1);
    assert_eq!(store2.records.get(&1).unwrap(), &[0xFF, 0xFE, 0x00, 0x12, 0x34]);

    // Verify round-trip test on restored instance
    assert!(emu2.context.rms.verify_round_trip());
}

#[test]
fn test_heroes_lore_actual_save_c_roundtrip() {
    let jar_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/heroes_lore.jar");
    if !jar_path.exists() {
        eprintln!("heroes_lore.jar not present at {:?}, skipping", jar_path);
        return;
    }

    let jar_bytes = std::fs::read(&jar_path).expect("Failed to read heroes_lore.jar");

    // Phase 1: Boot Heroes Lore and simulate writing save _c (exact 6-byte config payload used by game)
    let exported_bytes = {
        let mut emu1 = J2meEmulator::new(240, 320, 44100);
        emu1.is_running = true;
        emu1.load_jar_with_filename(&jar_bytes, Some("heroes_lore.jar")).expect("Failed to load jar");

        // Open _c as game midlet does
        emu1.context.rms.open("_c", true).expect("Failed to open _c");
        let store = emu1.context.rms.stores.get_mut("_c").unwrap();
        // 6 bytes config payload: sound(1), vibration(1), difficulty(1), slot(1), checksum(2)
        let game_payload = [0x01, 0x01, 0x02, 0x00, 0xAB, 0xCD];
        store.add_record(&game_payload);

        let bytes = emu1.export_rms();
        assert!(!bytes.is_empty());
        bytes
        // emu1 dropped here
    };

    // Phase 2: Start brand new emulator instance, import saved _c, load game and verify midlet reads it
    let mut emu2 = J2meEmulator::new(240, 320, 44100);
    emu2.is_running = true;

    // Import save BEFORE loading JAR
    emu2.import_rms(&exported_bytes).expect("Failed to import _c save into emu2");

    // Verify store _c exists in RMS before boot
    assert!(emu2.context.rms.stores.contains_key("_c"));
    let store_c = emu2.context.rms.stores.get("_c").unwrap();
    assert_eq!(store_c.records.get(&1).unwrap(), &[0x01, 0x01, 0x02, 0x00, 0xAB, 0xCD]);

    // Boot game in emu2
    emu2.load_jar_with_filename(&jar_bytes, Some("heroes_lore.jar")).expect("Failed to load jar in emu2");

    // Tick for 60 frames
    for _ in 0..60 {
        emu2.tick(16.66667);
    }

    // Midlet must run without host panic or fatal exception
    assert_eq!(emu2.context.exception_telemetry.host_panics, 0);
    assert!(emu2.context.exception_telemetry.fatal_guest_exception.is_none());
}

#[test]
fn test_record_store_close_twice_throws_not_open_exception() {
    use j2me_core::heap::value::JavaValue;
    use j2me_stdlib::bridge::native_bridge::NativeBridge;

    let mut emu = J2meEmulator::new(240, 320, 44100);
    let name_id = emu.heap.alloc_string("CloseLoopTest");

    let rs_val = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "openRecordStore",
        "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
        None,
        &[JavaValue::Object(Some(name_id)), JavaValue::Int(1)],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("openRecordStore must succeed");
    let rs_id = rs_val.unwrap().as_object().unwrap().unwrap();

    // First close succeeds
    let close1 = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "closeRecordStore",
        "()V",
        Some(rs_id),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    );
    assert!(close1.is_ok(), "First closeRecordStore must succeed");

    // Second close must throw RecordStoreNotOpenException (prevents infinite close loops)
    let close2 = NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "closeRecordStore",
        "()V",
        Some(rs_id),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    );
    let err = close2.expect_err("Second closeRecordStore must throw RecordStoreNotOpenException");
    assert!(
        err.contains("RecordStoreNotOpenException"),
        "Expected RecordStoreNotOpenException, got: {}",
        err
    );
}
