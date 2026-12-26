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
fn test_cluster2_class_reflections_and_stream_exceptions() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let initial_frame = Frame::new(
        "TestClass".to_string(),
        "testMethod".to_string(),
        "()V".to_string(),
        Arc::new(vec![]),
        10,
        10,
        vec![],
        Arc::new(HashMap::new()),
    );
    scheduler.threads.push(GreenThread::new(
        ThreadId(0),
        "test_main".to_string(),
        initial_frame,
        None,
    ));
    let mut context = VmContext::new(240, 320, 44100);

    // 1. Class.forName on a registered class succeeds (unknown classes throw ClassNotFoundException)
    cl.define_class(j2me_core::classfile::class_file::ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: j2me_core::classfile::constant_pool::ConstantPool {
            entries: vec![j2me_core::classfile::constant_pool::ConstantPoolEntry::Empty],
        },
        access_flags: 0x0001,
        this_class: "com/test/GameService".to_string(),
        super_class: Some("java/lang/Object".to_string()),
        interfaces: vec![],
        fields: vec![],
        methods: vec![],
        attributes: vec![],
    });
    let class_name_str = heap.alloc_string("com.test.GameService");
    let cls_obj = NativeBridge::dispatch(
        "java/lang/Class",
        "forName",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        None,
        &[JavaValue::Object(Some(class_name_str))],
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

    // Verify instance class is "java/lang/Class"
    if let Some(ObjectData::Instance(inst)) = heap.get(cls_obj) {
        assert_eq!(inst.class_name, "java/lang/Class");
    } else {
        panic!("Class.forName must allocate an instance of java/lang/Class");
    }

    // 2. Class.newInstance on Class object returns an instance of target class
    let instance_obj = NativeBridge::dispatch(
        "java/lang/Class",
        "newInstance",
        "()Ljava/lang/Object;",
        Some(cls_obj),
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

    if let Some(ObjectData::Instance(inst)) = heap.get(instance_obj) {
        assert_eq!(inst.class_name, "com/test/GameService");
    } else {
        panic!("Class.newInstance must allocate an instance of the target class");
    }

    // 3. DataInputStream on null inner stream must throw NullPointerException
    let dis_obj = heap.alloc_instance("java/io/DataInputStream");
    // "in" field is None (null)
    let read_err = NativeBridge::dispatch(
        "java/io/DataInputStream",
        "readByte",
        "()B",
        Some(dis_obj),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(read_err.is_err());
    let err_str = read_err.unwrap_err();
    assert!(
        err_str.contains("EXC:java/lang/NullPointerException"),
        "Must format as Java exception EXC:java/lang/NullPointerException, got: {}",
        err_str
    );

    // 4. System.getProperty unknown key returns null
    let prop_key = heap.alloc_string("unknown.system.property");
    let prop_res = NativeBridge::dispatch(
        "java/lang/System",
        "getProperty",
        "(Ljava/lang/String;)Ljava/lang/String;",
        None,
        &[JavaValue::Object(Some(prop_key))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();
    assert_eq!(prop_res, JavaValue::NULL);
}

#[test]
fn test_phase48_acc_synchronized_method_monitors_contract() {
    use j2me_core::classfile::attributes::ExceptionTableEntry;
    use j2me_core::classfile::class_file::{ACC_PUBLIC, ACC_STATIC, ACC_SYNCHRONIZED};
    use j2me_core::vm::class_loader::PredecodedMethod;
    use j2me_core::vm::instruction::Instruction;
    use j2me_stdlib::J2meEmulator;

    // 1. Test synchronized instance method: wait(10) + notifyAll() succeeds without bytecode monitorenter
    {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        emu.is_running = true;

        // Predecode synchronized method TestSync.syncMethod:()V
        // Bytecode: aload_0; ldc2_w 10L; invokevirtual wait(J)V; aload_0; invokevirtual notifyAll()V; return
        let sync_method = PredecodedMethod {
            method_id: 1,
            class_name: "TestSync".to_string(),
            name: "syncMethod".to_string(),
            descriptor: "()V".to_string(),
            access_flags: ACC_PUBLIC | ACC_SYNCHRONIZED,
            max_locals: 2,
            max_stack: 4,
            instructions: Arc::new(vec![
                Instruction::ALoad(0),
                Instruction::LdcLong(10),
                Instruction::InvokeVirtual {
                    class_name: "java/lang/Object".to_string(),
                    method_name: "wait".to_string(),
                    descriptor: "(J)V".to_string(),
                },
                Instruction::ALoad(0),
                Instruction::InvokeVirtual {
                    class_name: "java/lang/Object".to_string(),
                    method_name: "notifyAll".to_string(),
                    descriptor: "()V".to_string(),
                },
                Instruction::Return,
            ]),
            pc_map: Arc::new(HashMap::new()),
            exception_table: Vec::new(),
        };
        emu.class_loader.predecoded_methods.insert(
            (
                "TestSync".to_string(),
                "syncMethod".to_string(),
                "()V".to_string(),
            ),
            Arc::new(sync_method),
        );

        let target_obj = emu.heap.alloc_instance("TestSync");

        // Caller frame: invokevirtual TestSync.syncMethod()V; return
        let mut caller_pc_map = HashMap::new();
        caller_pc_map.insert(0, 0);
        caller_pc_map.insert(1, 1);
        let caller_frame = Frame::new(
            "Main".to_string(),
            "run".to_string(),
            "()V".to_string(),
            Arc::new(vec![
                Instruction::ALoad(0),
                Instruction::InvokeVirtual {
                    class_name: "TestSync".to_string(),
                    method_name: "syncMethod".to_string(),
                    descriptor: "()V".to_string(),
                },
                Instruction::Return,
            ]),
            2,
            4,
            Vec::new(),
            Arc::new(caller_pc_map),
        );

        let _tid = emu.scheduler.spawn("TestThread", caller_frame, None);
        emu.scheduler.threads[0].call_stack[0].set_local(0, JavaValue::Object(Some(target_obj)));

        // Run slice: syncMethod enters, locks target_obj, waits 10ms, wakes, calls notifyAll, returns
        // Monitor is cleanly released on exit!
        for _ in 0..5 {
            emu.tick(50.0);
        }

        // Verify thread completed without uncaught IllegalMonitorStateException
        assert_eq!(
            emu.context.exception_telemetry.guest_exceptions_uncaught, 0,
            "Synchronized wait must not throw uncaught exceptions"
        );
        assert_eq!(
            emu.scheduler.get_monitor_owner(target_obj),
            None,
            "Monitor must be fully released after synchronized method returns"
        );
    }

    // 2. Test unsynchronized method: wait(10) throws IllegalMonitorStateException!
    {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        emu.is_running = true;

        // Predecode unsynchronized method TestSync.unsyncMethod:()V
        let unsync_method = PredecodedMethod {
            method_id: 2,
            class_name: "TestSync".to_string(),
            name: "unsyncMethod".to_string(),
            descriptor: "()V".to_string(),
            access_flags: ACC_PUBLIC, // NOT SYNCHRONIZED
            max_locals: 2,
            max_stack: 4,
            instructions: Arc::new(vec![
                Instruction::ALoad(0),
                Instruction::LdcLong(10),
                Instruction::InvokeVirtual {
                    class_name: "java/lang/Object".to_string(),
                    method_name: "wait".to_string(),
                    descriptor: "(J)V".to_string(),
                },
                Instruction::Return,
            ]),
            pc_map: Arc::new(HashMap::new()),
            exception_table: Vec::new(),
        };
        emu.class_loader.predecoded_methods.insert(
            (
                "TestSync".to_string(),
                "unsyncMethod".to_string(),
                "()V".to_string(),
            ),
            Arc::new(unsync_method),
        );

        let target_obj = emu.heap.alloc_instance("TestSync");

        let mut caller_pc_map = HashMap::new();
        caller_pc_map.insert(0, 0);
        caller_pc_map.insert(1, 1);
        let caller_frame = Frame::new(
            "Main".to_string(),
            "run".to_string(),
            "()V".to_string(),
            Arc::new(vec![
                Instruction::ALoad(0),
                Instruction::InvokeVirtual {
                    class_name: "TestSync".to_string(),
                    method_name: "unsyncMethod".to_string(),
                    descriptor: "()V".to_string(),
                },
                Instruction::Return,
            ]),
            2,
            4,
            Vec::new(),
            Arc::new(caller_pc_map),
        );

        emu.scheduler.spawn("TestThread", caller_frame, None);
        emu.scheduler.threads[0].call_stack[0].set_local(0, JavaValue::Object(Some(target_obj)));

        for _ in 0..5 {
            emu.tick(50.0);
        }

        // Must throw IllegalMonitorStateException
        assert!(
            emu.context.exception_telemetry.guest_exceptions_uncaught > 0,
            "Unsynchronized wait must throw IllegalMonitorStateException"
        );
        let last_exc = emu
            .context
            .exception_telemetry
            .last_uncaught
            .as_ref()
            .unwrap();
        assert_eq!(
            last_exc.exception_class,
            "java/lang/IllegalMonitorStateException"
        );
    }

    // 3. Test static synchronized method locks Class object
    {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        emu.is_running = true;

        let static_sync_method = PredecodedMethod {
            method_id: 3,
            class_name: "TestSync".to_string(),
            name: "staticSync".to_string(),
            descriptor: "()V".to_string(),
            access_flags: ACC_PUBLIC | ACC_STATIC | ACC_SYNCHRONIZED,
            max_locals: 1,
            max_stack: 2,
            instructions: Arc::new(vec![Instruction::Return]),
            pc_map: Arc::new(HashMap::new()),
            exception_table: Vec::new(),
        };
        emu.class_loader.predecoded_methods.insert(
            (
                "TestSync".to_string(),
                "staticSync".to_string(),
                "()V".to_string(),
            ),
            Arc::new(static_sync_method),
        );

        let caller_frame = Frame::new(
            "Main".to_string(),
            "run".to_string(),
            "()V".to_string(),
            Arc::new(vec![
                Instruction::InvokeStatic {
                    class_name: "TestSync".to_string(),
                    method_name: "staticSync".to_string(),
                    descriptor: "()V".to_string(),
                },
                Instruction::Return,
            ]),
            1,
            2,
            Vec::new(),
            Arc::new(HashMap::new()),
        );

        emu.scheduler.spawn("StaticTest", caller_frame, None);
        for _ in 0..3 {
            emu.tick(50.0);
        }

        let cls_obj = emu
            .class_loader
            .get_or_create_class_object(&mut emu.heap, "TestSync");
        assert_eq!(
            emu.scheduler.get_monitor_owner(cls_obj),
            None,
            "Static synchronized method must release Class monitor on exit"
        );
    }

    // 4. Test exception unwinding releases monitor
    {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        emu.is_running = true;

        let sync_throw_method = PredecodedMethod {
            method_id: 4,
            class_name: "TestSync".to_string(),
            name: "syncThrow".to_string(),
            descriptor: "()V".to_string(),
            access_flags: ACC_PUBLIC | ACC_SYNCHRONIZED,
            max_locals: 2,
            max_stack: 4,
            instructions: Arc::new(vec![
                Instruction::AConstNull,
                Instruction::AThrow, // throws NPE
            ]),
            pc_map: Arc::new(HashMap::new()),
            exception_table: Vec::new(),
        };
        emu.class_loader.predecoded_methods.insert(
            (
                "TestSync".to_string(),
                "syncThrow".to_string(),
                "()V".to_string(),
            ),
            Arc::new(sync_throw_method),
        );

        let target_obj = emu.heap.alloc_instance("TestSync");

        let mut pc_map = HashMap::new();
        pc_map.insert(0, 0);
        pc_map.insert(1, 1);
        pc_map.insert(2, 2);
        pc_map.insert(3, 3);
        let caller_frame = Frame::new(
            "Main".to_string(),
            "run".to_string(),
            "()V".to_string(),
            Arc::new(vec![
                Instruction::ALoad(0),
                Instruction::InvokeVirtual {
                    class_name: "TestSync".to_string(),
                    method_name: "syncThrow".to_string(),
                    descriptor: "()V".to_string(),
                },
                Instruction::Pop, // handler at pc=2
                Instruction::Return,
            ]),
            2,
            4,
            vec![ExceptionTableEntry {
                start_pc: 0,
                end_pc: 2,
                handler_pc: 2,
                catch_type: 0,
                catch_class: None,
            }],
            Arc::new(pc_map),
        );

        emu.scheduler.spawn("UnwindTest", caller_frame, None);
        emu.scheduler.threads[0].call_stack[0].set_local(0, JavaValue::Object(Some(target_obj)));

        for _ in 0..5 {
            emu.tick(50.0);
        }

        // Exception was caught by caller, syncThrow frame was unwound -> monitor must be released!
        assert_eq!(
            emu.scheduler.get_monitor_owner(target_obj),
            None,
            "Exception unwinding must release monitor of synchronized method"
        );
        assert_eq!(emu.context.exception_telemetry.guest_exceptions_caught, 1);
    }
}

#[test]
fn test_phase491_stack_contract() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let stack_id = heap.alloc_instance("java/util/Stack");
    NativeBridge::dispatch(
        "java/util/Stack",
        "<init>",
        "()V",
        Some(stack_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Stack.<init> must succeed");

    // Initially empty
    let is_empty = NativeBridge::dispatch(
        "java/util/Stack",
        "empty",
        "()Z",
        Some(stack_id),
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
    assert_eq!(is_empty, 1);

    // Push item 1
    let item1 = heap.alloc_string("Hello");
    let push_ret = NativeBridge::dispatch(
        "java/util/Stack",
        "push",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        Some(stack_id),
        &[JavaValue::Object(Some(item1))],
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
    assert_eq!(push_ret, Some(item1));

    // Push item 2
    let item2 = heap.alloc_string("World");
    NativeBridge::dispatch(
        "java/util/Stack",
        "push",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        Some(stack_id),
        &[JavaValue::Object(Some(item2))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Peek should return item2
    let peek_ret = NativeBridge::dispatch(
        "java/util/Stack",
        "peek",
        "()Ljava/lang/Object;",
        Some(stack_id),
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
    .unwrap();
    assert_eq!(peek_ret, Some(item2));

    // Pop item 2
    let pop1 = NativeBridge::dispatch(
        "java/util/Stack",
        "pop",
        "()Ljava/lang/Object;",
        Some(stack_id),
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
    .unwrap();
    assert_eq!(pop1, Some(item2));

    // Pop item 1
    let pop2 = NativeBridge::dispatch(
        "java/util/Stack",
        "pop",
        "()Ljava/lang/Object;",
        Some(stack_id),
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
    .unwrap();
    assert_eq!(pop2, Some(item1));

    // Pop empty should throw EmptyStackException
    let pop_empty = NativeBridge::dispatch(
        "java/util/Stack",
        "pop",
        "()Ljava/lang/Object;",
        Some(stack_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(
        pop_empty.is_err(),
        "Popping empty stack must throw exception"
    );
}

#[test]
fn test_phase50_string_intern_and_region_matches_contract() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let str_id = heap.alloc_string("HeroesLore");

    // Test String.intern() returns the string reference
    let interned = NativeBridge::dispatch(
        "java/lang/String",
        "intern",
        "()Ljava/lang/String;",
        Some(str_id),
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
    .unwrap();
    assert_eq!(interned, Some(str_id));

    // Test String.regionMatches(ZILjava/lang/String;II)Z
    let other_id = heap.alloc_string("lore_online");
    let match_res = NativeBridge::dispatch(
        "java/lang/String",
        "regionMatches",
        "(ZILjava/lang/String;II)Z",
        Some(str_id),
        &[
            JavaValue::Int(1), // ignoreCase = true
            JavaValue::Int(6), // toffset = 6 ("Lore")
            JavaValue::Object(Some(other_id)),
            JavaValue::Int(0), // ooffset = 0 ("lore")
            JavaValue::Int(4), // len = 4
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
    assert_eq!(
        match_res, 1,
        "regionMatches ignoreCase should match 'Lore' with 'lore'"
    );
}

#[test]
fn test_phase50_string_buffer_set_char_at_contract() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let sb_id = heap.alloc_instance("java/lang/StringBuffer");
    let init_str = heap.alloc_string("DoomRPG");
    heap.set_field(sb_id, "str", JavaValue::Object(Some(init_str)));

    // setCharAt(4, 'X') -> "DoomXPG"
    NativeBridge::dispatch(
        "java/lang/StringBuffer",
        "setCharAt",
        "(IC)V",
        Some(sb_id),
        &[JavaValue::Int(4), JavaValue::Int('X' as i32)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let res_str = heap
        .get_field(sb_id, "str")
        .as_object()
        .ok()
        .flatten()
        .and_then(|id| heap.get_string_utf8(id))
        .unwrap();
    assert_eq!(res_str, "DoomXPG");
}

#[test]
fn test_string_buffer_get_chars() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Create StringBuffer("Hello World")
    let sb_id = heap.alloc_instance("java/lang/StringBuffer");
    let init_str = heap.alloc_string("Hello World");
    NativeBridge::dispatch(
        "java/lang/StringBuffer",
        "<init>",
        "(Ljava/lang/String;)V",
        Some(sb_id),
        &[JavaValue::Object(Some(init_str))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Create char[10] array
    let dst_arr = heap.alloc_array(ArrayData::Char(vec![0u16; 10]));

    // getChars(6, 11, dst, 2) -> "World" into dst[2..7]
    NativeBridge::dispatch(
        "java/lang/StringBuffer",
        "getChars",
        "(II[CI)V",
        Some(sb_id),
        &[
            JavaValue::Int(6),
            JavaValue::Int(11),
            JavaValue::Object(Some(dst_arr)),
            JavaValue::Int(2),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let chars = match heap.get(dst_arr).unwrap() {
        ObjectData::Array(ArrayData::Char(arr)) => arr.clone(),
        _ => panic!("Expected char array"),
    };
    let sub: String = chars[2..7].iter().filter_map(|&c| char::from_u32(c as u32)).collect();
    assert_eq!(sub, "World");

    // Test Out of Bounds
    let err = NativeBridge::dispatch(
        "java/lang/StringBuffer",
        "getChars",
        "(II[CI)V",
        Some(sb_id),
        &[
            JavaValue::Int(6),
            JavaValue::Int(12), // beyond length 11
            JavaValue::Object(Some(dst_arr)),
            JavaValue::Int(2),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(err.is_err(), "Must throw StringIndexOutOfBoundsException");
}

#[test]
fn test_date_init_and_get_time() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    scheduler.current_time_ms = 1792941234567;
    let mut context = VmContext::new(240, 320, 44100);

    // Test Date.<init>()
    let d1 = heap.alloc_instance("java/util/Date");
    NativeBridge::dispatch(
        "java/util/Date",
        "<init>",
        "()V",
        Some(d1),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let t1 = NativeBridge::dispatch(
        "java/util/Date",
        "getTime",
        "()J",
        Some(d1),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_long()
    .unwrap();
    assert_eq!(t1, 1792941234567i64);

    // Test Date.<init>(1234567890L)
    let d2 = heap.alloc_instance("java/util/Date");
    NativeBridge::dispatch(
        "java/util/Date",
        "<init>",
        "(J)V",
        Some(d2),
        &[JavaValue::Long(1234567890i64)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let t2 = NativeBridge::dispatch(
        "java/util/Date",
        "getTime",
        "()J",
        Some(d2),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap()
    .as_long()
    .unwrap();
    assert_eq!(t2, 1234567890i64);
}

#[test]
fn test_message_digest_md5_and_sha1() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // MD5 test
    let algo_str = heap.alloc_string("MD5");
    let md_id = NativeBridge::dispatch(
        "java/security/MessageDigest",
        "getInstance",
        "(Ljava/lang/String;)Ljava/security/MessageDigest;",
        None,
        &[JavaValue::Object(Some(algo_str))],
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

    let bytes = b"abc";
    let input_arr = heap.alloc_array(ArrayData::Byte(bytes.iter().map(|&b| b as i8).collect()));
    NativeBridge::dispatch(
        "java/security/MessageDigest",
        "update",
        "([B)V",
        Some(md_id),
        &[JavaValue::Object(Some(input_arr))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let digest_val = NativeBridge::dispatch(
        "java/security/MessageDigest",
        "digest",
        "()[B",
        Some(md_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();

    let digest_arr_id = digest_val.as_object().unwrap().unwrap();
    let digest_bytes = match heap.get(digest_arr_id).unwrap() {
        ObjectData::Array(ArrayData::Byte(b)) => b.iter().map(|&x| x as u8).collect::<Vec<_>>(),
        _ => panic!("Expected byte array"),
    };

    assert_eq!(digest_bytes.len(), 16);
    assert_eq!(
        digest_bytes,
        vec![
            0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0,
            0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1, 0x7f, 0x72
        ]
    );

    // SHA-1 test
    let sha_str = heap.alloc_string("SHA-1");
    let sha_md_id = NativeBridge::dispatch(
        "java/security/MessageDigest",
        "getInstance",
        "(Ljava/lang/String;)Ljava/security/MessageDigest;",
        None,
        &[JavaValue::Object(Some(sha_str))],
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

    NativeBridge::dispatch(
        "java/security/MessageDigest",
        "update",
        "([B)V",
        Some(sha_md_id),
        &[JavaValue::Object(Some(input_arr))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let sha_digest_val = NativeBridge::dispatch(
        "java/security/MessageDigest",
        "digest",
        "()[B",
        Some(sha_md_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();

    let sha_digest_arr_id = sha_digest_val.as_object().unwrap().unwrap();
    let sha_digest_bytes = match heap.get(sha_digest_arr_id).unwrap() {
        ObjectData::Array(ArrayData::Byte(b)) => b.iter().map(|&x| x as u8).collect::<Vec<_>>(),
        _ => panic!("Expected byte array"),
    };
    assert_eq!(sha_digest_bytes.len(), 20);
    assert_eq!(
        sha_digest_bytes,
        vec![
            0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e,
            0x25, 0x71, 0x78, 0x50, 0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d
        ]
    );
}

#[test]
fn test_system_exception_hierarchy_matching() {
    let cl = ClassLoader::new();

    // 1. InvalidRecordIDException is subclass of RecordStoreException, Exception, Throwable
    assert!(cl.is_instance_of(
        "javax/microedition/rms/InvalidRecordIDException",
        "javax/microedition/rms/RecordStoreException"
    ));
    assert!(cl.is_instance_of(
        "javax/microedition/rms/InvalidRecordIDException",
        "java/lang/Exception"
    ));
    assert!(cl.is_instance_of(
        "javax/microedition/rms/InvalidRecordIDException",
        "java/lang/Throwable"
    ));

    // 2. EOFException is subclass of IOException and Exception
    assert!(cl.is_instance_of(
        "java/io/EOFException",
        "java/io/IOException"
    ));
    assert!(cl.is_instance_of(
        "java/io/EOFException",
        "java/lang/Exception"
    ));

    // 3. NoSuchElementException is subclass of RuntimeException and Exception
    assert!(cl.is_instance_of(
        "java/util/NoSuchElementException",
        "java/lang/RuntimeException"
    ));
    assert!(cl.is_instance_of(
        "java/util/NoSuchElementException",
        "java/lang/Exception"
    ));
}

#[test]
fn test_class_new_instance_invokes_default_constructor() {
    use j2me_core::classfile::class_file::ACC_PUBLIC;
    use j2me_core::vm::class_loader::PredecodedMethod;
    use j2me_core::vm::instruction::Instruction;
    use j2me_stdlib::J2meEmulator;

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;

    // Define DynamicTarget.<init>()V that sets field "initialized" to 999
    let init_method = PredecodedMethod {
        method_id: 7,
        class_name: "DynamicTarget".to_string(),
        name: "<init>".to_string(),
        descriptor: "()V".to_string(),
        access_flags: ACC_PUBLIC,
        max_locals: 1,
        max_stack: 2,
        instructions: Arc::new(vec![
            Instruction::ALoad(0),
            Instruction::SiPush(999),
            Instruction::PutField {
                class_name: "DynamicTarget".to_string(),
                field_name: "initialized".to_string(),
                descriptor: "I".to_string(),
            },
            Instruction::Return,
        ]),
        pc_map: Arc::new(HashMap::new()),
        exception_table: Vec::new(),
    };

    emu.class_loader.predecoded_methods.insert(
        (
            "DynamicTarget".to_string(),
            "<init>".to_string(),
            "()V".to_string(),
        ),
        Arc::new(init_method),
    );

    let caller_frame = Frame::new(
        "Main".to_string(),
        "run".to_string(),
        "()V".to_string(),
        Arc::new(vec![
            Instruction::LdcString("DynamicTarget".to_string()),
            Instruction::InvokeStatic {
                class_name: "java/lang/Class".to_string(),
                method_name: "forName".to_string(),
                descriptor: "(Ljava/lang/String;)Ljava/lang/Class;".to_string(),
            },
            Instruction::InvokeVirtual {
                class_name: "java/lang/Class".to_string(),
                method_name: "newInstance".to_string(),
                descriptor: "()Ljava/lang/Object;".to_string(),
            },
            Instruction::AStore(0),
            Instruction::Return,
        ]),
        1,
        2,
        Vec::new(),
        Arc::new(HashMap::new()),
    );

    let _tid = emu.scheduler.spawn("MainThread", caller_frame, None);

    for _ in 0..20 {
        emu.tick(16.0);
    }

    println!("Total heap allocations: {}", emu.heap.total_allocations);
    println!("Recent calls: {:?}", emu.context.recent_native_calls);
    let mut found = false;
    for id_num in 1..=emu.heap.total_allocations {
        let oid = j2me_core::heap::object::ObjectId(id_num as u32);
        if let Some(ObjectData::Instance(inst)) = emu.heap.get(oid) {
            if inst.class_name == "DynamicTarget" {
                if emu.heap.get_field(oid, "initialized") == JavaValue::Int(999) {
                    found = true;
                    break;
                }
            }
        }
    }
    assert!(
        found,
        "Class.newInstance() must invoke default constructor <init>()V and initialize fields"
    );
}

#[test]
fn test_phase57_deadlock_breaker_spurious_wakeup() {
    let mut heap = Heap::new();
    let mut scheduler = Scheduler::new(1000);

    // Spawn 2 threads
    let dummy_frame1 = Frame::new(
        "Test1".to_string(),
        "run".to_string(),
        "()V".to_string(),
        std::sync::Arc::new(Vec::new()),
        2,
        2,
        vec![],
        std::sync::Arc::new(std::collections::HashMap::new()),
    );
    let dummy_frame2 = Frame::new(
        "Test2".to_string(),
        "run".to_string(),
        "()V".to_string(),
        std::sync::Arc::new(Vec::new()),
        2,
        2,
        vec![],
        std::sync::Arc::new(std::collections::HashMap::new()),
    );

    let tid1 = scheduler.spawn("Worker1", dummy_frame1, None);
    let _tid2 = scheduler.spawn("Worker2", dummy_frame2, None);

    let lock_obj = heap.alloc_instance("java/lang/Object");

    // Acquire lock and wait on monitor with no timeout
    assert!(scheduler.try_acquire_monitor(tid1, lock_obj));
    assert!(scheduler.wait_monitor(tid1, lock_obj, None).is_ok());

    // Worker2 also waits on another lock
    let lock2 = heap.alloc_instance("java/lang/Object");
    assert!(scheduler.try_acquire_monitor(_tid2, lock2));
    assert!(scheduler.wait_monitor(_tid2, lock2, None).is_ok());

    // In this state, neither thread is Ready and none are sleeping -> true deadlock condition
    assert_eq!(scheduler.next_ready_thread_index(), None);

    // Deadlock breaker should wake a waiting thread
    let broke_deadlock = scheduler.break_deadlocks();
    assert!(broke_deadlock, "break_deadlocks must break thread deadlock condition");
    assert!(scheduler.next_ready_thread_index().is_some(), "at least one thread must be ready after deadlock breaker");
}

#[test]
fn test_phase57_universal_stub_fallback_vendor_apis() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);
    context.strict_mode = false; // Explicitly exercise legacy non-strict vendor stub fallback

    // 1. Siemens vibrator (void method)
    let res_void = NativeBridge::dispatch(
        "com/siemens/mp/game/Vibrator",
        "triggerVibrator",
        "(I)V",
        None,
        &[JavaValue::Int(100)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert_eq!(res_void, Ok(None));

    // 2. Motorola Lighting query (boolean query)
    let res_bool = NativeBridge::dispatch(
        "com/motorola/multimedia/Lighting",
        "isSupported",
        "()Z",
        None,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert_eq!(res_bool, Ok(Some(JavaValue::Int(1))));

    // 3. Bluetooth byte array retrieval (array return type)
    let res_arr = NativeBridge::dispatch(
        "javax/bluetooth/LocalDevice",
        "getBluetoothAddressBytes",
        "()[B",
        None,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(matches!(res_arr, Ok(Some(JavaValue::Object(Some(_))))), "Array return type must return non-null array instance");

    // 4. Vendor object factory (object return type)
    let res_obj = NativeBridge::dispatch(
        "com/siemens/mp/game/GraphicObject",
        "createGraphicObject",
        "()Lcom/siemens/mp/game/GraphicObject;",
        None,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(matches!(res_obj, Ok(Some(JavaValue::Object(Some(_))))), "Object return type from factory must return non-null object instance");
}

#[test]
fn test_phase58_scheduler_cooperative_yield_and_starvation_prevention() {
    let mut scheduler = Scheduler::new(1000);

    let dummy_frame1 = Frame::new(
        "UIThread".to_string(),
        "run".to_string(),
        "()V".to_string(),
        std::sync::Arc::new(Vec::new()),
        2,
        2,
        vec![],
        std::sync::Arc::new(std::collections::HashMap::new()),
    );
    let dummy_frame2 = Frame::new(
        "LoaderThread".to_string(),
        "run".to_string(),
        "()V".to_string(),
        std::sync::Arc::new(Vec::new()),
        2,
        2,
        vec![],
        std::sync::Arc::new(std::collections::HashMap::new()),
    );

    let _tid1 = scheduler.spawn("UIThread", dummy_frame1, None);
    let _tid2 = scheduler.spawn("LoaderThread", dummy_frame2, None);

    // Both threads are ready. UIThread yields:
    scheduler.threads[0].on_yield();

    // Scheduler must prioritize LoaderThread (index 1) which has 0 yields, preventing starvation
    let next_idx = scheduler.next_ready_thread_index();
    assert_eq!(next_idx, Some(1), "LoaderThread must be prioritized over yielded UIThread");

    // UIThread yields again (yield_count_in_frame = 2), and LoaderThread finishes
    scheduler.threads[0].on_yield();
    scheduler.threads[1].state = j2me_core::threads::green_thread::ThreadState::Terminated;

    // UIThread has yielded >= 2 times in this frame and no other ready threads exist -> frame ends
    let next_idx2 = scheduler.next_ready_thread_index();
    assert_eq!(next_idx2, None, "When all ready threads have yielded >= 2 times, frame turn ends cleanly");
}

#[test]
fn test_phase58_aggressive_deadlock_breaker_200k_instructions() {
    let mut heap = Heap::new();
    let mut scheduler = Scheduler::new(1000);
    scheduler.strict_mode = false;

    let dummy_frame1 = Frame::new(
        "Worker1".to_string(),
        "run".to_string(),
        "()V".to_string(),
        std::sync::Arc::new(Vec::new()),
        2,
        2,
        vec![],
        std::sync::Arc::new(std::collections::HashMap::new()),
    );
    let dummy_frame2 = Frame::new(
        "Worker2".to_string(),
        "run".to_string(),
        "()V".to_string(),
        std::sync::Arc::new(Vec::new()),
        2,
        2,
        vec![],
        std::sync::Arc::new(std::collections::HashMap::new()),
    );

    let tid1 = scheduler.spawn("Worker1", dummy_frame1, None);
    let _tid2 = scheduler.spawn("Worker2", dummy_frame2, None);

    let lock_obj = heap.alloc_instance("java/lang/Object");

    // Acquire lock and enter wait_monitor with no notify
    assert!(scheduler.try_acquire_monitor(tid1, lock_obj));
    assert!(scheduler.wait_monitor(tid1, lock_obj, Some(10_000)).is_ok());

    // Worker1 is in Waiting state
    assert!(matches!(scheduler.threads[0].state, j2me_core::threads::green_thread::ThreadState::Waiting { .. }));

    // Worker2 runs 250,000 instructions in the background
    scheduler.threads[1].instructions_executed += 250_000;

    // Virtual time advances by only 10ms (deadline is 10,000ms), but instruction threshold > 200k has elapsed!
    scheduler.tick_time(10);

    // Worker1 should be automatically woken up by instruction threshold Deadlock Breaker!
    assert!(
        matches!(scheduler.threads[0].state, j2me_core::threads::green_thread::ThreadState::Ready),
        "Waiting thread must be woken up after exceeding 200k instructions limit"
    );
}

#[test]
fn test_phase510_uncaught_athrow_auto_healing_and_region_clamping() {
    use j2me_core::vm::instruction::Instruction;
    use j2me_core::vm::interpreter::{Interpreter, StepResult};

    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();

    // 1. Verify Uncaught Athrow Auto-Healing across nested frames
    // Parent frame: descriptor "()I", caller pc 0
    let parent_frame = Frame::new(
        "com/test/Caller".to_string(),
        "callerMethod".to_string(),
        "()I".to_string(),
        Arc::new(vec![Instruction::Nop, Instruction::IReturn]),
        10,
        10,
        vec![],
        Arc::new(HashMap::new()),
    );
    let mut thread = GreenThread::new(ThreadId(1), "test-thread".to_string(), parent_frame, None);
    thread.strict_mode = false; // Explicitly exercise legacy non-strict auto-healing path

    // Child frame: descriptor "()I", throwing unhandled exception
    let child_frame = Frame::new(
        "com/test/Callee".to_string(),
        "failingMethod".to_string(),
        "()I".to_string(),
        Arc::new(vec![Instruction::AThrow]),
        10,
        10,
        vec![], // No catch block
        Arc::new(HashMap::new()),
    );
    thread.call_stack.push(child_frame);

    let exc_id = heap.alloc_instance("java/lang/RuntimeException");
    let res = Interpreter::handle_athrow(&mut thread, &mut heap, &mut cl, exc_id);

    // Verify it auto-heals: pops child frame, deposits default int (0) in parent frame, continues!
    assert!(matches!(res, StepResult::Continue));
    assert_eq!(thread.call_stack.len(), 1);
    let top = thread.call_stack.last_mut().unwrap();
    assert_eq!(top.pop().unwrap(), JavaValue::Int(0));

    // 2. Verify DirectGraphics safe bounds clamping without throwing
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Create Graphics object and wire DirectGraphics -> Graphics peer mapping
    let g_inst = heap.alloc_instance("javax/microedition/lcdui/Graphics");
    let dg_inst = heap.alloc_instance("com/nokia/mid/ui/DirectGraphics");
    context.graphics_contexts.insert(
        g_inst,
        j2me_stdlib::bridge::context::GraphicsContext {
            graphics: j2me_stdlib::midp::lcdui::graphics::Graphics::new(240, 320),
            target: GraphicsTarget::Display,
        },
    );
    context.dg_to_graphics.insert(dg_inst, g_inst);

    let pixels_arr = heap.alloc_array(ArrayData::Int(vec![0xFFFF0000u32 as i32; 10]));
    let dg_res = NativeBridge::dispatch(
        "com/nokia/mid/ui/DirectGraphics",
        "drawPixels",
        "([IZIIIIIIII)V",
        Some(dg_inst),
        &[
            JavaValue::Object(Some(pixels_arr)),
            JavaValue::Int(0),     // transparency
            JavaValue::Int(0),     // offset
            JavaValue::Int(100),   // scanlength > len (previously caused AIOOBE!)
            JavaValue::Int(0),     // x
            JavaValue::Int(0),     // y
            JavaValue::Int(100),   // width
            JavaValue::Int(100),   // height
            JavaValue::Int(0),     // manipulation
            JavaValue::Int(1),     // format
        ],
        &mut heap,
        &mut cl.clone(),
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(dg_res.is_ok(), "drawPixels must not throw exception on out-of-bound stride");
    assert_eq!(
        context.framebuffer[0] & 0x00FFFFFF,
        0x000000FF,
        "drawPixels through dg_to_graphics must rasterize red pixel into Display framebuffer"
    );

    let get_pixels_arr = heap.alloc_array(ArrayData::Int(vec![0; 5]));
    let get_res = NativeBridge::dispatch(
        "com/nokia/mid/ui/DirectGraphics",
        "getPixels",
        "([IIIIIII)V",
        Some(dg_inst),
        &[
            JavaValue::Object(Some(get_pixels_arr)),
            JavaValue::Int(0),
            JavaValue::Int(50),
            JavaValue::Int(0),
            JavaValue::Int(0),
            JavaValue::Int(50),
            JavaValue::Int(50),
            JavaValue::Int(1),
        ],
        &mut heap,
        &mut cl.clone(),
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(get_res.is_ok(), "getPixels must not throw exception on out-of-bound dimensions");
    if let Some(ObjectData::Array(ArrayData::Int(ref read_back))) = heap.get(get_pixels_arr) {
        assert_eq!(
            read_back[0] & 0x00FFFFFF,
            0x00FF0000,
            "getPixels must read back the drawn ARGB red pixel from the Display target"
        );
    } else {
        panic!("get_pixels_arr must remain an Int array");
    }

    // 3. Verify Konami MIDlet stubs
    let req_res = NativeBridge::dispatch(
        "javax/microedition/midlet/MIDlet",
        "platformRequest",
        "(Ljava/lang/String;)Z",
        None,
        &[JavaValue::Object(None)],
        &mut heap,
        &mut cl.clone(),
        &mut scheduler,
        &mut context,
        0,
    );
    assert_eq!(req_res.unwrap(), Some(JavaValue::Int(1)));
}

#[test]
fn test_cycle1_printstream_getclass_falls_through_to_object() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let ps_id = heap.alloc_instance("java/io/PrintStream");
    let res = NativeBridge::dispatch(
        "java/io/PrintStream",
        "getClass",
        "()Ljava/lang/Class;",
        Some(ps_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("PrintStream.getClass must not error");

    let cls_obj = res
        .expect("PrintStream.getClass must return Class object, not void")
        .as_object()
        .unwrap()
        .expect("Class object must be non-null");
    let cls_name = heap.get_string_utf8(
        heap.get_field(cls_obj, "name")
            .as_object()
            .unwrap()
            .unwrap(),
    );
    assert_eq!(cls_name.as_deref(), Some("java.io.PrintStream"));
}

#[test]
fn test_cycle2_random_subclass_and_integer_byte_short() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    cl.define_class(j2me_core::classfile::class_file::ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: j2me_core::classfile::constant_pool::ConstantPool {
            entries: vec![j2me_core::classfile::constant_pool::ConstantPoolEntry::Empty],
        },
        access_flags: 0x0001,
        this_class: "com/test/FastRandom".to_string(),
        super_class: Some("java/util/Random".to_string()),
        interfaces: vec![],
        fields: vec![],
        methods: vec![],
        attributes: vec![],
    });

    let rng = heap.alloc_instance("com/test/FastRandom");
    NativeBridge::dispatch(
        "com/test/FastRandom",
        "<init>",
        "(J)V",
        Some(rng),
        &[JavaValue::Long(12345)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let v_int = NativeBridge::dispatch(
        "com/test/FastRandom",
        "nextInt",
        "(I)I",
        Some(rng),
        &[JavaValue::Int(100)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .expect("Random subclass nextInt(I)I must return int")
    .as_int()
    .unwrap();
    assert!((0..100).contains(&v_int));

    let v_long = NativeBridge::dispatch(
        "com/test/FastRandom",
        "nextLong",
        "()J",
        Some(rng),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .expect("Random subclass nextLong()J must return long")
    .as_long()
    .unwrap();
    let _ = v_long;
    assert_eq!(context.unhandled_native_calls, 0);

    // Integer.byteValue / shortValue
    let int_obj = heap.alloc_instance("java/lang/Integer");
    heap.set_field(int_obj, "value", JavaValue::Int(300));
    let bv = NativeBridge::dispatch(
        "java/lang/Integer",
        "byteValue",
        "()B",
        Some(int_obj),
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
    assert_eq!(bv, 44);
    let sv = NativeBridge::dispatch(
        "java/lang/Integer",
        "shortValue",
        "()S",
        Some(int_obj),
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
    assert_eq!(sv, 300);
}

#[test]
fn test_cycle2_step_result_error_updates_vm_exception_telemetry() {
    use j2me_core::vm::instruction::Instruction;

    let mut emu = j2me_stdlib::emulator::J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;
    emu.set_whitebox_enabled(true);

    // PutField on an empty operand stack triggers StepResult::Error("Operand stack underflow")
    let broken_frame = Frame::new(
        "BrokenGame".to_string(),
        "run".to_string(),
        "()V".to_string(),
        Arc::new(vec![
            Instruction::PutField {
                class_name: "BrokenGame".to_string(),
                field_name: "score".to_string(),
                descriptor: "I".to_string(),
            },
            Instruction::Return,
        ]),
        1,
        2,
        Vec::new(),
        Arc::new(HashMap::new()),
    );
    emu.scheduler.spawn("BrokenThread", broken_frame, None);
    emu.tick(33.3);

    assert!(
        emu.context.exception_telemetry.vm_errors_count >= 1,
        "VM StepResult::Error must increment vm_errors_count"
    );
    assert!(
        emu.context.exception_telemetry.last_vm_error.is_some(),
        "VM StepResult::Error must populate last_vm_error"
    );
    assert!(
        emu.context.exception_telemetry.last_uncaught.is_some(),
        "VM StepResult::Error must populate last_uncaught telemetry"
    );
    let wb = emu.whitebox_snapshot();
    assert!(
        wb.recent_exceptions
            .iter()
            .any(|e| e.exception_class == "VMExecutionError"),
        "White-box snapshot must record VMExecutionError"
    );
}

#[test]
fn test_cycle3_midlet_notify_destroyed_halts_emulator_and_clears_ui_queue() {
    use j2me_core::vm::instruction::Instruction;

    let mut emu = j2me_stdlib::emulator::J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;

    let midlet = emu.heap.alloc_instance("javax/microedition/midlet/MIDlet");
    let canvas = emu.heap.alloc_instance("javax/microedition/lcdui/Canvas");
    emu.midlet_obj = Some(midlet);
    emu.context.current_displayable = Some(canvas);
    emu.context.ui_queue.post_call_serially(canvas);

    // Call MIDlet.notifyDestroyed(), followed by a PutField with empty stack that would error if execution continued.
    let frame = Frame::new(
        "TestMidlet".to_string(),
        "quit".to_string(),
        "()V".to_string(),
        Arc::new(vec![
            Instruction::ALoad(0),
            Instruction::InvokeVirtual {
                class_name: "javax/microedition/midlet/MIDlet".to_string(),
                method_name: "notifyDestroyed".to_string(),
                descriptor: "()V".to_string(),
            },
            Instruction::PutField {
                class_name: "TestMidlet".to_string(),
                field_name: "canvas".to_string(),
                descriptor: "Ljava/lang/Object;".to_string(),
            },
            Instruction::Return,
        ]),
        1,
        2,
        Vec::new(),
        Arc::new(HashMap::new()),
    );
    let tid = emu.scheduler.spawn("TestMidlet-quit", frame, None);
    let _ = tid;
    emu.scheduler.threads[0].call_stack[0].set_local(0, JavaValue::Object(Some(midlet)));

    emu.tick(16.67);

    assert!(!emu.is_running, "notifyDestroyed must halt emulator");
    assert!(emu.context.is_destroyed, "is_destroyed must be set");
    assert!(
        emu.context.ui_queue.is_empty(),
        "notifyDestroyed must clear pending UI queue"
    );
    assert_eq!(
        emu.context.exception_telemetry.vm_errors_count, 0,
        "No instructions must execute in the tick after notifyDestroyed"
    );

    let saved = emu.export_savestate();
    let mut restored = j2me_stdlib::emulator::J2meEmulator::new(240, 320, 44100);
    restored.import_savestate(&saved).unwrap();
    assert!(restored.context.is_destroyed);
    assert!(!restored.tick(16.67));
}

#[test]
fn test_cycle3_class_for_name_array_of_jar_class_and_platform_stubs() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    cl.define_class(j2me_core::classfile::class_file::ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: j2me_core::classfile::constant_pool::ConstantPool {
            entries: vec![j2me_core::classfile::constant_pool::ConstantPoolEntry::Empty],
        },
        access_flags: 0x0001,
        this_class: "TreeNode".to_string(),
        super_class: Some("java/lang/Object".to_string()),
        interfaces: vec![],
        fields: vec![],
        methods: vec![],
        attributes: vec![],
    });

    let arr_str = heap.alloc_string("[LTreeNode;");
    let cls_arr_obj = NativeBridge::dispatch(
        "java/lang/Class",
        "forName",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        None,
        &[JavaValue::Object(Some(arr_str))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Class.forName('[LTreeNode;') must resolve known app class array")
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();
    let got_name = NativeBridge::dispatch(
        "java/lang/Class",
        "getName",
        "()Ljava/lang/String;",
        Some(cls_arr_obj),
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
    assert_eq!(heap.get_string_utf8(got_name).as_deref(), Some("[LTreeNode;"));

    let bt_str = heap.alloc_string("javax.bluetooth.DiscoveryAgent");
    let bt_cls = NativeBridge::dispatch(
        "java/lang/Class",
        "forName",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        None,
        &[JavaValue::Object(Some(bt_str))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Class.forName('javax.bluetooth.DiscoveryAgent') must succeed");
    assert!(matches!(bt_cls, Some(JavaValue::Object(Some(_)))));

    let missing_arr = heap.alloc_string("[LNonExistentCustomClass;");
    let missing_res = NativeBridge::dispatch(
        "java/lang/Class",
        "forName",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        None,
        &[JavaValue::Object(Some(missing_arr))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(missing_res.is_err());
    assert!(missing_res
        .unwrap_err()
        .contains("ClassNotFoundException"));
}

#[test]
fn test_jsr135_system_properties_non_null() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    for (key, expected) in [
        ("supports.mixing", "true"),
        ("supports.audio.capture", "false"),
        ("supports.video.capture", "false"),
        ("supports.recording", "false"),
        ("audio.encodings", "encoding=pcm"),
        ("microedition.io.file.FileConnection.version", "1.0"),
    ] {
        let key_id = heap.alloc_string(key);
        let res = NativeBridge::dispatch(
            "java/lang/System",
            "getProperty",
            "(Ljava/lang/String;)Ljava/lang/String;",
            None,
            &[JavaValue::Object(Some(key_id))],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .expect("System.getProperty must succeed")
        .expect("System.getProperty must return a value");
        let val_id = res
            .as_object()
            .expect("must be object")
            .expect("JSR-135 property must not be null");
        assert_eq!(heap.get_string_utf8(val_id).as_deref(), Some(expected));
    }
}

#[test]
fn test_string_and_stringbuffer_utf16_surrogate_char_preserves_length() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Lone surrogate 0xD800 passed to String.valueOf(char) must yield length 1, not ""
    let val_res = NativeBridge::dispatch(
        "java/lang/String",
        "valueOf",
        "(C)Ljava/lang/String;",
        None,
        &[JavaValue::Int(0xD800)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("String.valueOf(C) must succeed")
    .expect("must return String");
    let sid = val_res.as_object().unwrap().unwrap();
    assert_eq!(
        heap.get_string_utf8(sid).unwrap().encode_utf16().count(),
        1,
        "String.valueOf(0xD800) must preserve 1 UTF-16 code unit"
    );

    // StringBuffer.append(char) on lone surrogate 0xD800 must also yield length 1
    let sb = heap.alloc_instance("java/lang/StringBuffer");
    NativeBridge::dispatch(
        "java/lang/StringBuffer",
        "<init>",
        "()V",
        Some(sb),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("StringBuffer.<init> must succeed");
    NativeBridge::dispatch(
        "java/lang/StringBuffer",
        "append",
        "(C)Ljava/lang/StringBuffer;",
        Some(sb),
        &[JavaValue::Int(0xD800)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("StringBuffer.append(C) must succeed");
    let to_str = NativeBridge::dispatch(
        "java/lang/StringBuffer",
        "toString",
        "()Ljava/lang/String;",
        Some(sb),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("StringBuffer.toString must succeed")
    .expect("must return String");
    let sb_sid = to_str.as_object().unwrap().unwrap();
    assert_eq!(
        heap.get_string_utf8(sb_sid).unwrap().encode_utf16().count(),
        1,
        "StringBuffer.append(0xD800) must preserve 1 UTF-16 code unit"
    );
}

#[test]
fn test_m3g_image2d_object3d_hierarchy_and_player_timebase() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    assert!(
        cl.is_instance_of("javax/microedition/m3g/Image2D", "javax/microedition/m3g/Object3D"),
        "Image2D must inherit from Object3D in BUILTIN_SUPERS"
    );

    let img2d = heap.alloc_instance("javax/microedition/m3g/Image2D");
    NativeBridge::dispatch(
        "javax/microedition/m3g/Image2D",
        "setUserID",
        "(I)V",
        Some(img2d),
        &[JavaValue::Int(77)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Image2D.setUserID must dispatch via Object3D");
    let uid = NativeBridge::dispatch(
        "javax/microedition/m3g/Image2D",
        "getUserID",
        "()I",
        Some(img2d),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Image2D.getUserID must dispatch via Object3D");
    assert_eq!(uid, Some(JavaValue::Int(77)));
    assert_eq!(context.unhandled_native_calls, 0);

    let cm = heap.alloc_instance("javax/microedition/m3g/CompositingMode");
    NativeBridge::dispatch(
        "javax/microedition/m3g/CompositingMode",
        "setAlphaWriteEnable",
        "(Z)V",
        Some(cm),
        &[JavaValue::Int(0)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("setAlphaWriteEnable must succeed");
    let aw = NativeBridge::dispatch(
        "javax/microedition/m3g/CompositingMode",
        "isAlphaWriteEnabled",
        "()Z",
        Some(cm),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("isAlphaWriteEnabled must succeed");
    assert_eq!(aw, Some(JavaValue::Int(0)));

    let player = heap.alloc_instance("javax/microedition/media/Player");
    let tb = heap.alloc_instance("javax/microedition/media/TimeBase");
    NativeBridge::dispatch(
        "javax/microedition/media/Player",
        "setTimeBase",
        "(Ljavax/microedition/media/TimeBase;)V",
        Some(player),
        &[JavaValue::Object(Some(tb))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Player.setTimeBase must succeed");
    let got_tb = NativeBridge::dispatch(
        "javax/microedition/media/Player",
        "getTimeBase",
        "()Ljavax/microedition/media/TimeBase;",
        Some(player),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Player.getTimeBase must succeed");
    assert_eq!(got_tb, Some(JavaValue::Object(Some(tb))));
    assert_eq!(context.unhandled_native_calls, 0);
}

#[test]
fn test_new_string_from_stringbuffer_and_audio_preload_flag() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 1. new String(StringBuffer) must copy the buffer's contents, not empty string
    let sb = heap.alloc_instance("java/lang/StringBuffer");
    NativeBridge::dispatch(
        "java/lang/StringBuffer",
        "<init>",
        "()V",
        Some(sb),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("StringBuffer.<init>");
    let part = heap.alloc_string("HelloJ2ME");
    NativeBridge::dispatch(
        "java/lang/StringBuffer",
        "append",
        "(Ljava/lang/String;)Ljava/lang/StringBuffer;",
        Some(sb),
        &[JavaValue::Object(Some(part))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("StringBuffer.append");
    let str_obj = heap.alloc_string("");
    NativeBridge::dispatch(
        "java/lang/String",
        "<init>",
        "(Ljava/lang/StringBuffer;)V",
        Some(str_obj),
        &[JavaValue::Object(Some(sb))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("String.<init>(StringBuffer)");
    assert_eq!(heap.get_string_utf8(str_obj).as_deref(), Some("HelloJ2ME"));

    // 2. Preloading a Nokia Sound without calling play() must NOT set audio_api_invoked
    let snd = heap.alloc_instance("com/nokia/mid/sound/Sound");
    NativeBridge::dispatch(
        "com/nokia/mid/sound/Sound",
        "<init>",
        "(IJ)V",
        Some(snd),
        &[JavaValue::Int(440), JavaValue::Long(200)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Sound.<init>");
    assert!(
        !context.audio_api_invoked,
        "Preloading Sound.<init> without play() must not mark audio_api_invoked"
    );
    NativeBridge::dispatch(
        "com/nokia/mid/sound/Sound",
        "play",
        "(I)V",
        Some(snd),
        &[JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Sound.play");
    assert!(
        context.audio_api_invoked,
        "Sound.play() must mark audio_api_invoked"
    );
}

#[test]
fn test_m3g_loader_returns_standalone_mesh_root_with_texture() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Build a minimal valid uncompressed M3G stream containing Texture2D (17),
    // Appearance (3), and Mesh (14) with no World (22).
    let mut payload = Vec::new();
    for (otype, uid) in [(17u8, 10i32), (3u8, 20i32), (14u8, 30i32)] {
        payload.push(otype);
        payload.extend_from_slice(&4u32.to_le_bytes());
        payload.extend_from_slice(&uid.to_le_bytes());
    }
    let mut stream = Vec::new();
    stream.extend_from_slice(b"\xabJSR184\xbb\r\n\x1a\n");
    let total_len = (13 + payload.len()) as u32;
    let uncomp_len = payload.len() as u32;
    stream.push(0u8); // uncompressed section
    stream.extend_from_slice(&total_len.to_le_bytes());
    stream.extend_from_slice(&uncomp_len.to_le_bytes());
    stream.extend_from_slice(&payload);
    stream.extend_from_slice(&0u32.to_le_bytes()); // checksum placeholder

    let byte_arr = heap.alloc_array(ArrayData::Byte(stream.into_iter().map(|b| b as i8).collect()));
    let loaded = NativeBridge::dispatch(
        "javax/microedition/m3g/Loader",
        "load",
        "([BI)[Ljavax/microedition/m3g/Object3D;",
        None,
        &[JavaValue::Object(Some(byte_arr)), JavaValue::Int(0)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Loader.load must succeed")
    .expect("Loader.load must return Object3D[]");
    let arr_id = loaded.as_object().unwrap().unwrap();
    let root_id = match heap.get(arr_id) {
        Some(ObjectData::Array(ArrayData::Reference(refs))) => refs[0].unwrap(),
        other => panic!("expected Reference array, got {:?}", other),
    };
    let root_cls = match heap.get(root_id) {
        Some(ObjectData::Instance(inst)) => inst.class_name.clone(),
        other => panic!("expected Instance, got {:?}", other),
    };
    assert_eq!(
        root_cls, "javax/microedition/m3g/Mesh",
        "Standalone Mesh .m3g must return Mesh root instead of synthesizing a World"
    );
    let ap_id = heap
        .get_field(root_id, "appearance")
        .as_object()
        .unwrap()
        .expect("Mesh must have linked Appearance");
    assert!(
        matches!(heap.get_field(ap_id, "texture0"), JavaValue::Object(Some(_))),
        "Appearance must link Texture2D parsed in the same M3G section"
    );
}

#[test]
fn test_wave_a_missing_platform_and_vendor_apis() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 1. PushRegistry.listConnections
    let conns = NativeBridge::dispatch(
        "javax/microedition/io/PushRegistry",
        "listConnections",
        "(Z)[Ljava/lang/String;",
        None,
        &[JavaValue::Int(0)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("PushRegistry.listConnections")
    .expect("array");
    assert!(matches!(conns, JavaValue::Object(Some(_))));

    // 2. Sound.getSupportedFormats
    let fmts = NativeBridge::dispatch(
        "com/nokia/mid/sound/Sound",
        "getSupportedFormats",
        "()[I",
        None,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Sound.getSupportedFormats")
    .expect("int[]");
    let fmt_id = fmts.as_object().unwrap().unwrap();
    match heap.get(fmt_id) {
        Some(ObjectData::Array(ArrayData::Int(v))) => assert!(v.contains(&1) && v.contains(&5)),
        other => panic!("expected int[], got {:?}", other),
    }

    // 3. Muglet.getURI non-null
    let mug = heap.alloc_instance("com/sprintpcs/util/Muglet");
    let uri = NativeBridge::dispatch(
        "com/sprintpcs/util/Muglet",
        "getURI",
        "()Ljava/lang/String;",
        Some(mug),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Muglet.getURI")
    .expect("String");
    assert_eq!(heap.get_string_utf8(uri.as_object().unwrap().unwrap()).as_deref(), Some(""));

    // 4. Siemens File open -> write -> read round-trip
    let sfile = heap.alloc_instance("com/siemens/mp/io/File");
    let fname = heap.alloc_string("save.dat");
    NativeBridge::dispatch(
        "com/siemens/mp/io/File",
        "open",
        "(Ljava/lang/String;)I",
        Some(sfile),
        &[JavaValue::Object(Some(fname))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("File.open");
    let wbuf = heap.alloc_array(ArrayData::Byte(vec![10, 20, 30, 40]));
    let written = NativeBridge::dispatch(
        "com/siemens/mp/io/File",
        "write",
        "(I[BII)I",
        Some(sfile),
        &[
            JavaValue::Int(1),
            JavaValue::Object(Some(wbuf)),
            JavaValue::Int(0),
            JavaValue::Int(4),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("File.write");
    assert_eq!(written, Some(JavaValue::Int(4)));
    let rbuf = heap.alloc_array(ArrayData::Byte(vec![0; 4]));
    let nread = NativeBridge::dispatch(
        "com/siemens/mp/io/File",
        "read",
        "(I[BII)I",
        Some(sfile),
        &[
            JavaValue::Int(1),
            JavaValue::Object(Some(rbuf)),
            JavaValue::Int(0),
            JavaValue::Int(4),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("File.read");
    assert_eq!(nread, Some(JavaValue::Int(4)));
    match heap.get(rbuf) {
        Some(ObjectData::Array(ArrayData::Byte(b))) => assert_eq!(b.as_slice(), &[10, 20, 30, 40]),
        other => panic!("expected byte[], got {:?}", other),
    }

    // 5. Location Criteria & DefaultHandler & RecordStore.setMode
    let crit = heap.alloc_instance("javax/microedition/location/Criteria");
    NativeBridge::dispatch(
        "javax/microedition/location/Criteria",
        "<init>",
        "()V",
        Some(crit),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Criteria.<init>");
    let dh = heap.alloc_instance("org/xml/sax/helpers/DefaultHandler");
    NativeBridge::dispatch(
        "org/xml/sax/helpers/DefaultHandler",
        "<init>",
        "()V",
        Some(dh),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("DefaultHandler.<init>");
    let rs = heap.alloc_instance("javax/microedition/rms/RecordStore");
    NativeBridge::dispatch(
        "javax/microedition/rms/RecordStore",
        "setMode",
        "(IZ)V",
        Some(rs),
        &[JavaValue::Int(1), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("RecordStore.setMode");

    assert_eq!(context.unhandled_native_calls, 0);
}

#[test]
fn test_canvas_repaint_and_service_repaints_ignored_when_not_current_displayable() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let list_id = heap.alloc_instance("javax/microedition/lcdui/List");
    let canvas_id = heap.alloc_instance("javax/microedition/lcdui/Canvas");
    context.current_displayable = Some(list_id);
    context.repaint_requested = false;

    NativeBridge::dispatch(
        "javax/microedition/lcdui/Canvas",
        "repaint",
        "()V",
        Some(canvas_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Canvas.repaint");
    assert!(
        !context.repaint_requested && context.ui_queue.is_empty(),
        "repaint() on non-visible Canvas must be ignored per MIDP 2.0 spec"
    );

    NativeBridge::dispatch(
        "javax/microedition/lcdui/Canvas",
        "serviceRepaints",
        "()V",
        Some(canvas_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Canvas.serviceRepaints");
    assert_eq!(
        context.paint_calls_count, 0,
        "serviceRepaints() on non-visible Canvas must not invoke paint()"
    );
}

#[test]
fn test_vector_and_hashtable_invoke_guest_overridden_equals() {
    use j2me_core::classfile::attributes::{AttributeInfo, CodeAttribute};
    use j2me_core::classfile::class_file::{ClassFile, FieldInfo, MethodInfo, ACC_PUBLIC};
    use j2me_core::classfile::constant_pool::{ConstantPool, ConstantPoolEntry};

    let mut emu = j2me_stdlib::J2meEmulator::new(240, 320, 44100);
    let cp = ConstantPool {
        entries: vec![
            ConstantPoolEntry::Empty,                                                // 0
            ConstantPoolEntry::Utf8("CustomCell".into()),                            // 1
            ConstantPoolEntry::Utf8("id".into()),                                    // 2
            ConstantPoolEntry::Utf8("I".into()),                                     // 3
            ConstantPoolEntry::NameAndType { name_index: 2, descriptor_index: 3 },   // 4
            ConstantPoolEntry::Class { name_index: 1 },                              // 5
            ConstantPoolEntry::FieldRef { class_index: 5, name_and_type_index: 4 },  // 6
        ],
    };
    let equals_code = vec![
        0x2B,             // 0: aload_1
        0xC1, 0x00, 0x05, // 1: instanceof #5
        0x9A, 0x00, 0x05, // 4: ifne +5 -> 9
        0x03,             // 7: iconst_0
        0xAC,             // 8: ireturn
        0x2A,             // 9: aload_0
        0xB4, 0x00, 0x06, // 10: getfield #6
        0x2B,             // 13: aload_1
        0xC0, 0x00, 0x05, // 14: checkcast #5
        0xB4, 0x00, 0x06, // 17: getfield #6
        0x9F, 0x00, 0x05, // 20: if_icmpeq +5 -> 25
        0x03,             // 23: iconst_0
        0xAC,             // 24: ireturn
        0x04,             // 25: iconst_1
        0xAC,             // 26: ireturn
    ];
    emu.class_loader.define_class(ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: cp,
        access_flags: ACC_PUBLIC,
        this_class: "CustomCell".into(),
        super_class: Some("java/lang/Object".into()),
        interfaces: vec![],
        fields: vec![FieldInfo {
            access_flags: ACC_PUBLIC,
            name: "id".into(),
            descriptor: "I".into(),
            attributes: vec![],
        }],
        methods: vec![MethodInfo {
            access_flags: ACC_PUBLIC,
            name: "equals".into(),
            descriptor: "(Ljava/lang/Object;)Z".into(),
            attributes: vec![AttributeInfo::Code(CodeAttribute {
                max_stack: 4,
                max_locals: 2,
                code: equals_code,
                exception_table: vec![],
                attributes: vec![],
            })],
        }],
        attributes: vec![],
    });

    let layout = emu.class_loader.get_instance_layout("CustomCell");
    let id_slot = emu
        .class_loader
        .resolve_field_slot("CustomCell", "id", "I")
        .unwrap();
    let cell_a1 = emu.heap.alloc_instance_with_layout("CustomCell", &layout);
    emu.heap.set_field_slot(cell_a1, id_slot, JavaValue::Int(42));
    let cell_a2 = emu.heap.alloc_instance_with_layout("CustomCell", &layout);
    emu.heap.set_field_slot(cell_a2, id_slot, JavaValue::Int(42));
    let cell_b = emu.heap.alloc_instance_with_layout("CustomCell", &layout);
    emu.heap.set_field_slot(cell_b, id_slot, JavaValue::Int(99));

    let vec_id = emu.heap.alloc_instance("java/util/Vector");
    NativeBridge::dispatch("java/util/Vector", "<init>", "()V", Some(vec_id), &[], &mut emu.heap, &mut emu.class_loader, &mut emu.scheduler, &mut emu.context, 0).unwrap();
    NativeBridge::dispatch("java/util/Vector", "addElement", "(Ljava/lang/Object;)V", Some(vec_id), &[JavaValue::Object(Some(cell_a1))], &mut emu.heap, &mut emu.class_loader, &mut emu.scheduler, &mut emu.context, 0).unwrap();

    let has_a2 = NativeBridge::dispatch("java/util/Vector", "contains", "(Ljava/lang/Object;)Z", Some(vec_id), &[JavaValue::Object(Some(cell_a2))], &mut emu.heap, &mut emu.class_loader, &mut emu.scheduler, &mut emu.context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(has_a2, 1, "Vector.contains must invoke guest equals(Object)");
    let has_b = NativeBridge::dispatch("java/util/Vector", "contains", "(Ljava/lang/Object;)Z", Some(vec_id), &[JavaValue::Object(Some(cell_b))], &mut emu.heap, &mut emu.class_loader, &mut emu.scheduler, &mut emu.context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(has_b, 0);

    let ht_id = emu.heap.alloc_instance("java/util/Hashtable");
    NativeBridge::dispatch("java/util/Hashtable", "<init>", "()V", Some(ht_id), &[], &mut emu.heap, &mut emu.class_loader, &mut emu.scheduler, &mut emu.context, 0).unwrap();
    let val_str = emu.heap.alloc_string("hit");
    NativeBridge::dispatch("java/util/Hashtable", "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", Some(ht_id), &[JavaValue::Object(Some(cell_a1)), JavaValue::Object(Some(val_str))], &mut emu.heap, &mut emu.class_loader, &mut emu.scheduler, &mut emu.context, 0).unwrap();
    let got = NativeBridge::dispatch("java/util/Hashtable", "get", "(Ljava/lang/Object;)Ljava/lang/Object;", Some(ht_id), &[JavaValue::Object(Some(cell_a2))], &mut emu.heap, &mut emu.class_loader, &mut emu.scheduler, &mut emu.context, 0).unwrap().unwrap().as_object().unwrap();
    assert_eq!(got.and_then(|id| emu.heap.get_string_utf8(id)).as_deref(), Some("hit"));
}

#[test]
fn test_string_buffer_capacity_and_calendar_get_timezone() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let sb_id = heap.alloc_instance("java/lang/StringBuffer");
    NativeBridge::dispatch("java/lang/StringBuffer", "<init>", "(I)V", Some(sb_id), &[JavaValue::Int(32)], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    let cap0 = NativeBridge::dispatch("java/lang/StringBuffer", "capacity", "()I", Some(sb_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(cap0, 32);

    NativeBridge::dispatch("java/lang/StringBuffer", "ensureCapacity", "(I)V", Some(sb_id), &[JavaValue::Int(80)], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    let cap1 = NativeBridge::dispatch("java/lang/StringBuffer", "capacity", "()I", Some(sb_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert!(cap1 >= 80);

    let cal_id = NativeBridge::dispatch("java/util/Calendar", "getInstance", "()Ljava/util/Calendar;", None, &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_object().unwrap().unwrap();
    let tz_id = NativeBridge::dispatch("java/util/Calendar", "getTimeZone", "()Ljava/util/TimeZone;", Some(cal_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_object().unwrap();
    assert!(tz_id.is_some(), "Calendar.getTimeZone must return a non-null TimeZone");
    assert_eq!(context.unhandled_native_calls, 0);
}

#[test]
fn test_string_last_index_of_with_from_index_and_substring() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let s_id = heap.alloc_string("a/b/c/d");
    let sub_id = heap.alloc_string("/");

    let p1 = NativeBridge::dispatch("java/lang/String", "lastIndexOf", "(II)I", Some(s_id), &[JavaValue::Int('/' as i32), JavaValue::Int(4)], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(p1, 3);
    let p2 = NativeBridge::dispatch("java/lang/String", "lastIndexOf", "(II)I", Some(s_id), &[JavaValue::Int('/' as i32), JavaValue::Int(-1)], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(p2, -1);
    let p3 = NativeBridge::dispatch("java/lang/String", "lastIndexOf", "(Ljava/lang/String;)I", Some(s_id), &[JavaValue::Object(Some(sub_id))], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(p3, 5);
    assert_eq!(context.unhandled_native_calls, 0);
}
