use j2me_core::classfile::class_file::{ClassFile, FieldInfo, ACC_PUBLIC};
use j2me_core::classfile::constant_pool::{ConstantPool, ConstantPoolEntry};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::green_thread::ThreadState;
use j2me_core::vm::class_loader::ClassLoader;
use j2me_core::vm::frame::Frame;
use j2me_core::vm::instruction::Instruction;
use j2me_core::vm::interpreter::Interpreter;
use j2me_core::vm::symbol::SymbolTable;
use j2me_stdlib::J2meEmulator;
use std::collections::HashMap;
use std::sync::Arc;

fn make_class(name: &str, super_name: Option<&str>, fields: &[(&str, &str)]) -> ClassFile {
    ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: ConstantPool {
            entries: vec![ConstantPoolEntry::Empty],
        },
        access_flags: ACC_PUBLIC,
        this_class: name.to_string(),
        super_class: super_name.map(|s| s.to_string()),
        interfaces: vec![],
        fields: fields
            .iter()
            .map(|(n, d)| FieldInfo {
                access_flags: ACC_PUBLIC,
                name: (*n).to_string(),
                descriptor: (*d).to_string(),
                attributes: vec![],
            })
            .collect(),
        methods: vec![],
        attributes: vec![],
    }
}

#[test]
fn test_stg3_symbol_table_and_flat_field_slots_gc_and_savestate() {
    let mut syms = SymbolTable::new();
    let s1 = syms.intern("java/lang/Object");
    let s2 = syms.intern("java/lang/Object");
    let s3 = syms.intern("java/lang/String");
    assert_eq!(s1, s2);
    assert_ne!(s1, s3);
    assert_eq!(syms.resolve(s1), Some("java/lang/Object"));
    assert_eq!(syms.resolve(s3), Some("java/lang/String"));

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.class_loader.define_class(make_class(
        "BaseEntity",
        Some("java/lang/Object"),
        &[("x", "I"), ("tag", "Ljava/lang/String;")],
    ));
    emu.class_loader.define_class(make_class(
        "PlayerEntity",
        Some("BaseEntity"),
        &[("hp", "I")],
    ));

    let slot_x = emu
        .class_loader
        .resolve_field_slot("PlayerEntity", "x", "I")
        .expect("Inherited field BaseEntity.x must resolve to a FieldSlot");
    let slot_tag = emu
        .class_loader
        .resolve_field_slot("PlayerEntity", "tag", "Ljava/lang/String;")
        .expect("Inherited field BaseEntity.tag must resolve to a FieldSlot");
    let slot_hp = emu
        .class_loader
        .resolve_field_slot("PlayerEntity", "hp", "I")
        .expect("Declared field PlayerEntity.hp must resolve to a FieldSlot");
    assert_ne!(slot_x, slot_hp);
    assert_ne!(slot_tag, slot_hp);

    // Execute bytecode that allocates PlayerEntity, writes flat slots (x=42, hp=100, tag="Hero"), reads them back
    let code = Arc::new(vec![
        Instruction::New("PlayerEntity".to_string()),
        Instruction::Dup,
        Instruction::IConst(42),
        Instruction::PutField {
            class_name: "PlayerEntity".to_string(),
            field_name: "x".to_string(),
            descriptor: "I".to_string(),
        },
        Instruction::Dup,
        Instruction::IConst(100),
        Instruction::PutField {
            class_name: "PlayerEntity".to_string(),
            field_name: "hp".to_string(),
            descriptor: "I".to_string(),
        },
        Instruction::Dup,
        Instruction::LdcString("Hero".to_string()),
        Instruction::PutField {
            class_name: "PlayerEntity".to_string(),
            field_name: "tag".to_string(),
            descriptor: "Ljava/lang/String;".to_string(),
        },
        Instruction::AStore(0),
        Instruction::ALoad(0),
        Instruction::GetField {
            class_name: "PlayerEntity".to_string(),
            field_name: "x".to_string(),
            descriptor: "I".to_string(),
        },
        Instruction::ALoad(0),
        Instruction::GetField {
            class_name: "PlayerEntity".to_string(),
            field_name: "hp".to_string(),
            descriptor: "I".to_string(),
        },
        Instruction::IAdd,
        Instruction::IStore(1),
        Instruction::Return,
    ]);

    let steps_before_return = code.len() - 1;
    let frame = Frame::new(
        "Main".into(),
        "run".into(),
        "()V".into(),
        code,
        2,
        4,
        vec![],
        Arc::new(HashMap::new()),
    );
    emu.scheduler.spawn("main", frame, None);
    let _ = Interpreter::step_slice(
        &mut emu.scheduler.threads[0],
        &mut emu.class_loader,
        &mut emu.heap,
        steps_before_return,
    );

    // Verify flat slots were populated and `x + hp == 42 + 100 == 142` before frame returns
    let live_frame = emu.scheduler.threads[0]
        .call_stack
        .first()
        .expect("Main.run frame must still be live before Return");
    assert_eq!(
        live_frame.get_local(1),
        JavaValue::Int(142),
        "GetField on flat slots must compute 42 + 100 == 142"
    );
    let entity_id = live_frame
        .get_local(0)
        .as_object()
        .expect("local 0 must hold PlayerEntity ref")
        .expect("PlayerEntity ref must be non-null");
    assert_eq!(emu.heap.get_field_slot(entity_id, slot_x), Some(JavaValue::Int(42)));
    assert_eq!(emu.heap.get_field_slot(entity_id, slot_hp), Some(JavaValue::Int(100)));
    let tag_id = emu
        .heap
        .get_field_slot(entity_id, slot_tag)
        .and_then(|v| v.as_object().ok().flatten())
        .expect("tag flat slot must hold String ref");
    assert_eq!(emu.heap.get_string_utf8(tag_id).as_deref(), Some("Hero"));

    // Finish Return cleanly
    let _ = Interpreter::step_slice(
        &mut emu.scheduler.threads[0],
        &mut emu.class_loader,
        &mut emu.heap,
        4,
    );

    // Directly test GC tracing of an object reference stored exclusively in `InstanceData::slots`
    let layout = emu.class_loader.get_instance_layout("PlayerEntity");
    let obj_id = emu.heap.alloc_instance_with_layout("PlayerEntity", &layout);
    let str_id = emu.heap.alloc_string("AliveInFlatSlot");
    emu.heap.set_field_slot(obj_id, slot_tag, JavaValue::Object(Some(str_id)));
    emu.heap.set_field_slot(obj_id, slot_hp, JavaValue::Int(77));
    emu.midlet_obj = Some(obj_id);

    emu.force_gc();
    assert!(
        emu.heap.get(str_id).is_some(),
        "GC MUST trace ObjectId references stored in flat InstanceData::slots"
    );
    assert_eq!(emu.heap.get_field_slot(obj_id, slot_hp), Some(JavaValue::Int(77)));

    // Verify J2SS SaveState roundtrip preserves flat `InstanceData::slots`
    let snap = emu.export_savestate();
    let mut restored = J2meEmulator::new(240, 320, 44100);
    restored.import_savestate(&snap).unwrap();
    assert_eq!(
        restored.heap.get_field_slot(obj_id, slot_hp),
        Some(JavaValue::Int(77))
    );
    assert_eq!(
        restored.heap.get_field_slot(obj_id, slot_tag),
        Some(JavaValue::Object(Some(str_id)))
    );
}

#[test]
fn test_stg3_incremental_classloader_cache_preserves_unrelated_entries() {
    let mut cl = ClassLoader::new();
    cl.define_class(make_class("pkg/BaseA", Some("java/lang/Object"), &[]));
    cl.define_class(make_class("pkg/SubA", Some("pkg/BaseA"), &[]));
    assert!(cl.is_instance_of("pkg/SubA", "pkg/BaseA"));
    assert!(!cl.instance_of_cache.borrow().is_empty());

    // Defining unrelated ClassB MUST NOT wipe SubA->BaseA positive `instance_of_cache` entry!
    let before = cl.instance_of_cache.borrow().len();
    cl.define_class(make_class("pkg/ClassB", Some("java/lang/Object"), &[]));
    assert!(
        cl.instance_of_cache.borrow().len() >= before,
        "Incremental cache invalidation must preserve unrelated positive entries"
    );
}

#[test]
fn test_stg3_event_driven_next_wake_ms() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    // Idle emulator with no threads/timers/ui events -> -1
    assert_eq!(emu.next_wake_ms(), -1);

    let frame = Frame::new(
        "App".into(),
        "run".into(),
        "()V".into(),
        Arc::new(vec![Instruction::Return]),
        1,
        1,
        vec![],
        Arc::new(HashMap::new()),
    );
    emu.scheduler.spawn("worker", frame, None);
    // Ready thread -> wake immediately (0 ms)
    assert_eq!(emu.next_wake_ms(), 0);

    // Sleeping thread until t=50 (current_time_ms=0) -> 50 ms
    emu.scheduler.threads[0].state = ThreadState::Sleeping { wake_time_ms: 50 };
    assert_eq!(emu.next_wake_ms(), 50);

    // Scheduled timer at t=20 -> overrides 50 ms down to 20 ms
    let timer_id = emu.heap.alloc_instance("java/util/Timer");
    let task_id = emu.heap.alloc_instance("java/util/TimerTask");
    emu.context
        .timers
        .schedule(timer_id, task_id, 20, None, false, 0)
        .unwrap();
    assert_eq!(emu.next_wake_ms(), 20);
}
