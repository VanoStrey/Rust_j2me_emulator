use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;
use j2me_stdlib::bridge::context::VmContext;
use j2me_stdlib::bridge::native_bridge::NativeBridge;

#[allow(clippy::too_many_arguments)]
fn call(
    cls: &str,
    method: &str,
    desc: &str,
    receiver: Option<ObjectId>,
    args: &[JavaValue],
    heap: &mut Heap,
    cl: &mut ClassLoader,
    sched: &mut Scheduler,
    ctx: &mut VmContext,
) -> Option<JavaValue> {
    NativeBridge::dispatch(cls, method, desc, receiver, args, heap, cl, sched, ctx, 0)
        .unwrap_or_else(|e| panic!("NativeBridge::dispatch({cls}.{method}{desc}) failed: {e}"))
}

#[test]
fn test_weak_reference_and_output_stream_writer_and_custom_item() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(5000);
    let mut ctx = VmContext::new(240, 320, 44100);

    // 1. java/lang/ref/WeakReference
    let target = heap.alloc_string("payload");
    let wr = heap.alloc_instance("java/lang/ref/WeakReference");
    call(
        "java/lang/ref/WeakReference",
        "<init>",
        "(Ljava/lang/Object;)V",
        Some(wr),
        &[JavaValue::Object(Some(target))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let got = call(
        "java/lang/ref/WeakReference",
        "get",
        "()Ljava/lang/Object;",
        Some(wr),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap();
    assert_eq!(got, JavaValue::Object(Some(target)));

    call(
        "java/lang/ref/WeakReference",
        "clear",
        "()V",
        Some(wr),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let after_clear = call(
        "java/lang/ref/WeakReference",
        "get",
        "()Ljava/lang/Object;",
        Some(wr),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap();
    assert_eq!(after_clear, JavaValue::Object(None));

    // 2. java/io/OutputStreamWriter
    let baos = heap.alloc_instance("java/io/ByteArrayOutputStream");
    call(
        "java/io/ByteArrayOutputStream",
        "<init>",
        "()V",
        Some(baos),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let osw = heap.alloc_instance("java/io/OutputStreamWriter");
    call(
        "java/io/OutputStreamWriter",
        "<init>",
        "(Ljava/io/OutputStream;)V",
        Some(osw),
        &[JavaValue::Object(Some(baos))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let s = heap.alloc_string("Hello");
    call(
        "java/io/OutputStreamWriter",
        "write",
        "(Ljava/lang/String;)V",
        Some(osw),
        &[JavaValue::Object(Some(s))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    call(
        "java/io/OutputStreamWriter",
        "flush",
        "()V",
        Some(osw),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let bytes_val = call(
        "java/io/ByteArrayOutputStream",
        "toByteArray",
        "()[B",
        Some(baos),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap();
    let arr_id = bytes_val.as_object().unwrap().unwrap();
    let written: Vec<u8> = match heap.get(arr_id) {
        Some(ObjectData::Array(ArrayData::Byte(b))) => b.iter().map(|&x| x as u8).collect(),
        _ => panic!("expected byte array"),
    };
    assert_eq!(written, b"Hello");

    // 3. javax/microedition/lcdui/CustomItem
    let label = heap.alloc_string("Custom");
    let ci = heap.alloc_instance("javax/microedition/lcdui/CustomItem");
    call(
        "javax/microedition/lcdui/CustomItem",
        "<init>",
        "(Ljava/lang/String;)V",
        Some(ci),
        &[JavaValue::Object(Some(label))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let min_w = call(
        "javax/microedition/lcdui/CustomItem",
        "getMinContentWidth",
        "()I",
        Some(ci),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_int()
    .unwrap();
    assert!(min_w > 0);
    assert!(
        ctx.unhandled_natives.is_empty(),
        "None of WeakReference/OutputStreamWriter/CustomItem should fall through to unhandled_natives: {:?}",
        ctx.unhandled_natives
    );
}

#[test]
fn test_m3g_skinned_mesh_animation_controller_and_track() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(5000);
    let mut ctx = VmContext::new(240, 320, 44100);

    // AnimationController
    let ac = heap.alloc_instance("javax/microedition/m3g/AnimationController");
    call(
        "javax/microedition/m3g/AnimationController",
        "<init>",
        "()V",
        Some(ac),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    call(
        "javax/microedition/m3g/AnimationController",
        "setSpeed",
        "(FI)V",
        Some(ac),
        &[JavaValue::Float(2.0), JavaValue::Int(10)],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    call(
        "javax/microedition/m3g/AnimationController",
        "setPosition",
        "(FI)V",
        Some(ac),
        &[JavaValue::Float(5.0), JavaValue::Int(10)],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let pos = call(
        "javax/microedition/m3g/AnimationController",
        "getPosition",
        "(I)F",
        Some(ac),
        &[JavaValue::Int(20)],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_float()
    .unwrap();
    assert!((pos - 25.0).abs() < 1e-4, "Expected 5.0 + 2.0*(20-10) = 25.0, got {pos}");

    // AnimationTrack
    let ks = heap.alloc_instance("javax/microedition/m3g/KeyframeSequence");
    let at = heap.alloc_instance("javax/microedition/m3g/AnimationTrack");
    call(
        "javax/microedition/m3g/AnimationTrack",
        "<init>",
        "(Ljavax/microedition/m3g/KeyframeSequence;I)V",
        Some(at),
        &[JavaValue::Object(Some(ks)), JavaValue::Int(270)],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    call(
        "javax/microedition/m3g/AnimationTrack",
        "setController",
        "(Ljavax/microedition/m3g/AnimationController;)V",
        Some(at),
        &[JavaValue::Object(Some(ac))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let got_ac = call(
        "javax/microedition/m3g/AnimationTrack",
        "getController",
        "()Ljavax/microedition/m3g/AnimationController;",
        Some(at),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap();
    assert_eq!(got_ac, JavaValue::Object(Some(ac)));
    let prop = call(
        "javax/microedition/m3g/AnimationTrack",
        "getTargetProperty",
        "()I",
        Some(at),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(prop, 270);

    // SkinnedMesh
    let vb = heap.alloc_instance("javax/microedition/m3g/VertexBuffer");
    let ib = heap.alloc_instance("javax/microedition/m3g/TriangleStripArray");
    let app = heap.alloc_instance("javax/microedition/m3g/Appearance");
    let skel = heap.alloc_instance("javax/microedition/m3g/Group");
    let sm = heap.alloc_instance("javax/microedition/m3g/SkinnedMesh");
    call(
        "javax/microedition/m3g/SkinnedMesh",
        "<init>",
        "(Ljavax/microedition/m3g/VertexBuffer;Ljavax/microedition/m3g/IndexBuffer;Ljavax/microedition/m3g/Appearance;Ljavax/microedition/m3g/Group;)V",
        Some(sm),
        &[
            JavaValue::Object(Some(vb)),
            JavaValue::Object(Some(ib)),
            JavaValue::Object(Some(app)),
            JavaValue::Object(Some(skel)),
        ],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let got_skel = call(
        "javax/microedition/m3g/SkinnedMesh",
        "getSkeleton",
        "()Ljavax/microedition/m3g/Group;",
        Some(sm),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap();
    assert_eq!(got_skel, JavaValue::Object(Some(skel)));
    assert!(
        ctx.unhandled_natives.is_empty(),
        "M3G classes must not hit unhandled_natives: {:?}",
        ctx.unhandled_natives
    );
}

#[test]
fn test_mascot_capsule_v3_classes_and_rendering() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(5000);
    let mut ctx = VmContext::new(64, 64, 44100);

    let g3d = heap.alloc_instance("com/mascotcapsule/micro3d/v3/Graphics3D");
    let fig = heap.alloc_instance("com/mascotcapsule/micro3d/v3/Figure");
    let act = heap.alloc_instance("com/mascotcapsule/micro3d/v3/ActionTable");
    let layout = heap.alloc_instance("com/mascotcapsule/micro3d/v3/FigureLayout");
    let eff = heap.alloc_instance("com/mascotcapsule/micro3d/v3/Effect3D");
    let tex = heap.alloc_instance("com/mascotcapsule/micro3d/v3/Texture");
    let light = heap.alloc_instance("com/mascotcapsule/micro3d/v3/Light");

    call("com/mascotcapsule/micro3d/v3/Graphics3D", "<init>", "()V", Some(g3d), &[], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/Figure", "<init>", "([B)V", Some(fig), &[JavaValue::Object(None)], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/ActionTable", "<init>", "([B)V", Some(act), &[JavaValue::Object(None)], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/FigureLayout", "<init>", "()V", Some(layout), &[], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/Effect3D", "<init>", "()V", Some(eff), &[], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/Texture", "<init>", "([BZ)V", Some(tex), &[JavaValue::Object(None), JavaValue::Int(1)], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/Light", "<init>", "()V", Some(light), &[], &mut heap, &mut cl, &mut sched, &mut ctx);

    call("com/mascotcapsule/micro3d/v3/Figure", "setPattern", "(I)V", Some(fig), &[JavaValue::Int(2)], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/Figure", "setTexture", "(Lcom/mascotcapsule/micro3d/v3/Texture;)V", Some(fig), &[JavaValue::Object(Some(tex))], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/FigureLayout", "setCenter", "(II)V", Some(layout), &[JavaValue::Int(32), JavaValue::Int(32)], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/Effect3D", "setLight", "(Lcom/mascotcapsule/micro3d/v3/Light;)V", Some(eff), &[JavaValue::Object(Some(light))], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/Light", "setAmbientIntensity", "(I)V", Some(light), &[JavaValue::Int(2048)], &mut heap, &mut cl, &mut sched, &mut ctx);

    let gfx = heap.alloc_instance("javax/microedition/lcdui/Graphics");
    call("com/mascotcapsule/micro3d/v3/Graphics3D", "bind", "(Ljavax/microedition/lcdui/Graphics;)V", Some(g3d), &[JavaValue::Object(Some(gfx))], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/Graphics3D", "flush", "()V", Some(g3d), &[], &mut heap, &mut cl, &mut sched, &mut ctx);
    call("com/mascotcapsule/micro3d/v3/Graphics3D", "release", "(Ljavax/microedition/lcdui/Graphics;)V", Some(g3d), &[JavaValue::Object(Some(gfx))], &mut heap, &mut cl, &mut sched, &mut ctx);

    assert!(
        ctx.unhandled_natives.is_empty(),
        "MascotCapsule v3 classes must not hit unhandled_natives: {:?}",
        ctx.unhandled_natives
    );
}

#[test]
fn test_jsr75_file_system_registry_and_file_connection_crud() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(5000);
    let mut ctx = VmContext::new(240, 320, 44100);

    // 1. FileSystemRegistry.listRoots()
    let roots_enum = call(
        "javax/microedition/io/file/FileSystemRegistry",
        "listRoots",
        "()Ljava/util/Enumeration;",
        None,
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();
    let has_more = call(
        "java/util/Enumerator",
        "hasMoreElements",
        "()Z",
        Some(roots_enum),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(has_more, 1);

    // 2. Connector.open("file:///root1/save.dat") -> FileConnection CRUD
    let url = heap.alloc_string("file:///root1/save.dat");
    let fc = call(
        "javax/microedition/io/Connector",
        "open",
        "(Ljava/lang/String;)Ljavax/microedition/io/Connection;",
        None,
        &[JavaValue::Object(Some(url))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();
    let fc_cls = match heap.get(fc) {
        Some(ObjectData::Instance(inst)) => Some(inst.class_name.as_str()),
        _ => None,
    };
    assert_eq!(fc_cls, Some("javax/microedition/io/file/FileConnection"));

    let exists_before = call(
        "javax/microedition/io/file/FileConnection",
        "exists",
        "()Z",
        Some(fc),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(exists_before, 0);

    call(
        "javax/microedition/io/file/FileConnection",
        "create",
        "()V",
        Some(fc),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let exists_after = call(
        "javax/microedition/io/file/FileConnection",
        "exists",
        "()Z",
        Some(fc),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(exists_after, 1);

    // Write bytes via openOutputStream and flush
    let os = call(
        "javax/microedition/io/file/FileConnection",
        "openOutputStream",
        "()Ljava/io/OutputStream;",
        Some(fc),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();
    let payload = heap.alloc_array(ArrayData::Byte(vec![0x4A, 0x32, 0x4D, 0x45])); // "J2ME"
    call(
        "java/io/ByteArrayOutputStream",
        "write",
        "([B)V",
        Some(os),
        &[JavaValue::Object(Some(payload))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    call(
        "java/io/ByteArrayOutputStream",
        "close",
        "()V",
        Some(os),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );

    let fsize = call(
        "javax/microedition/io/file/FileConnection",
        "fileSize",
        "()J",
        Some(fc),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_long()
    .unwrap();
    assert_eq!(fsize, 4);

    // Read back via openInputStream
    let is = call(
        "javax/microedition/io/file/FileConnection",
        "openInputStream",
        "()Ljava/io/InputStream;",
        Some(fc),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();
    let b0 = call(
        "java/io/ByteArrayInputStream",
        "read",
        "()I",
        Some(is),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(b0, 0x4A);

    // Delete file
    call(
        "javax/microedition/io/file/FileConnection",
        "delete",
        "()V",
        Some(fc),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    );
    let exists_del = call(
        "javax/microedition/io/file/FileConnection",
        "exists",
        "()Z",
        Some(fc),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
    )
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(exists_del, 0);

    assert!(
        ctx.unhandled_natives.is_empty(),
        "JSR-75 must not hit unhandled_natives: {:?}",
        ctx.unhandled_natives
    );
}
