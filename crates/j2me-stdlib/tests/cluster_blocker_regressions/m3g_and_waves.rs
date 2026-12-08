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
fn test_phase491_m3g_array_return_contract() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let str_id = heap.alloc_string("/model.m3g");

    // Call Loader.load(Ljava/lang/String;)[Ljavax/microedition/m3g/Object3D;
    let res = NativeBridge::dispatch(
        "javax/microedition/m3g/Loader",
        "load",
        "(Ljava/lang/String;)[Ljavax/microedition/m3g/Object3D;",
        None,
        &[JavaValue::Object(Some(str_id))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .expect("Loader.load must succeed")
    .expect("Must return array");

    let arr_id = res
        .as_object()
        .unwrap()
        .expect("Array reference must not be null");
    if let Some(ObjectData::Array(ArrayData::Reference(elements))) = heap.get(arr_id) {
        assert!(
            !elements.is_empty(),
            "M3G Loader.load must return non-empty array of roots"
        );
        let root_id = elements[0].expect("Element 0 of roots array must not be null");
        if let Some(ObjectData::Instance(inst)) = heap.get(root_id) {
            assert_eq!(
                inst.class_name, "javax/microedition/m3g/World",
                "Root 0 must be a World instance"
            );
            assert!(cl.is_instance_of(&inst.class_name, "javax/microedition/m3g/World"));
            assert!(cl.is_instance_of(&inst.class_name, "javax/microedition/m3g/Group"));
            assert!(cl.is_instance_of(&inst.class_name, "javax/microedition/m3g/Node"));
            assert!(cl.is_instance_of(&inst.class_name, "javax/microedition/m3g/Transformable"));
            assert!(cl.is_instance_of(&inst.class_name, "javax/microedition/m3g/Object3D"));
        } else {
            panic!("Root 0 must be an instance");
        }
    } else {
        panic!("Expected ArrayData::Reference for M3G Loader.load");
    }
}

#[test]
fn test_m3g_world_add_and_get_child() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let world_id = heap.alloc_instance("javax/microedition/m3g/World");
    let node_id = heap.alloc_instance("javax/microedition/m3g/Node");

    // Add child
    NativeBridge::dispatch(
        "javax/microedition/m3g/World",
        "addChild",
        "(Ljavax/microedition/m3g/Node;)V",
        Some(world_id),
        &[JavaValue::Object(Some(node_id))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Check getChildCount() == 1
    let count = NativeBridge::dispatch(
        "javax/microedition/m3g/World",
        "getChildCount",
        "()I",
        Some(world_id),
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
    assert_eq!(count, 1);

    // Check getChild(0) == node_id
    let child = NativeBridge::dispatch(
        "javax/microedition/m3g/World",
        "getChild",
        "(I)Ljavax/microedition/m3g/Node;",
        Some(world_id),
        &[JavaValue::Int(0)],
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
    assert_eq!(child, node_id);

    // Fallback on empty World
    let empty_world = heap.alloc_instance("javax/microedition/m3g/World");
    let fallback_child = NativeBridge::dispatch(
        "javax/microedition/m3g/World",
        "getChild",
        "(I)Ljavax/microedition/m3g/Node;",
        Some(empty_world),
        &[JavaValue::Int(0)],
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
    assert!(fallback_child.is_some(), "Fallback child must not be null");
}

#[test]
fn test_cycle2_m3g_mesh_submesh_arrays_and_graphics3d_properties() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let props = NativeBridge::dispatch(
        "javax/microedition/m3g/Graphics3D",
        "getProperties",
        "()Ljava/util/Hashtable;",
        None,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .expect("Graphics3D.getProperties must return Hashtable");
    let props_id = props.as_object().unwrap().expect("Hashtable non-null");
    let key_lights = heap.alloc_string("maxLights");
    let lights_val = NativeBridge::dispatch(
        "java/util/Hashtable",
        "get",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        Some(props_id),
        &[JavaValue::Object(Some(key_lights))],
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
    .expect("maxLights entry must exist");
    assert_eq!(heap.get_field(lights_val, "value").as_int().unwrap(), 8);

    // Multi-submesh Mesh with IndexBuffer[] and Appearance[]
    let vb = heap.alloc_instance("javax/microedition/m3g/VertexBuffer");
    let ib0 = heap.alloc_instance("javax/microedition/m3g/TriangleStripArray");
    let ib1 = heap.alloc_instance("javax/microedition/m3g/TriangleStripArray");
    let ap0 = heap.alloc_instance("javax/microedition/m3g/Appearance");
    let ap1 = heap.alloc_instance("javax/microedition/m3g/Appearance");
    let ap2 = heap.alloc_instance("javax/microedition/m3g/Appearance");
    let ib_arr = heap.alloc_array(ArrayData::Reference(vec![Some(ib0), Some(ib1)]));
    let ap_arr = heap.alloc_array(ArrayData::Reference(vec![Some(ap0), Some(ap1)]));

    let mesh = heap.alloc_instance("javax/microedition/m3g/Mesh");
    NativeBridge::dispatch(
        "javax/microedition/m3g/Mesh",
        "<init>",
        "(Ljavax/microedition/m3g/VertexBuffer;[Ljavax/microedition/m3g/IndexBuffer;[Ljavax/microedition/m3g/Appearance;)V",
        Some(mesh),
        &[
            JavaValue::Object(Some(vb)),
            JavaValue::Object(Some(ib_arr)),
            JavaValue::Object(Some(ap_arr)),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let submeshes = NativeBridge::dispatch(
        "javax/microedition/m3g/Mesh",
        "getSubmeshCount",
        "()I",
        Some(mesh),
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
    assert_eq!(submeshes, 2);

    let got_ap0 = NativeBridge::dispatch(
        "javax/microedition/m3g/Mesh",
        "getAppearance",
        "(I)Ljavax/microedition/m3g/Appearance;",
        Some(mesh),
        &[JavaValue::Int(0)],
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
    assert_eq!(got_ap0, ap0, "getAppearance(0) must return element 0, not Appearance[]");

    NativeBridge::dispatch(
        "javax/microedition/m3g/Mesh",
        "setAppearance",
        "(ILjavax/microedition/m3g/Appearance;)V",
        Some(mesh),
        &[JavaValue::Int(1), JavaValue::Object(Some(ap2))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let got_ap1 = NativeBridge::dispatch(
        "javax/microedition/m3g/Mesh",
        "getAppearance",
        "(I)Ljavax/microedition/m3g/Appearance;",
        Some(mesh),
        &[JavaValue::Int(1)],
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
    assert_eq!(got_ap1, ap2);
}

#[test]
fn test_cycle4_j2ss_savestate_preserves_timers_and_prevents_reschedule_collision() {
    let mut emu = j2me_stdlib::J2meEmulator::new(240, 320, 44100);
    let timer_id = emu.heap.alloc_instance("java/util/Timer");

    // Export savestate before allocating and scheduling the task (like a Go-Explore frontier cell).
    let snap = emu.export_savestate();

    // Branch A allocates a TimerTask and schedules it.
    let task_id_before = emu.heap.alloc_instance("java/util/TimerTask");
    emu.context
        .timers
        .schedule(timer_id, task_id_before, 100, Some(50), false, 0)
        .expect("initial schedule must succeed");
    assert_eq!(emu.context.timers.active_tasks_count(), 1);

    // Roll back to the pre-schedule frontier cell.
    emu.import_savestate(&snap).expect("import_savestate must succeed");
    assert_eq!(
        emu.context.timers.active_tasks_count(),
        0,
        "Restoring J2SS must roll back TimerManager state so future branches don't collide on ObjectId"
    );

    // Branch B allocates the same ObjectId for a new TimerTask and schedules it.
    let task_id_branch_b = emu.heap.alloc_instance("java/util/TimerTask");
    assert_eq!(task_id_branch_b, task_id_before);
    emu.context
        .timers
        .schedule(timer_id, task_id_branch_b, 100, Some(50), false, 0)
        .expect("re-scheduling after J2SS rollback must not throw IllegalStateException");
    assert_eq!(emu.context.timers.active_tasks_count(), 1);

    // Also verify active timers are preserved across save/restore when saved *after* scheduling.
    let snap_with_timer = emu.export_savestate();
    emu.context.timers.cancel_timer(timer_id);
    assert_eq!(emu.context.timers.active_tasks_count(), 0);
    emu.import_savestate(&snap_with_timer)
        .expect("import_savestate with active timer must succeed");
    assert_eq!(emu.context.timers.active_tasks_count(), 1);
}

#[test]
fn test_wave2_hashtable_subclass_m3g_references_and_timezone() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 1. Hashtable subclass dispatch
    cl.define_class(j2me_core::classfile::class_file::ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: j2me_core::classfile::constant_pool::ConstantPool {
            entries: vec![j2me_core::classfile::constant_pool::ConstantPoolEntry::Empty],
        },
        access_flags: 0x0001,
        this_class: "pkg/MyHashtable".to_string(),
        super_class: Some("java/util/Hashtable".to_string()),
        interfaces: vec![],
        fields: vec![],
        methods: vec![],
        attributes: vec![],
    });
    let ht = heap.alloc_instance("pkg/MyHashtable");
    NativeBridge::dispatch(
        "pkg/MyHashtable",
        "<init>",
        "()V",
        Some(ht),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let k = heap.alloc_string("k1");
    let v = heap.alloc_string("v1");
    NativeBridge::dispatch(
        "pkg/MyHashtable",
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        Some(ht),
        &[JavaValue::Object(Some(k)), JavaValue::Object(Some(v))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let got = NativeBridge::dispatch(
        "pkg/MyHashtable",
        "get",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        Some(ht),
        &[JavaValue::Object(Some(k))],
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
    assert_eq!(got, Some(v));

    // 2. TimeZone.getTimeZone
    let tz_name = heap.alloc_string("GMT");
    let tz = NativeBridge::dispatch(
        "java/util/TimeZone",
        "getTimeZone",
        "(Ljava/lang/String;)Ljava/util/TimeZone;",
        None,
        &[JavaValue::Object(Some(tz_name))],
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
    let tz_id = NativeBridge::dispatch(
        "java/util/TimeZone",
        "getID",
        "()Ljava/lang/String;",
        Some(tz),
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
    assert_eq!(heap.get_string_utf8(tz_id).as_deref(), Some("GMT"));

    // 3. M3G World.getReferences & duplicate
    let world = heap.alloc_instance("javax/microedition/m3g/World");
    let mesh = heap.alloc_instance("javax/microedition/m3g/Mesh");
    context.m3g_children.insert(world, vec![mesh]);
    let refs_arr = heap.alloc_array(ArrayData::Reference(vec![None; 4]));
    let ref_cnt = NativeBridge::dispatch(
        "javax/microedition/m3g/World",
        "getReferences",
        "([Ljavax/microedition/m3g/Object3D;)I",
        Some(world),
        &[JavaValue::Object(Some(refs_arr))],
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
    assert_eq!(ref_cnt, 1);
    let dup = NativeBridge::dispatch(
        "javax/microedition/m3g/World",
        "duplicate",
        "()Ljavax/microedition/m3g/Object3D;",
        Some(world),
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
    assert!(dup.is_some());
    assert_eq!(context.unhandled_native_calls, 0);
}

#[test]
fn test_wave3_character_digit_midlet_resumerequest_and_gamecanvas_paint() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 1. Character.digit / isLowerCase / isUpperCase / forDigit
    let d_hex = NativeBridge::dispatch(
        "java/lang/Character",
        "digit",
        "(CI)I",
        None,
        &[JavaValue::Int('f' as i32), JavaValue::Int(16)],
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
    assert_eq!(d_hex, 15);

    let is_low = NativeBridge::dispatch(
        "java/lang/Character",
        "isLowerCase",
        "(C)Z",
        None,
        &[JavaValue::Int('a' as i32)],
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
    assert_eq!(is_low, 1);

    // 2. MIDlet.resumeRequest
    cl.define_class(j2me_core::classfile::class_file::ClassFile {
        magic: 0xCAFEBABE,
        minor_version: 0,
        major_version: 47,
        constant_pool: j2me_core::classfile::constant_pool::ConstantPool {
            entries: vec![j2me_core::classfile::constant_pool::ConstantPoolEntry::Empty],
        },
        access_flags: 0x0001,
        this_class: "gfa/MainMIDlet".to_string(),
        super_class: Some("javax/microedition/midlet/MIDlet".to_string()),
        interfaces: vec![],
        fields: vec![],
        methods: vec![],
        attributes: vec![],
    });
    let mid = heap.alloc_instance("gfa/MainMIDlet");
    NativeBridge::dispatch(
        "gfa/MainMIDlet",
        "resumeRequest",
        "()V",
        Some(mid),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // 3. GameCanvas.paint(Graphics)
    let gc_obj = heap.alloc_instance("javax/microedition/lcdui/game/GameCanvas");
    context
        .game_canvas_buffers
        .insert(gc_obj, vec![0xFF11_2233; 240 * 320]);
    let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
    context.graphics_contexts.insert(
        g_id,
        j2me_stdlib::bridge::context::GraphicsContext {
            graphics: j2me_stdlib::midp::lcdui::graphics::Graphics::new(240, 320),
            target: j2me_stdlib::bridge::context::GraphicsTarget::Display,
        },
    );
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/GameCanvas",
        "paint",
        "(Ljavax/microedition/lcdui/Graphics;)V",
        Some(gc_obj),
        &[JavaValue::Object(Some(g_id))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    assert_eq!(context.framebuffer[0], 0xFF11_2233);
    assert_eq!(context.unhandled_native_calls, 0);
}

#[test]
fn test_wave8_thread_getname_choicegroup_flags_background_crop_and_stubs() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 1. Thread.getName
    let th_id = heap.alloc_instance("java/lang/Thread");
    let res = NativeBridge::dispatch(
        "java/lang/Thread",
        "getName",
        "()Ljava/lang/String;",
        Some(th_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let name_id = res.unwrap().as_object().unwrap().unwrap();
    assert_eq!(heap.get_string_utf8(name_id).as_deref(), Some("Thread"));

    // 2. ChoiceGroup.getSelectedFlags
    let cg_id = heap.alloc_instance("javax/microedition/lcdui/ChoiceGroup");
    let s1 = heap.alloc_string("A");
    let s2 = heap.alloc_string("B");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/ChoiceGroup",
        "<init>",
        "(Ljava/lang/String;I)V",
        Some(cg_id),
        &[JavaValue::Object(Some(s1)), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    NativeBridge::dispatch(
        "javax/microedition/lcdui/ChoiceGroup",
        "append",
        "(Ljava/lang/String;Ljavax/microedition/lcdui/Image;)I",
        Some(cg_id),
        &[JavaValue::Object(Some(s1)), JavaValue::NULL],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    NativeBridge::dispatch(
        "javax/microedition/lcdui/ChoiceGroup",
        "append",
        "(Ljava/lang/String;Ljavax/microedition/lcdui/Image;)I",
        Some(cg_id),
        &[JavaValue::Object(Some(s2)), JavaValue::NULL],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    NativeBridge::dispatch(
        "javax/microedition/lcdui/ChoiceGroup",
        "setSelectedIndex",
        "(IZ)V",
        Some(cg_id),
        &[JavaValue::Int(1), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let flags_arr = heap.alloc_array(j2me_core::heap::object::ArrayData::Byte(vec![0, 0]));
    let cnt = NativeBridge::dispatch(
        "javax/microedition/lcdui/ChoiceGroup",
        "getSelectedFlags",
        "([Z)I",
        Some(cg_id),
        &[JavaValue::Object(Some(flags_arr))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    assert_eq!(cnt, Some(JavaValue::Int(1)));

    // 3. Background.setCrop + getCropX/Y/Width/Height
    let bg_id = heap.alloc_instance("javax/microedition/m3g/Background");
    NativeBridge::dispatch(
        "javax/microedition/m3g/Background",
        "setCrop",
        "(IIII)V",
        Some(bg_id),
        &[
            JavaValue::Int(10),
            JavaValue::Int(20),
            JavaValue::Int(100),
            JavaValue::Int(200),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    assert_eq!(
        NativeBridge::dispatch(
            "javax/microedition/m3g/Background",
            "getCropWidth",
            "()I",
            Some(bg_id),
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap(),
        Some(JavaValue::Int(100))
    );

    // 4. Display.setCurrentItem, MessageConnection.setMessageListener, Orientation, AudioClip, Muglet
    let disp_id = heap.alloc_instance("javax/microedition/lcdui/Display");
    let item_id = heap.alloc_instance("javax/microedition/lcdui/StringItem");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/Display",
        "setCurrentItem",
        "(Ljavax/microedition/lcdui/Item;)V",
        Some(disp_id),
        &[JavaValue::Object(Some(item_id))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let mc_id = heap.alloc_instance("javax/wireless/messaging/MessageConnection");
    NativeBridge::dispatch(
        "javax/wireless/messaging/MessageConnection",
        "setMessageListener",
        "(Ljavax/wireless/messaging/MessageListener;)V",
        Some(mc_id),
        &[JavaValue::NULL],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    NativeBridge::dispatch(
        "com/nokia/mid/ui/orientation/Orientation",
        "setAppOrientation",
        "(I)V",
        None,
        &[JavaValue::Int(0)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    assert_eq!(
        NativeBridge::dispatch(
            "com/samsung/util/AudioClip",
            "isSupported",
            "()Z",
            None,
            &[],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap(),
        Some(JavaValue::Int(1))
    );
    assert!(NativeBridge::dispatch(
        "com/sprintpcs/util/Muglet",
        "getMuglet",
        "()Lcom/sprintpcs/util/Muglet;",
        None,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .is_some());
    assert_eq!(context.unhandled_native_calls, 0);
}

#[test]
fn test_m3g_loader_parses_sections_and_find_returns_typed_objects() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Build a minimal valid M3G file with Header (0) + Light(12, userID=2) + Mesh(14, userID=18)
    let mut payload = Vec::new();
    // Object 0: Header (type=0, len=4, payload=[1, 0, 0, 0])
    payload.push(0);
    payload.extend_from_slice(&4u32.to_le_bytes());
    payload.extend_from_slice(&[1, 0, 0, 0]);
    // Object 1: Light (type=12, len=4, userID=2)
    payload.push(12);
    payload.extend_from_slice(&4u32.to_le_bytes());
    payload.extend_from_slice(&2i32.to_le_bytes());
    // Object 2: Mesh (type=14, len=4, userID=18)
    payload.push(14);
    payload.extend_from_slice(&4u32.to_le_bytes());
    payload.extend_from_slice(&18i32.to_le_bytes());

    let total_len = (13 + payload.len()) as u32;
    let uncomp_len = payload.len() as u32;
    let mut m3g = b"\xabJSR184\xbb\r\n\x1a\n".to_vec();
    m3g.push(0); // compression = 0 (uncompressed)
    m3g.extend_from_slice(&total_len.to_le_bytes());
    m3g.extend_from_slice(&uncomp_len.to_le_bytes());
    m3g.extend_from_slice(&payload);
    m3g.extend_from_slice(&0u32.to_le_bytes()); // checksum

    let byte_arr = heap.alloc_array(j2me_core::heap::object::ArrayData::Byte(
        m3g.into_iter().map(|b| b as i8).collect(),
    ));
    let res = NativeBridge::dispatch(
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
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();

    let world_id = match heap.get(res) {
        Some(j2me_core::heap::object::ObjectData::Array(
            j2me_core::heap::object::ArrayData::Reference(v),
        )) => v[0].unwrap(),
        _ => panic!("Expected Object3D[]"),
    };

    let light_id = NativeBridge::dispatch(
        "javax/microedition/m3g/World",
        "find",
        "(I)Ljavax/microedition/m3g/Object3D;",
        Some(world_id),
        &[JavaValue::Int(2)],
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

    match heap.get(light_id) {
        Some(j2me_core::heap::object::ObjectData::Instance(inst)) => {
            assert_eq!(inst.class_name, "javax/microedition/m3g/Light");
        }
        other => panic!("Expected Light instance, got {:?}", other),
    }

    let mesh_id = NativeBridge::dispatch(
        "javax/microedition/m3g/World",
        "find",
        "(I)Ljavax/microedition/m3g/Object3D;",
        Some(world_id),
        &[JavaValue::Int(18)],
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

    let ap_id = NativeBridge::dispatch(
        "javax/microedition/m3g/Mesh",
        "getAppearance",
        "(I)Ljavax/microedition/m3g/Appearance;",
        Some(mesh_id),
        &[JavaValue::Int(0)],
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

    let mat_val = NativeBridge::dispatch(
        "javax/microedition/m3g/Appearance",
        "getMaterial",
        "()Ljavax/microedition/m3g/Material;",
        Some(ap_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();
    assert!(matches!(mat_val, JavaValue::Object(Some(_))));
}

#[test]
fn test_m3g_loader_wires_texture2d_get_image() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Build minimal uncompressed .m3g stream:
    // obj 1 (idx 1): Header (otype=0)
    // obj 2 (idx 2): Image2D (otype=10, format=100 RGBA, 32x32)
    // obj 3 (idx 3): Texture2D (otype=17, image=obj 2)
    // obj 4 (idx 4): Appearance (otype=3)
    // obj 5 (idx 5): Mesh (otype=14)
    let mut section_payload = Vec::new();
    let push_obj = |buf: &mut Vec<u8>, otype: u8, body: &[u8]| {
        buf.push(otype);
        buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
        buf.extend_from_slice(body);
    };
    push_obj(&mut section_payload, 0, &[2, 0]); // Header

    // Image2D: userID(4) + animTracks(4=0) + userParams(4=0) + format(1=100) + isMutable(1=0) + width(4=32) + height(4=32)
    let mut img_body = Vec::new();
    img_body.extend_from_slice(&1u32.to_le_bytes());
    img_body.extend_from_slice(&0u32.to_le_bytes());
    img_body.extend_from_slice(&0u32.to_le_bytes());
    img_body.push(100); // RGBA
    img_body.push(0);
    img_body.extend_from_slice(&32u32.to_le_bytes());
    img_body.extend_from_slice(&32u32.to_le_bytes());
    push_obj(&mut section_payload, 10, &img_body);

    // Texture2D: userID(4) + animTracks(4=0) + userParams(4=0) + hasComp(1=0) + hasGen(1=0) + imageObjIdx(4=2)
    let mut tex_body = Vec::new();
    tex_body.extend_from_slice(&2u32.to_le_bytes());
    tex_body.extend_from_slice(&0u32.to_le_bytes());
    tex_body.extend_from_slice(&0u32.to_le_bytes());
    tex_body.push(0);
    tex_body.push(0);
    tex_body.extend_from_slice(&2u32.to_le_bytes()); // references object #2 (Image2D)
    push_obj(&mut section_payload, 17, &tex_body);

    push_obj(&mut section_payload, 3, &3u32.to_le_bytes()); // Appearance
    push_obj(&mut section_payload, 14, &4u32.to_le_bytes()); // Mesh

    let mut m3g = Vec::new();
    m3g.extend_from_slice(b"\xabJSR184\xbb\r\n\x1a\n");
    let total_len = (13 + section_payload.len()) as u32;
    let uncomp_len = section_payload.len() as u32;
    m3g.push(0); // uncompressed section
    m3g.extend_from_slice(&total_len.to_le_bytes());
    m3g.extend_from_slice(&uncomp_len.to_le_bytes());
    m3g.extend_from_slice(&section_payload);
    m3g.extend_from_slice(&0u32.to_le_bytes()); // checksum

    let m3g_arr = heap.alloc_array(ArrayData::Byte(m3g.into_iter().map(|b| b as i8).collect()));
    let loaded = NativeBridge::dispatch(
        "javax/microedition/m3g/Loader",
        "load",
        "([BI)[Ljavax/microedition/m3g/Object3D;",
        None,
        &[JavaValue::Object(Some(m3g_arr)), JavaValue::Int(0)],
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

    let root_id = match heap.get(loaded) {
        Some(ObjectData::Array(ArrayData::Reference(refs))) => refs[0].unwrap(),
        other => panic!("Expected Object3D[], got {:?}", other),
    };
    let ap_id = NativeBridge::dispatch(
        "javax/microedition/m3g/Mesh",
        "getAppearance",
        "(I)Ljavax/microedition/m3g/Appearance;",
        Some(root_id),
        &[JavaValue::Int(0)],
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
    let tex_id = NativeBridge::dispatch(
        "javax/microedition/m3g/Appearance",
        "getTexture",
        "(I)Ljavax/microedition/m3g/Texture2D;",
        Some(ap_id),
        &[JavaValue::Int(0)],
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
    let img_id = NativeBridge::dispatch(
        "javax/microedition/m3g/Texture2D",
        "getImage",
        "()Ljavax/microedition/m3g/Image2D;",
        Some(tex_id),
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
    .expect("Texture2D.getImage() must not return null for Loader.load models");
    let fmt = NativeBridge::dispatch(
        "javax/microedition/m3g/Image2D",
        "getFormat",
        "()I",
        Some(img_id),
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
    assert_eq!(fmt, 100);

    let pm_val = NativeBridge::dispatch(
        "javax/microedition/m3g/Appearance",
        "getPolygonMode",
        "()Ljavax/microedition/m3g/PolygonMode;",
        Some(ap_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();
    assert!(
        matches!(pm_val, JavaValue::Object(Some(_))),
        "Appearance.getPolygonMode() must not return null on Loader.load models"
    );

    let cm_val = NativeBridge::dispatch(
        "javax/microedition/m3g/Appearance",
        "getCompositingMode",
        "()Ljavax/microedition/m3g/CompositingMode;",
        Some(ap_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();
    assert!(
        matches!(cm_val, JavaValue::Object(Some(_))),
        "Appearance.getCompositingMode() must not return null on Loader.load models"
    );
}

#[test]
fn test_m3g_loader_multi_root_graph_and_transformable_get_scale() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Build a full JSR-184 stream:
    // #1 Header (otype=0)
    // #2 Material (otype=13) - unreferenced root #0
    // #3 Group (otype=9)     - child of World #4
    // #4 World (otype=22)    - unreferenced root #1, child #3
    let mut section = Vec::new();
    let push_obj = |buf: &mut Vec<u8>, otype: u8, body: &[u8]| {
        buf.push(otype);
        buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
        buf.extend_from_slice(body);
    };
    let push_obj3d_hdr = |buf: &mut Vec<u8>, uid: u32| {
        buf.extend_from_slice(&uid.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // animTracks
        buf.extend_from_slice(&0u32.to_le_bytes()); // userParams
    };

    push_obj(&mut section, 0, &[2, 0]);

    let mut mat_body = Vec::new();
    push_obj3d_hdr(&mut mat_body, 1);
    mat_body.extend_from_slice(&[0u8; 17]);
    push_obj(&mut section, 13, &mat_body);

    let mut grp_body = Vec::new();
    push_obj3d_hdr(&mut grp_body, 2);
    grp_body.extend_from_slice(&[0, 0, 1, 1, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0]); // Transformable+Node
    grp_body.extend_from_slice(&0u32.to_le_bytes()); // 0 children
    push_obj(&mut section, 9, &grp_body);

    let mut world_body = Vec::new();
    push_obj3d_hdr(&mut world_body, 3);
    world_body.extend_from_slice(&[0, 0, 1, 1, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0]); // Transformable+Node
    world_body.extend_from_slice(&1u32.to_le_bytes()); // 1 child
    world_body.extend_from_slice(&3u32.to_le_bytes()); // child #3 (Group)
    world_body.extend_from_slice(&0u32.to_le_bytes()); // activeCamera
    world_body.extend_from_slice(&0u32.to_le_bytes()); // background
    push_obj(&mut section, 22, &world_body);

    let mut m3g = Vec::new();
    m3g.extend_from_slice(b"\xabJSR184\xbb\r\n\x1a\n");
    let total_len = (13 + section.len()) as u32;
    m3g.push(0);
    m3g.extend_from_slice(&total_len.to_le_bytes());
    m3g.extend_from_slice(&(section.len() as u32).to_le_bytes());
    m3g.extend_from_slice(&section);
    m3g.extend_from_slice(&0u32.to_le_bytes());

    let m3g_arr = heap.alloc_array(ArrayData::Byte(m3g.into_iter().map(|b| b as i8).collect()));
    let loaded = NativeBridge::dispatch(
        "javax/microedition/m3g/Loader",
        "load",
        "([BI)[Ljavax/microedition/m3g/Object3D;",
        None,
        &[JavaValue::Object(Some(m3g_arr)), JavaValue::Int(0)],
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

    let world_id = match heap.get(loaded) {
        Some(ObjectData::Array(ArrayData::Reference(refs))) => {
            assert_eq!(refs.len(), 2, "Expected [Material, World] unreferenced roots");
            refs[1].unwrap()
        }
        other => panic!("Expected Object3D[], got {:?}", other),
    };
    let child = NativeBridge::dispatch(
        "javax/microedition/m3g/World",
        "getChild",
        "(I)Ljavax/microedition/m3g/Node;",
        Some(world_id),
        &[JavaValue::Int(0)],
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
    assert_eq!(
        heap.get(child).unwrap().as_instance().unwrap().class_name,
        "javax/microedition/m3g/Group"
    );

    // Transformable.setScale / getScale roundtrip
    NativeBridge::dispatch(
        "javax/microedition/m3g/Group",
        "setScale",
        "(FFF)V",
        Some(child),
        &[JavaValue::Float(2.0), JavaValue::Float(3.0), JavaValue::Float(4.0)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let s_arr = heap.alloc_array(ArrayData::Float(vec![0.0; 3]));
    NativeBridge::dispatch(
        "javax/microedition/m3g/Group",
        "getScale",
        "([F)V",
        Some(child),
        &[JavaValue::Object(Some(s_arr))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    match heap.get(s_arr) {
        Some(ObjectData::Array(ArrayData::Float(v))) => {
            assert!((v[0] - 2.0).abs() < 1e-4 && (v[1] - 3.0).abs() < 1e-4 && (v[2] - 4.0).abs() < 1e-4);
        }
        other => panic!("Expected float[], got {:?}", other),
    }
    assert_eq!(context.unhandled_native_calls, 0);
}

#[test]
fn test_m3g_loader_png_returns_image2d_and_find_traverses_skinned_mesh_skeleton() {
    use j2me_stdlib::midp::lcdui::image::Image;
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 1. Valid 2x2 PNG passed to Loader.load(byte[], int) must return [Image2D]
    let png_bytes = Image::encode_png(&[0xFF112233; 4], 2, 2);
    let signed_bytes: Vec<i8> = png_bytes.into_iter().map(|b| b as i8).collect();
    let arr_id = heap.alloc_array(ArrayData::Byte(signed_bytes));
    let loaded = NativeBridge::dispatch(
        "javax/microedition/m3g/Loader",
        "load",
        "([BI)[Ljavax/microedition/m3g/Object3D;",
        None,
        &[JavaValue::Object(Some(arr_id)), JavaValue::Int(0)],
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
    let elem0 = match heap.get(loaded) {
        Some(ObjectData::Array(ArrayData::Reference(v))) => v[0].unwrap(),
        other => panic!("Expected Object3D[], got {:?}", other),
    };
    assert_eq!(
        heap.get(elem0).unwrap().as_instance().unwrap().class_name,
        "javax/microedition/m3g/Image2D"
    );
    let w = NativeBridge::dispatch("javax/microedition/m3g/Image2D", "getWidth", "()I", Some(elem0), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(w, 2);

    // 2. Object3D.find(userID) must traverse SkinnedMesh.skeleton
    let mesh = heap.alloc_instance("javax/microedition/m3g/SkinnedMesh");
    let skel = heap.alloc_instance("javax/microedition/m3g/Group");
    let bone = heap.alloc_instance("javax/microedition/m3g/Group");
    heap.set_field(bone, "userID", JavaValue::Int(5));
    heap.set_field(mesh, "skeleton", JavaValue::Object(Some(skel)));
    context.m3g_children.insert(skel, vec![bone]);

    let found = NativeBridge::dispatch(
        "javax/microedition/m3g/SkinnedMesh",
        "find",
        "(I)Ljavax/microedition/m3g/Object3D;",
        Some(mesh),
        &[JavaValue::Int(5)],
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
    assert_eq!(found, Some(bone), "Object3D.find must traverse SkinnedMesh.skeleton");
}
