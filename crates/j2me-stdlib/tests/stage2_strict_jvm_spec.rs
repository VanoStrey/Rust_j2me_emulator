use j2me_core::classfile::attributes::{AttributeInfo, CodeAttribute};
use j2me_core::classfile::class_file::{ClassFile, FieldInfo, MethodInfo, ACC_PUBLIC, ACC_STATIC};
use j2me_core::classfile::constant_pool::{ConstantPool, ConstantPoolEntry};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::green_thread::{GreenThread, ThreadId, ThreadState};
use j2me_core::vm::frame::Frame;
use j2me_core::vm::instruction::{Instruction, Predecoder};
use j2me_core::vm::interpreter::{Interpreter, StepResult};
use j2me_stdlib::bridge::native_bridge::NativeBridge;
use j2me_stdlib::J2meEmulator;
use std::collections::HashMap;
use std::sync::Arc;

#[test]
fn test_stg2_default_strict_mode_enabled() {
    let emu = J2meEmulator::new(240, 320, 44100);
    assert!(
        emu.is_strict_mode(),
        "Omega Stage 2 requires strict_mode = true by default"
    );
}

#[test]
fn test_stg2_class_forname_throws_cnfe_for_unknown_vendor_and_is_instance_honest() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    let main_frame = Frame::new(
        "App".into(),
        "main".into(),
        "()V".into(),
        Arc::new(vec![Instruction::Return]),
        2,
        2,
        vec![],
        Arc::new(HashMap::new()),
    );
    emu.scheduler.spawn("main", main_frame, None);

    // 1. Exotic unimplemented vendor probes MUST throw ClassNotFoundException
    for vendor_cls in [
        "com.motorola.funlight.FunLight",
        "com.samsung.util.AudioClip",
        "com.vodafone.v10.system.device.DeviceControl",
        "javax.microedition.location.LocationProvider",
    ] {
        let name_id = emu.heap.alloc_string(vendor_cls);
        let res = NativeBridge::dispatch(
            "java/lang/Class",
            "forName",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            None,
            &[JavaValue::Object(Some(name_id))],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );
        assert!(
            matches!(res, Err(ref e) if e.starts_with("EXC:java/lang/ClassNotFoundException:")),
            "Expected ClassNotFoundException for {}, got {:?}",
            vendor_cls,
            res
        );
    }

    // 2. Implemented platform classes & array descriptors MUST succeed
    for valid_cls in [
        "javax.microedition.lcdui.Canvas",
        "com.nokia.mid.ui.FullCanvas",
        "javax.microedition.m3g.Graphics3D",
        "[B",
    ] {
        let name_id = emu.heap.alloc_string(valid_cls);
        let res = NativeBridge::dispatch(
            "java/lang/Class",
            "forName",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            None,
            &[JavaValue::Object(Some(name_id))],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );
        assert!(
            matches!(res, Ok(Some(JavaValue::Object(Some(_))))),
            "Expected Class object for {}, got {:?}",
            valid_cls,
            res
        );
    }

    // 3. Honest Class.isInstance & Class.isAssignableFrom
    let canvas_cls_obj = emu
        .class_loader
        .get_or_create_class_object(&mut emu.heap, "javax/microedition/lcdui/Canvas");
    let full_canvas_cls_obj = emu
        .class_loader
        .get_or_create_class_object(&mut emu.heap, "com/nokia/mid/ui/FullCanvas");
    let full_canvas_inst = emu.heap.alloc_instance("com/nokia/mid/ui/FullCanvas");
    let str_inst = emu.heap.alloc_string("not a canvas");

    // null -> false (0)
    let null_check = NativeBridge::dispatch(
        "java/lang/Class",
        "isInstance",
        "(Ljava/lang/Object;)Z",
        Some(canvas_cls_obj),
        &[JavaValue::NULL],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    assert_eq!(null_check, Some(JavaValue::Int(0)));

    // String is NOT a Canvas -> 0
    let wrong_check = NativeBridge::dispatch(
        "java/lang/Class",
        "isInstance",
        "(Ljava/lang/Object;)Z",
        Some(canvas_cls_obj),
        &[JavaValue::Object(Some(str_inst))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    assert_eq!(wrong_check, Some(JavaValue::Int(0)));

    // FullCanvas IS a Canvas -> 1
    let sub_check = NativeBridge::dispatch(
        "java/lang/Class",
        "isInstance",
        "(Ljava/lang/Object;)Z",
        Some(canvas_cls_obj),
        &[JavaValue::Object(Some(full_canvas_inst))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    assert_eq!(sub_check, Some(JavaValue::Int(1)));

    // Canvas.isAssignableFrom(FullCanvas) -> 1; FullCanvas.isAssignableFrom(Canvas) -> 0
    let assign_up = NativeBridge::dispatch(
        "java/lang/Class",
        "isAssignableFrom",
        "(Ljava/lang/Class;)Z",
        Some(canvas_cls_obj),
        &[JavaValue::Object(Some(full_canvas_cls_obj))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    assert_eq!(assign_up, Some(JavaValue::Int(1)));

    let assign_down = NativeBridge::dispatch(
        "java/lang/Class",
        "isAssignableFrom",
        "(Ljava/lang/Class;)Z",
        Some(full_canvas_cls_obj),
        &[JavaValue::Object(Some(canvas_cls_obj))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    assert_eq!(assign_down, Some(JavaValue::Int(0)));
}

#[test]
fn test_stg2_invalid_opcode_surfaces_verify_error_instead_of_nop() {
    let cp = ConstantPool {
        entries: vec![ConstantPoolEntry::Empty],
    };
    let (instrs, pc_map) = Predecoder::decode_method_code(&[0xFE, 0xB1], &cp);
    let mut heap = j2me_core::heap::Heap::new();
    let mut cl = j2me_core::vm::class_loader::ClassLoader::new();
    let frame = Frame::new(
        "Corrupt".into(),
        "badOp".into(),
        "()V".into(),
        Arc::new(instrs),
        1,
        1,
        vec![],
        Arc::new(pc_map),
    );
    let mut thread = GreenThread::new(ThreadId(1), "main".into(), frame, None);
    let res = Interpreter::step_slice(&mut thread, &mut cl, &mut heap, 10);
    assert!(
        matches!(res, StepResult::Error(ref msg) if msg.contains("VerifyError")),
        "Expected VerifyError on illegal opcode 0xFE, got {:?}",
        res
    );
}

#[test]
fn test_stg2_atomic_clinit_waits_across_threads_and_marks_initialized_only_after_return() {
    // Build class `LazyInit` with static int `VAL` and `<clinit>()V`: iconst_5, iconst_5, iadd, putstatic VAL, return
    let cp_entries = vec![
        ConstantPoolEntry::Empty,
        ConstantPoolEntry::Utf8("LazyInit".into()),            // 1
        ConstantPoolEntry::Class { name_index: 1 },            // 2
        ConstantPoolEntry::Utf8("VAL".into()),                 // 3
        ConstantPoolEntry::Utf8("I".into()),                   // 4
        ConstantPoolEntry::NameAndType {                       // 5
            name_index: 3,
            descriptor_index: 4,
        },
        ConstantPoolEntry::FieldRef {                          // 6
            class_index: 2,
            name_and_type_index: 5,
        },
    ];
    let cf = ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: ConstantPool { entries: cp_entries },
        access_flags: ACC_PUBLIC,
        this_class: "LazyInit".into(),
        super_class: Some("java/lang/Object".into()),
        interfaces: vec![],
        fields: vec![FieldInfo {
            access_flags: ACC_PUBLIC | ACC_STATIC,
            name: "VAL".into(),
            descriptor: "I".into(),
            attributes: vec![],
        }],
        methods: vec![MethodInfo {
            access_flags: ACC_STATIC,
            name: "<clinit>".into(),
            descriptor: "()V".into(),
            attributes: vec![AttributeInfo::Code(CodeAttribute {
                max_stack: 4,
                max_locals: 1,
                // iconst_5 (0x08), iconst_5 (0x08), iadd (0x60), putstatic #6 (0xB3 0x00 0x06), return (0xB1)
                code: vec![0x08, 0x08, 0x60, 0xB3, 0x00, 0x06, 0xB1],
                exception_table: vec![],
                attributes: vec![],
            })],
        }],
        attributes: vec![],
    };

    let mut heap = j2me_core::heap::Heap::new();
    let mut cl = j2me_core::vm::class_loader::ClassLoader::new();
    cl.define_class(cf);

    let reader_code = Arc::new(vec![
        Instruction::GetStatic {
            class_name: "LazyInit".into(),
            field_name: "VAL".into(),
            descriptor: "I".into(),
        },
        Instruction::IReturn,
    ]);

    let mut t1 = GreenThread::new(
        ThreadId(1),
        "t1".into(),
        Frame::new(
            "Caller".into(),
            "read".into(),
            "()I".into(),
            Arc::clone(&reader_code),
            1,
            2,
            vec![],
            Arc::new(HashMap::new()),
        ),
        None,
    );
    let mut t2 = GreenThread::new(
        ThreadId(2),
        "t2".into(),
        Frame::new(
            "Caller".into(),
            "read".into(),
            "()I".into(),
            Arc::clone(&reader_code),
            1,
            2,
            vec![],
            Arc::new(HashMap::new()),
        ),
        None,
    );

    // Step 1 instruction on T1: triggers `<clinit>`, pushes `<clinit>` frame, NOT YET marked Initialized!
    let _ = Interpreter::step_slice(&mut t1, &mut cl, &mut heap, 2);
    assert!(
        !cl.is_initialized("LazyInit"),
        "Class MUST NOT be marked Initialized before <clinit> returns!"
    );

    // T2 attempts to read LazyInit.VAL while T1 is mid-<clinit> -> T2 yields without seeing stale VAL=0!
    let t2_res = Interpreter::step_slice(&mut t2, &mut cl, &mut heap, 2);
    assert!(
        matches!(t2_res, StepResult::Yield),
        "Concurrent thread T2 must yield while T1 is executing <clinit>, got {:?}",
        t2_res
    );

    // Now T1 finishes `<clinit>` and returns
    let _ = Interpreter::step_slice(&mut t1, &mut cl, &mut heap, 20);
    assert!(
        cl.is_initialized("LazyInit"),
        "Class MUST be marked Initialized once <clinit> returns normally"
    );

    // T2 now resumes and reads the initialized static value `10` (5 + 5)
    let _ = Interpreter::step_slice(&mut t2, &mut cl, &mut heap, 10);
    assert_eq!(
        cl.get_static_with_heap(&mut heap, "LazyInit", "VAL", "I"),
        JavaValue::Int(10)
    );
}

#[test]
fn test_stg2_honest_monitors_and_thread_priority_scheduling() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    let lock_obj = emu.heap.alloc_instance("java/lang/Object");

    let th_low_obj = emu.heap.alloc_instance("java/lang/Thread");
    let th_high_obj = emu.heap.alloc_instance("java/lang/Thread");

    let mk_frame = || {
        Frame::new(
            "Worker".into(),
            "run".into(),
            "()V".into(),
            Arc::new(vec![Instruction::Nop, Instruction::Return]),
            2,
            2,
            vec![],
            Arc::new(HashMap::new()),
        )
    };

    let t_low = emu.scheduler.spawn("low", mk_frame(), Some(th_low_obj));
    let t_high = emu.scheduler.spawn("high", mk_frame(), Some(th_high_obj));

    // Set priorities via NativeBridge (also verify setPriority returns void `Ok(None)`, not Int(5)!)
    let set_low = NativeBridge::dispatch(
        "java/lang/Thread",
        "setPriority",
        "(I)V",
        Some(th_low_obj),
        &[JavaValue::Int(2)],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    assert_eq!(set_low, None, "Thread.setPriority(I)V must return void (None)");

    let set_high = NativeBridge::dispatch(
        "java/lang/Thread",
        "setPriority",
        "(I)V",
        Some(th_high_obj),
        &[JavaValue::Int(9)],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        1,
    )
    .unwrap();
    assert_eq!(set_high, None);

    let get_high = NativeBridge::dispatch(
        "java/lang/Thread",
        "getPriority",
        "()I",
        Some(th_high_obj),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        1,
    )
    .unwrap();
    assert_eq!(get_high, Some(JavaValue::Int(9)));

    // Highest priority Ready thread (index 1, priority 9) must be scheduled before index 0 (priority 2)
    assert_eq!(emu.scheduler.next_ready_thread_index(), Some(1));

    // Honest monitor ownership: if t_low owns `lock_obj` and sleeps, while t_high is Blocked on `lock_obj`,
    // `break_deadlocks()` MUST NOT steal `lock_obj` ownership from `t_low`!
    assert!(emu.scheduler.try_acquire_monitor(t_low, lock_obj));
    emu.scheduler.threads[0].state = ThreadState::Blocked {
        monitor: lock_obj,
        pending_recursion: 1,
    }; // even in pathological all-Blocked cycle
    emu.scheduler.block_on_monitor(t_high, lock_obj, 1);
    assert!(!emu.scheduler.break_deadlocks());
    assert_eq!(
        emu.scheduler.get_monitor_owner(lock_obj),
        Some(t_low),
        "Monitor owner MUST NEVER be forcibly stolen by break_deadlocks"
    );
}

#[test]
fn test_stg2_unified_softbar_geometry() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    assert_eq!(emu.context.softkey_bar_height(), 24);

    let canvas = emu.heap.alloc_instance("javax/microedition/lcdui/Canvas");
    let cmd = emu.heap.alloc_instance("javax/microedition/lcdui/Command");
    let lbl = emu.heap.alloc_string("OK");
    emu.heap
        .set_field(cmd, "label", JavaValue::Object(Some(lbl)));
    emu.heap.set_field(cmd, "commandType", JavaValue::Int(4));
    emu.context.current_displayable = Some(canvas);
    emu.context.add_command(canvas, cmd, &emu.heap);

    // Clear framebuffer to pure white, then render softkey bar
    emu.context.framebuffer.fill(0xFFFFFFFF);
    emu.render_softkey_bar();

    // Row 295 (320 - 24 - 1) must still be white; row 296 (320 - 24) must be the softbar top border!
    assert_eq!(emu.context.framebuffer[295 * 240 + 10], 0xFFFFFFFF);
    assert_eq!(
        emu.context.framebuffer[296 * 240 + 10],
        0xFF3A4E66,
        "Softkey bar top border must start at y = 320 - 24 = 296 (matching Canvas.getHeight = 296)"
    );
}

#[test]
fn test_stg2_command_menu_overlay_and_fullscreen_softbar() {
    let mut emu = J2meEmulator::new(128, 128, 44100);
    let canvas = emu.heap.alloc_instance("javax/microedition/lcdui/Canvas");
    let listener = emu.heap.alloc_instance("javax/microedition/lcdui/Canvas");
    emu.context.current_displayable = Some(canvas);
    emu.context.set_command_listener(canvas, Some(listener));

    let make_cmd = |emu: &mut J2meEmulator, label: &str, cmd_type: i32| {
        let cmd = emu.heap.alloc_instance("javax/microedition/lcdui/Command");
        let lbl = emu.heap.alloc_string(label);
        emu.heap.set_field(cmd, "label", JavaValue::Object(Some(lbl)));
        emu.heap
            .set_field(cmd, "commandType", JavaValue::Int(cmd_type));
        emu.heap.set_field(cmd, "priority", JavaValue::Int(1));
        cmd
    };

    let c_exit = make_cmd(&mut emu, "Exit", 7);
    let c_help = make_cmd(&mut emu, "Help", 5);
    let c_play = make_cmd(&mut emu, "Play", 1);
    let c_high = make_cmd(&mut emu, "High Scores", 1);

    for cmd in [c_exit, c_help, c_play, c_high] {
        emu.context.add_command(canvas, cmd, &emu.heap);
    }
    emu.context
        .displayable_commands
        .entry(canvas)
        .or_default()
        .is_full_screen = true;

    assert!(emu.context.has_command_menu(canvas));
    assert_eq!(
        emu.context.get_menu_soft2_command(canvas, &emu.heap),
        Some(c_exit)
    );

    // Even with setFullScreenMode(true), listener-backed commands render the softkey bar
    emu.context.framebuffer.fill(0xFFFFFFFF);
    emu.render_softkey_bar();
    let bar_start = 128 - emu.context.softkey_bar_height() as usize;
    assert_eq!(emu.context.framebuffer[bar_start * 128 + 10], 0xFF3A4E66);

    // Pressing Soft1 opens the command menu overlay and renders it above the softbar
    emu.key_event(-6, true);
    assert!(emu.context.command_menu_open);

    // Pressing DOWN selects index 1 ("Play"), then Soft2 cancels
    emu.key_event(-2, true);
    assert_eq!(emu.context.command_menu_index, 1);

    emu.key_event(-7, true);
    assert!(!emu.context.command_menu_open);
}

#[test]
fn test_stg2_jvm01_strict_disables_stub_fabrication_and_new_instance_checks() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    assert!(emu.is_strict_mode());

    // 1. Universal Stub Fallback under strict_mode = true: no object fabrication, no fake `1`
    for method in ["isSupported3D", "isAvailable", "canVibrate", "hasCamera"] {
        let res = NativeBridge::dispatch(
            "com/motorola/funlight/FunLight",
            method,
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
        assert_eq!(
            res,
            Some(JavaValue::Int(0)),
            "strict_mode must return 0 for {method}"
        );
    }
    let stub_obj = NativeBridge::dispatch(
        "com/samsung/util/AudioClip",
        "getInstance",
        "()Lcom/samsung/util/AudioClip;",
        None,
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    assert_eq!(stub_obj, Some(JavaValue::Object(None)));

    // 2. M3G catch-all under strict_mode = true: no object fabrication, boolean returns 0
    let m3g_bool = NativeBridge::dispatch(
        "javax/microedition/m3g/UnknownExt",
        "isSupported",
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
    assert_eq!(m3g_bool, Some(JavaValue::Int(0)));

    let m3g_obj = NativeBridge::dispatch(
        "javax/microedition/m3g/UnknownExt",
        "getNode",
        "()Ljavax/microedition/m3g/Node;",
        None,
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    assert_eq!(m3g_obj, Some(JavaValue::Object(None)));

    // 3. Class.newInstance throws InstantiationException for ACC_INTERFACE / ACC_ABSTRACT
    for (cls_name, flags) in [
        ("MyInterface", j2me_core::classfile::class_file::ACC_PUBLIC | j2me_core::classfile::class_file::ACC_INTERFACE),
        ("MyAbstract", j2me_core::classfile::class_file::ACC_PUBLIC | j2me_core::classfile::class_file::ACC_ABSTRACT),
    ] {
        emu.class_loader.define_class(ClassFile {
            magic: 0xCAFEBABE,
            minor_version: 0,
            major_version: 47,
            constant_pool: ConstantPool {
                entries: vec![ConstantPoolEntry::Empty],
            },
            access_flags: flags,
            this_class: cls_name.into(),
            super_class: Some("java/lang/Object".into()),
            interfaces: vec![],
            fields: vec![],
            methods: vec![],
            attributes: vec![],
        });
        let cls_obj = emu
            .class_loader
            .get_or_create_class_object(&mut emu.heap, cls_name);
        let res = NativeBridge::dispatch(
            "java/lang/Class",
            "newInstance",
            "()Ljava/lang/Object;",
            Some(cls_obj),
            &[],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        );
        assert!(
            matches!(res, Err(ref e) if e.starts_with("EXC:java/lang/InstantiationException:")),
            "Expected InstantiationException for {}, got {:?}",
            cls_name,
            res
        );
    }

    // 4. ClassLoader::has_known_class checks both `classes` and `predecoded_methods`
    assert!(!emu.class_loader.has_known_class("NotLoaded"));
    assert!(emu.class_loader.has_known_class("MyInterface"));
    emu.class_loader.mark_erroneous("MyAbstract");
    let err_name = emu.heap.alloc_string("MyAbstract");
    let for_err = NativeBridge::dispatch(
        "java/lang/Class",
        "forName",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        None,
        &[JavaValue::Object(Some(err_name))],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    );
    assert!(
        matches!(for_err, Err(ref e) if e.starts_with("EXC:java/lang/NoClassDefFoundError:")),
        "Class.forName on Erroneous class must throw NoClassDefFoundError, got {:?}",
        for_err
    );
}

#[test]
fn test_stg2_jvm02_verify_error_on_bad_cp_truncation_and_catch_type() {
    let cp = ConstantPool {
        entries: vec![ConstantPoolEntry::Empty],
    };

    // Truncated bipush [0x10], bad CP getstatic [0xB2, 0x00, 0x7F], bad ldc [0x12, 0x7F]
    for bad_code in [
        vec![0x10],
        vec![0xB2, 0x00, 0x7F],
        vec![0x12, 0x7F],
        vec![0xBB, 0x00, 0x7F],
    ] {
        let (instrs, pc_map) = Predecoder::decode_method_code(&bad_code, &cp);
        let mut heap = j2me_core::heap::Heap::new();
        let mut cl = j2me_core::vm::class_loader::ClassLoader::new();
        let frame = Frame::new(
            "Corrupt".into(),
            "bad".into(),
            "()V".into(),
            Arc::new(instrs),
            1,
            1,
            vec![],
            Arc::new(pc_map),
        );
        let mut thread = GreenThread::new(ThreadId(1), "main".into(), frame, None);
        let res = Interpreter::step_slice(&mut thread, &mut cl, &mut heap, 10);
        assert!(
            matches!(res, StepResult::Error(ref msg) if msg.contains("VerifyError")),
            "Expected VerifyError for bytecode {:?}, got {:?}",
            bad_code,
            res
        );
    }

    // Invalid catch_type != 0 in Code exception table MUST return Err instead of becoming None (finally)
    let cp_code = ConstantPool {
        entries: vec![
            ConstantPoolEntry::Empty,
            ConstantPoolEntry::Utf8("Code".into()),
        ],
    };
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1u16.to_be_bytes()); // name_index = 1 ("Code")
    let payload_len = 2 + 2 + 4 + 1 + 2 + 8 + 2; // 21 bytes
    bytes.extend_from_slice(&(payload_len as u32).to_be_bytes());
    bytes.extend_from_slice(&1u16.to_be_bytes()); // max_stack
    bytes.extend_from_slice(&1u16.to_be_bytes()); // max_locals
    bytes.extend_from_slice(&1u32.to_be_bytes()); // code_length = 1
    bytes.push(0xB1); // return
    bytes.extend_from_slice(&1u16.to_be_bytes()); // exception_table_length = 1
    bytes.extend_from_slice(&0u16.to_be_bytes()); // start_pc
    bytes.extend_from_slice(&1u16.to_be_bytes()); // end_pc
    bytes.extend_from_slice(&0u16.to_be_bytes()); // handler_pc
    bytes.extend_from_slice(&99u16.to_be_bytes()); // invalid catch_type != 0!
    bytes.extend_from_slice(&0u16.to_be_bytes()); // sub_attr_count = 0
    let mut reader = bytes.as_slice();
    let parsed = AttributeInfo::parse(&mut reader, &cp_code);
    assert!(
        parsed.is_err(),
        "Invalid non-zero catch_type must fail parsing instead of becoming catch-all finally"
    );
}

#[test]
fn test_stg2_jvm03_two_pass_clinit_mark_erroneous_and_j2ss_roundtrip() {
    use j2me_core::vm::class_loader::ClassInitState;

    // Build Base (with <clinit>) and Sub extends Base (without <clinit>)
    let cp = ConstantPool {
        entries: vec![
            ConstantPoolEntry::Empty,
            ConstantPoolEntry::Utf8("Base".into()),
            ConstantPoolEntry::Class { name_index: 1 },
        ],
    };
    let mut cl = j2me_core::vm::class_loader::ClassLoader::new();
    cl.define_class(ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: cp.clone(),
        access_flags: ACC_PUBLIC,
        this_class: "Base".into(),
        super_class: Some("java/lang/Object".into()),
        interfaces: vec![],
        fields: vec![],
        methods: vec![MethodInfo {
            access_flags: ACC_STATIC,
            name: "<clinit>".into(),
            descriptor: "()V".into(),
            attributes: vec![AttributeInfo::Code(CodeAttribute {
                max_stack: 1,
                max_locals: 1,
                code: vec![0xB1],
                exception_table: vec![],
                attributes: vec![],
            })],
        }],
        attributes: vec![],
    });
    cl.define_class(ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: cp,
        access_flags: ACC_PUBLIC,
        this_class: "Sub".into(),
        super_class: Some("Base".into()),
        interfaces: vec![],
        fields: vec![],
        methods: vec![],
        attributes: vec![],
    });

    // Simulate Thread 2 currently holding BeingInitialized on Sub while Base is still Uninitialized
    cl.mark_being_initialized("Sub", 2);
    let mut heap = j2me_core::heap::Heap::new();
    let frame = Frame::new(
        "Caller".into(),
        "go".into(),
        "()V".into(),
        Arc::new(vec![Instruction::New("Sub".into()), Instruction::Return]),
        1,
        2,
        vec![],
        Arc::new(HashMap::new()),
    );
    let mut t1 = GreenThread::new(ThreadId(1), "t1".into(), frame, None);
    let res = Interpreter::step_slice(&mut t1, &mut cl, &mut heap, 2);
    assert!(matches!(res, StepResult::Yield));
    assert_eq!(
        cl.get_init_state("Base"),
        ClassInitState::Uninitialized,
        "2-pass clinit MUST NOT poison Base as BeingInitialized when Sub causes YieldWait"
    );

    // mark_erroneous removes from initialized_classes and flips is_initialized to false
    cl.mark_initialized("Base");
    assert!(cl.is_initialized("Base"));
    cl.mark_erroneous("Base");
    assert!(!cl.is_initialized("Base"));
    assert_eq!(cl.get_init_state("Base"), ClassInitState::Erroneous);

    // J2SS preserves strict_mode and erroneous_classes
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.set_strict_mode(false);
    emu.class_loader.mark_initialized("OkClass");
    emu.class_loader.mark_erroneous("BrokenClass");
    let saved = emu.export_savestate();

    let mut emu2 = J2meEmulator::new(240, 320, 44100);
    assert!(emu2.is_strict_mode());
    emu2.import_savestate(&saved).unwrap();
    assert!(!emu2.is_strict_mode());
    assert!(emu2.class_loader.is_initialized("OkClass"));
    assert_eq!(
        emu2.class_loader.get_init_state("BrokenClass"),
        ClassInitState::Erroneous
    );

    // Backward-compat #[serde(default)]: legacy J2SS JSON without strict_mode/erroneous_classes
    let mut val: serde_json::Value =
        serde_json::from_slice(&miniz_oxide::inflate::decompress_to_vec(&saved[8..]).unwrap())
            .unwrap();
    let obj = val.as_object_mut().unwrap();
    obj.remove("strict_mode");
    obj.remove("erroneous_classes");
    let legacy_json = serde_json::to_vec(&val).unwrap();
    let legacy_compressed = miniz_oxide::deflate::compress_to_vec(&legacy_json, 6);
    let mut legacy_j2ss = Vec::with_capacity(8 + legacy_compressed.len());
    legacy_j2ss.extend_from_slice(b"J2SS");
    legacy_j2ss.extend_from_slice(&(legacy_json.len() as u32).to_le_bytes());
    legacy_j2ss.extend_from_slice(&legacy_compressed);
    let mut emu3 = J2meEmulator::new(240, 320, 44100);
    emu3.set_strict_mode(false);
    emu3.import_savestate(&legacy_j2ss).unwrap();
    assert!(
        emu3.is_strict_mode(),
        "#[serde(default)] for strict_mode on legacy J2SS must default to true"
    );
}

#[test]
fn test_stg2_jvm04_thread_init_inherits_priority_and_start_applies_priority() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.class_loader.define_class(ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: ConstantPool {
            entries: vec![ConstantPoolEntry::Empty],
        },
        access_flags: ACC_PUBLIC,
        this_class: "WorkerThread".into(),
        super_class: Some("java/lang/Thread".into()),
        interfaces: vec![],
        fields: vec![],
        methods: vec![MethodInfo {
            access_flags: ACC_PUBLIC,
            name: "run".into(),
            descriptor: "()V".into(),
            attributes: vec![AttributeInfo::Code(CodeAttribute {
                max_stack: 1,
                max_locals: 1,
                code: vec![0xB1],
                exception_table: vec![],
                attributes: vec![],
            })],
        }],
        attributes: vec![],
    });

    let parent_frame = Frame::new(
        "Parent".into(),
        "run".into(),
        "()V".into(),
        Arc::new(vec![Instruction::Return]),
        1,
        1,
        vec![],
        Arc::new(HashMap::new()),
    );
    let parent_tid = emu.scheduler.spawn("parent", parent_frame, None);
    emu.scheduler.threads[0].priority = 8;

    let child_obj = emu.heap.alloc_instance("WorkerThread");
    NativeBridge::dispatch(
        "java/lang/Thread",
        "<init>",
        "()V",
        Some(child_obj),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    assert_eq!(emu.heap.get_field(child_obj, "priority"), JavaValue::Int(8));

    // Change priority before start(), then verify start() propagates it to GreenThread
    NativeBridge::dispatch(
        "java/lang/Thread",
        "setPriority",
        "(I)V",
        Some(child_obj),
        &[JavaValue::Int(3)],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();
    NativeBridge::dispatch(
        "java/lang/Thread",
        "start",
        "()V",
        Some(child_obj),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .unwrap();

    let child_thread = emu
        .scheduler
        .threads
        .iter()
        .find(|t| t.id != parent_tid && t.java_thread_obj == Some(child_obj))
        .expect("Spawned child GreenThread must exist");
    assert_eq!(child_thread.priority, 3);
}

#[test]
fn test_stg2_string_and_boxed_hashcode() {
    let mut emu = J2meEmulator::new(240, 320, 44100);
    let s_empty = emu.heap.alloc_string("");
    let s_abc = emu.heap.alloc_string("abc");
    let s_typo = emu.heap.alloc_string("/typomini.dat");
    let int_obj = emu.heap.alloc_instance("java/lang/Integer");
    emu.heap.set_field(int_obj, "value", JavaValue::Int(42));
    let bool_true = emu.heap.alloc_instance("java/lang/Boolean");
    emu.heap.set_field(bool_true, "value", JavaValue::Int(1));

    let call_hash = |emu: &mut J2meEmulator, cls: &str, obj| {
        NativeBridge::dispatch(
            cls,
            "hashCode",
            "()I",
            Some(obj),
            &[],
            &mut emu.heap,
            &mut emu.class_loader,
            &mut emu.scheduler,
            &mut emu.context,
            0,
        )
        .unwrap()
    };

    // Java spec: "".hashCode() == 0, "abc".hashCode() == 97*31^2 + 98*31 + 99 == 96354
    assert_eq!(call_hash(&mut emu, "java/lang/String", s_empty), Some(JavaValue::Int(0)));
    assert_eq!(call_hash(&mut emu, "java/lang/String", s_abc), Some(JavaValue::Int(96354)));
    // Dynamic dispatch via java/lang/Object.hashCode() must also return String's polynomial hash
    assert_eq!(call_hash(&mut emu, "java/lang/Object", s_abc), Some(JavaValue::Int(96354)));
    let expected_typo = "/typomini.dat"
        .encode_utf16()
        .fold(0i32, |h, u| h.wrapping_mul(31).wrapping_add(u as i32));
    assert_eq!(
        call_hash(&mut emu, "java/lang/String", s_typo),
        Some(JavaValue::Int(expected_typo))
    );
    assert_eq!(call_hash(&mut emu, "java/lang/Integer", int_obj), Some(JavaValue::Int(42)));
    assert_eq!(call_hash(&mut emu, "java/lang/Object", int_obj), Some(JavaValue::Int(42)));
    assert_eq!(call_hash(&mut emu, "java/lang/Boolean", bool_true), Some(JavaValue::Int(1231)));
}

#[test]
fn test_stg2_jvm05_midlet_clinit_runs_before_init_on_load_jar() {
    // Build a valid minimal MIDlet .class ("TestClinitMidlet") whose <clinit> sets
    // static `ready = 42` and whose <init> copies `ready` into static `observed`.
    let mut cls = Vec::new();
    let push_u16 = |b: &mut Vec<u8>, v: u16| b.extend_from_slice(&v.to_be_bytes());
    let push_u32 = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_be_bytes());
    let push_utf8 = |b: &mut Vec<u8>, s: &str| {
        b.push(1);
        push_u16(b, s.len() as u16);
        b.extend_from_slice(s.as_bytes());
    };

    push_u32(&mut cls, 0xCAFEBABE);
    push_u16(&mut cls, 0);
    push_u16(&mut cls, 47);
    // ConstantPool (15 entries => count 16):
    // 1: Utf8 "TestClinitMidlet"
    // 2: Class #1
    // 3: Utf8 "javax/microedition/midlet/MIDlet"
    // 4: Class #3
    // 5: Utf8 "ready"
    // 6: Utf8 "I"
    // 7: NameAndType #5:#6
    // 8: Fieldref #2.#7  (TestClinitMidlet.ready:I)
    // 9: Utf8 "observed"
    // 10: NameAndType #9:#6
    // 11: Fieldref #2.#10 (TestClinitMidlet.observed:I)
    // 12: Utf8 "<clinit>"
    // 13: Utf8 "()V"
    // 14: Utf8 "<init>"
    // 15: Utf8 "startApp"
    // 16: Utf8 "Code"
    push_u16(&mut cls, 17);
    push_utf8(&mut cls, "TestClinitMidlet");
    cls.push(7); push_u16(&mut cls, 1);
    push_utf8(&mut cls, "javax/microedition/midlet/MIDlet");
    cls.push(7); push_u16(&mut cls, 3);
    push_utf8(&mut cls, "ready");
    push_utf8(&mut cls, "I");
    cls.push(12); push_u16(&mut cls, 5); push_u16(&mut cls, 6);
    cls.push(9); push_u16(&mut cls, 2); push_u16(&mut cls, 7);
    push_utf8(&mut cls, "observed");
    cls.push(12); push_u16(&mut cls, 9); push_u16(&mut cls, 6);
    cls.push(9); push_u16(&mut cls, 2); push_u16(&mut cls, 10);
    push_utf8(&mut cls, "<clinit>");
    push_utf8(&mut cls, "()V");
    push_utf8(&mut cls, "<init>");
    push_utf8(&mut cls, "startApp");
    push_utf8(&mut cls, "Code");

    push_u16(&mut cls, 0x0021); // ACC_PUBLIC | ACC_SUPER
    push_u16(&mut cls, 2);      // this_class
    push_u16(&mut cls, 4);      // super_class
    push_u16(&mut cls, 0);      // interfaces_count

    // 2 static int fields: ready, observed
    push_u16(&mut cls, 2);
    for name_idx in [5u16, 9u16] {
        push_u16(&mut cls, 0x0009); // ACC_PUBLIC | ACC_STATIC
        push_u16(&mut cls, name_idx);
        push_u16(&mut cls, 6); // "I"
        push_u16(&mut cls, 0); // attributes_count
    }

    // 3 methods: <clinit>, <init>, startApp
    let push_method = |b: &mut Vec<u8>, flags: u16, name_idx: u16, code: &[u8]| {
        push_u16(b, flags);
        push_u16(b, name_idx);
        push_u16(b, 13); // "()V"
        push_u16(b, 1);  // 1 attribute ("Code")
        push_u16(b, 16); // "Code"
        push_u32(b, (12 + code.len()) as u32);
        push_u16(b, 2);  // max_stack
        push_u16(b, 1);  // max_locals
        push_u32(b, code.len() as u32);
        b.extend_from_slice(code);
        push_u16(b, 0);  // exception_table_length
        push_u16(b, 0);  // attributes_count
    };
    push_u16(&mut cls, 3);
    // <clinit>: bipush 42; putstatic #8 (ready); return
    push_method(&mut cls, 0x0008, 12, &[0x10, 42, 0xB3, 0x00, 8, 0xB1]);
    // <init>: getstatic #8 (ready); putstatic #11 (observed); return
    push_method(&mut cls, 0x0001, 14, &[0xB2, 0x00, 8, 0xB3, 0x00, 11, 0xB1]);
    // startApp: return
    push_method(&mut cls, 0x0001, 15, &[0xB1]);
    push_u16(&mut cls, 0); // class attributes_count

    // Package into a stored-entry JAR
    let manifest = b"Manifest-Version: 1.0\r\nMIDlet-1: ClinitTest, , TestClinitMidlet\r\n";
    let entries: &[(&str, &[u8])] = &[
        ("META-INF/MANIFEST.MF", manifest),
        ("TestClinitMidlet.class", &cls),
    ];
    let mut jar = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in entries {
        let offset = jar.len() as u32;
        let nb = name.as_bytes();
        let sz = data.len() as u32;
        jar.extend_from_slice(&0x04034b50u32.to_le_bytes());
        jar.extend_from_slice(&10u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&sz.to_le_bytes());
        jar.extend_from_slice(&sz.to_le_bytes());
        jar.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(nb);
        jar.extend_from_slice(data);

        cd.extend_from_slice(&0x02014b50u32.to_le_bytes());
        cd.extend_from_slice(&10u16.to_le_bytes());
        cd.extend_from_slice(&10u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&sz.to_le_bytes());
        cd.extend_from_slice(&sz.to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&offset.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_off = jar.len() as u32;
    let cd_sz = cd.len() as u32;
    jar.extend_from_slice(&cd);
    jar.extend_from_slice(&0x06054b50u32.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    jar.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    jar.extend_from_slice(&cd_sz.to_le_bytes());
    jar.extend_from_slice(&cd_off.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.load_jar(&jar).expect("load_jar must succeed");
    let _ = emu.tick(16.666);

    assert_eq!(
        emu.class_loader.get_static("TestClinitMidlet", "observed", "I"),
        JavaValue::Int(42),
        "MIDlet <clinit> must run before <init> on load_jar"
    );
}
