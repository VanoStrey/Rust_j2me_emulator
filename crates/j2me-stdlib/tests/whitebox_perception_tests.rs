use j2me_core::classfile::attributes::ExceptionTableEntry;
use j2me_core::classfile::class_file::{ClassFile, MethodInfo, ACC_PUBLIC, ACC_STATIC};
use j2me_core::classfile::constant_pool::{ConstantPool, ConstantPoolEntry};
use j2me_core::heap::object::ArrayData;
use j2me_core::heap::value::JavaValue;
use j2me_core::vm::class_loader::PredecodedMethod;
use j2me_core::vm::frame::Frame;
use j2me_core::vm::instruction::Instruction;
use j2me_stdlib::bridge::context::GraphicsTarget;
use j2me_stdlib::bridge::native_bridge::NativeBridge;
use j2me_stdlib::J2meEmulator;
use std::collections::HashMap;
use std::sync::Arc;

#[test]
fn test_whitebox_opt_in_disabled_by_default_zero_overhead() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;
    assert!(!emu.is_whitebox_enabled());
    assert_eq!(emu.coverage_edge_count(), 0);
    assert_eq!(emu.coverage_hash(), 0);
    assert_eq!(emu.coverage_bucket(), 0);

    let frame = Frame::new(
        "App".into(),
        "run".into(),
        "()V".into(),
        Arc::new(vec![
            Instruction::IConst(1),
            Instruction::IConst(2),
            Instruction::IAdd,
            Instruction::Pop,
            Instruction::Return,
        ]),
        2,
        4,
        vec![],
        Arc::new(HashMap::new()),
    )
    .with_method_id(1);
    emu.scheduler.spawn("main", frame, None);
    emu.tick(16.6);

    let snap = emu.whitebox_snapshot();
    assert!(!snap.enabled);
    assert_eq!(snap.coverage_edges, 0);
    assert_eq!(snap.coverage_hash, 0);
    assert!(snap.frame_texts.is_empty());
    assert!(snap.recent_exceptions.is_empty());
    assert!(snap.recent_unhandled_apis.is_empty());
}

#[test]
fn test_whitebox_edge_coverage_and_caught_uncaught_exceptions() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.set_whitebox_enabled(true);
    emu.is_running = true;
    assert!(emu.is_whitebox_enabled());

    // Define class with a method that branches, catches an ArithmeticException, and returns.
    let cp = ConstantPool {
        entries: vec![
            ConstantPoolEntry::Empty,
            ConstantPoolEntry::Utf8("EdgeTest".into()),
            ConstantPoolEntry::Class { name_index: 1 },
        ],
    };
    let cf = ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: cp,
        access_flags: ACC_PUBLIC,
        this_class: "EdgeTest".into(),
        super_class: Some("java/lang/Object".into()),
        interfaces: vec![],
        fields: vec![],
        methods: vec![MethodInfo {
            access_flags: ACC_PUBLIC | ACC_STATIC,
            name: "run".into(),
            descriptor: "()V".into(),
            attributes: vec![],
        }],
        attributes: vec![],
    };
    emu.class_loader.define_class(cf);

    // Predecode custom method with an exception handler covering pc 0..3 -> handler at pc 4
    let mut pc_map = HashMap::new();
    for idx in 0u16..6 {
        pc_map.insert(idx, idx as usize);
    }
    let run_method = PredecodedMethod {
        method_id: 99,
        class_name: "EdgeTest".into(),
        name: "run".into(),
        descriptor: "()V".into(),
        access_flags: ACC_PUBLIC | ACC_STATIC,
        max_locals: 2,
        max_stack: 4,
        instructions: Arc::new(vec![
            Instruction::IConst(10), // 0
            Instruction::IConst(0),  // 1
            Instruction::IDiv,       // 2 -> throws ArithmeticException (caught -> 4)
            Instruction::Pop,        // 3
            Instruction::Pop,        // 4 (handler pops exception)
            Instruction::Return,     // 5
        ]),
        pc_map: Arc::new(pc_map),
        exception_table: vec![ExceptionTableEntry {
            start_pc: 0,
            end_pc: 3,
            handler_pc: 4,
            catch_type: 0,
            catch_class: None,
        }],
    };
    let frame = Frame::new(
        "EdgeTest".into(),
        "run".into(),
        "()V".into(),
        Arc::clone(&run_method.instructions),
        run_method.max_locals,
        run_method.max_stack,
        run_method.exception_table.clone(),
        Arc::clone(&run_method.pc_map),
    )
    .with_method_id(run_method.method_id);
    emu.scheduler.spawn("main", frame, None);
    emu.tick(16.6);

    assert!(
        emu.coverage_edge_count() >= 4,
        "Expected >= 4 edges recorded, got {}",
        emu.coverage_edge_count()
    );
    assert_ne!(emu.coverage_hash(), 0);
    assert_ne!(emu.coverage_bucket(), 0);

    let snap = emu.whitebox_snapshot();
    assert!(snap.enabled);
    assert!(
        snap.recent_exceptions
            .iter()
            .any(|e| e.caught && e.exception_class == "java/lang/ArithmeticException" && e.catch_location.is_some()),
        "Expected caught ArithmeticException in whitebox recent_exceptions, got {:?}",
        snap.recent_exceptions
    );

    // Also test uncaught native EXC exception (Class.forName missing class) + reset_coverage
    let missing = emu.heap.alloc_string("com.nonexistent.Probe");
    let frame2 = Frame::new(
        "EdgeTest".into(),
        "probe".into(),
        "()V".into(),
        Arc::new(vec![
            Instruction::LdcString("com.nonexistent.Probe".into()),
            Instruction::InvokeStatic {
                class_name: "java/lang/Class".into(),
                method_name: "forName".into(),
                descriptor: "(Ljava/lang/String;)Ljava/lang/Class;".into(),
            },
            Instruction::Pop,
            Instruction::Return,
        ]),
        1,
        2,
        vec![],
        Arc::new(HashMap::new()),
    )
    .with_method_id(100);
    let _ = missing;
    emu.scheduler.spawn("probe-thread", frame2, None);
    emu.tick(16.6);

    let snap2 = emu.whitebox_snapshot();
    assert!(
        snap2
            .recent_exceptions
            .iter()
            .any(|e| !e.caught && e.exception_class == "java/lang/ClassNotFoundException"),
        "Expected uncaught ClassNotFoundException in whitebox recent_exceptions, got {:?}",
        snap2.recent_exceptions
    );

    emu.reset_coverage();
    assert_eq!(emu.coverage_edge_count(), 0);
}

#[test]
fn test_whitebox_frame_texts_graphics_translate_flush_and_displayable_clear() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.set_whitebox_enabled(true);
    emu.is_running = true;

    let canvas1 = emu.heap.alloc_instance("javax/microedition/lcdui/Canvas");
    let canvas2 = emu.heap.alloc_instance("javax/microedition/lcdui/Canvas");
    let g_id = emu.heap.alloc_instance("javax/microedition/lcdui/Graphics");
    emu.context.current_displayable = Some(canvas1);
    emu.context
        .get_or_create_graphics(g_id, GraphicsTarget::Display);
    if let Some(gc) = emu.context.graphics_contexts.get_mut(&g_id) {
        gc.graphics.translate(10, 20);
    }

    let s1 = emu.heap.alloc_string("Play");
    let s2 = emu.heap.alloc_string("XXMenuYY");
    let chars = emu
        .heap
        .alloc_array(ArrayData::Char(vec!['O' as u16, 'K' as u16, '!' as u16]));

    NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "drawString",
        "(Ljava/lang/String;III)V",
        Some(g_id),
        &[
            JavaValue::Object(Some(s1)),
            JavaValue::Int(5),
            JavaValue::Int(6),
            JavaValue::Int(0),
        ],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();

    NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "drawSubstring",
        "(Ljava/lang/String;IIIII)V",
        Some(g_id),
        &[
            JavaValue::Object(Some(s2)),
            JavaValue::Int(2),
            JavaValue::Int(4),
            JavaValue::Int(12),
            JavaValue::Int(14),
            JavaValue::Int(0),
        ],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();

    NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "drawChar",
        "(CIII)V",
        Some(g_id),
        &[
            JavaValue::Int('Z' as i32),
            JavaValue::Int(1),
            JavaValue::Int(2),
            JavaValue::Int(0),
        ],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();

    NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "drawChars",
        "([CIIIII)V",
        Some(g_id),
        &[
            JavaValue::Object(Some(chars)),
            JavaValue::Int(0),
            JavaValue::Int(2),
            JavaValue::Int(30),
            JavaValue::Int(40),
            JavaValue::Int(0),
        ],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();

    // tick() commits staging_frame_texts when screen_dirty == true
    emu.tick(16.6);
    let snap = emu.whitebox_snapshot();
    assert_eq!(snap.frame_texts.len(), 4);
    assert_eq!(snap.frame_texts[0].text, "Play");
    assert_eq!(snap.frame_texts[0].x, 15);
    assert_eq!(snap.frame_texts[0].y, 26);
    assert_eq!(snap.frame_texts[0].target, "Display");
    assert_eq!(snap.frame_texts[1].text, "Menu");
    assert_eq!(snap.frame_texts[2].text, "Z");
    assert_eq!(snap.frame_texts[3].text, "OK");

    // Switching Displayable via Display.setCurrent clears frame_texts
    NativeBridge::dispatch(
        "javax/microedition/lcdui/Display",
        "setCurrent",
        "(Ljavax/microedition/lcdui/Displayable;)V",
        None,
        &[JavaValue::Object(Some(canvas2))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    assert!(emu.whitebox_snapshot().frame_texts.is_empty());

    // GameCanvas flushGraphics commits staging_frame_texts immediately
    emu.context.current_displayable = Some(canvas2);
    emu.context.get_or_create_game_canvas_buffer(canvas2);
    let gc_g = emu.heap.alloc_instance("javax/microedition/lcdui/Graphics");
    emu.context
        .get_or_create_graphics(gc_g, GraphicsTarget::GameCanvas(canvas2));
    let s3 = emu.heap.alloc_string("Level 1");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "drawString",
        "(Ljava/lang/String;III)V",
        Some(gc_g),
        &[
            JavaValue::Object(Some(s3)),
            JavaValue::Int(20),
            JavaValue::Int(30),
            JavaValue::Int(0),
        ],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/GameCanvas",
        "flushGraphics",
        "()V",
        Some(canvas2),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    let snap_gc = emu.whitebox_snapshot();
    assert_eq!(snap_gc.frame_texts.len(), 1);
    assert_eq!(snap_gc.frame_texts[0].text, "Level 1");
    assert_eq!(snap_gc.frame_texts[0].target, "GameCanvas");
}

#[test]
fn test_whitebox_unhandled_apis_ring_buffer() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.set_whitebox_enabled(true);
    emu.is_running = true;

    // 1. M3G fallback
    let _ = NativeBridge::dispatch(
        "javax/microedition/m3g/CustomUnknownNode",
        "isSupportedFeature",
        "()Z",
        None,
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();

    // 2. Universal Stub Fallback
    let _ = NativeBridge::dispatch(
        "com/vendor/proprietary/Sensor",
        "getReading",
        "()I",
        None,
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();

    let snap = emu.whitebox_snapshot();
    assert!(
        snap.recent_unhandled_apis
            .iter()
            .any(|a| a.signature == "javax/microedition/m3g/CustomUnknownNode.isSupportedFeature()Z"),
        "Expected M3G fallback in recent_unhandled_apis: {:?}",
        snap.recent_unhandled_apis
    );
    assert!(
        snap.recent_unhandled_apis
            .iter()
            .any(|a| a.signature == "com/vendor/proprietary/Sensor.getReading()I"),
        "Expected universal stub in recent_unhandled_apis: {:?}",
        snap.recent_unhandled_apis
    );
}
