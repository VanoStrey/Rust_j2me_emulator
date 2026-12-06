use j2me_core::heap::object::{ArrayData, Heap, ObjectData};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;
use j2me_stdlib::bridge::context::VmContext;
use j2me_stdlib::bridge::native_bridge::NativeBridge;
use j2me_stdlib::m3d::{FogParams, Mat4, SoftwareRenderer3D, Vertex3D};

#[test]
fn test_m3g_triangle_strip_array_get_indices() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(5000);
    let mut ctx = VmContext::new(64, 64, 44100);

    let tsa = heap.alloc_instance("javax/microedition/m3g/TriangleStripArray");
    let strips = heap.alloc_array(ArrayData::Int(vec![4])); // 1 strip of 4 vertices -> 2 triangles = 6 indices
    NativeBridge::dispatch(
        "javax/microedition/m3g/TriangleStripArray",
        "<init>",
        "(I[I)V",
        Some(tsa),
        &[JavaValue::Int(10), JavaValue::Object(Some(strips))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .unwrap();

    let count = NativeBridge::dispatch(
        "javax/microedition/m3g/TriangleStripArray",
        "getIndexCount",
        "()I",
        Some(tsa),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(count, 6);

    let out_arr = heap.alloc_array(ArrayData::Int(vec![0; 6]));
    NativeBridge::dispatch(
        "javax/microedition/m3g/TriangleStripArray",
        "getIndices",
        "([I)V",
        Some(tsa),
        &[JavaValue::Object(Some(out_arr))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .unwrap();

    let indices = match heap.get(out_arr) {
        Some(ObjectData::Array(ArrayData::Int(v))) => v.clone(),
        _ => panic!("expected int array"),
    };
    // Strip [10, 11, 12, 13] -> tri0 (10,11,12), tri1 (12,11,13)
    assert_eq!(indices, vec![10, 11, 12, 12, 11, 13]);
}

#[test]
fn test_m3d_linear_fog_blends_distant_geometry() {
    let mut renderer = SoftwareRenderer3D::new(32, 32);
    let mut fb = vec![0u32; 32 * 32];

    // Bright red triangle at NDC z = 0.5 (depth = 0.75)
    let v0 = Vertex3D { pos: [-0.8, 0.8, 0.5], uv: [0.0, 0.0], color: 0xFF00_00FF }; // R=255, G=0, B=0
    let v1 = Vertex3D { pos: [-0.8, -0.8, 0.5], uv: [0.0, 1.0], color: 0xFF00_00FF };
    let v2 = Vertex3D { pos: [0.8, -0.8, 0.5], uv: [1.0, 1.0], color: 0xFF00_00FF };

    // Enable linear fog: blue fog (R=0, G=0, B=255), near=0.0, far=1.0
    renderer.fog = Some(FogParams {
        mode: 81, // Fog.LINEAR
        color: 0xFFFF_0000, // RGBA8888: R=0, G=0, B=255, A=255
        near: 0.0,
        far: 1.0,
        density: 1.0,
    });
    renderer.draw_triangle(&mut fb, &v0, &v1, &v2, &Mat4::identity(), None, false, false, 162, false);

    // Sample a painted pixel inside the triangle: should be blended purple (both R > 20 and B > 100)
    let center_px = fb[20 * 32 + 10];
    let r = center_px & 0xFF;
    let b = (center_px >> 16) & 0xFF;
    assert!(
        r > 20 && r < 180 && b > 100,
        "Linear fog must blend red triangle with blue fog, got r={r}, b={b} (px={center_px:#010x})"
    );
}

#[test]
fn test_mascot_capsule_v3_render_primitives_and_mtra_parser() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(5000);
    let mut ctx = VmContext::new(64, 64, 44100);

    // 1. Parse .mtra ActionTable header ("MT", ver=2, num_actions=3, frames=[16, 24, 32])
    let mtra: Vec<i8> = vec![
        b'M' as i8, b'T' as i8, 0, 2,
        3, 0, // num_actions = 3 (LE u16)
        16, 0, 24, 0, 32, 0, // frame counts
    ];
    let mtra_arr = heap.alloc_array(ArrayData::Byte(mtra));
    let act = heap.alloc_instance("com/mascotcapsule/micro3d/v3/ActionTable");
    NativeBridge::dispatch(
        "com/mascotcapsule/micro3d/v3/ActionTable",
        "<init>",
        "([B)V",
        Some(act),
        &[JavaValue::Object(Some(mtra_arr))],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .unwrap();
    let num_act = NativeBridge::dispatch(
        "com/mascotcapsule/micro3d/v3/ActionTable",
        "getNumActions",
        "()I",
        Some(act),
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .unwrap()
    .unwrap()
    .as_int()
    .unwrap();
    assert_eq!(num_act, 3);

    // 2. Render a real 3D triangle via MascotCapsule Graphics3D.renderPrimitives
    ctx.framebuffer.fill(0);
    let g3d = heap.alloc_instance("com/mascotcapsule/micro3d/v3/Graphics3D");
    let layout = heap.alloc_instance("com/mascotcapsule/micro3d/v3/FigureLayout");
    let eff = heap.alloc_instance("com/mascotcapsule/micro3d/v3/Effect3D");
    NativeBridge::dispatch("com/mascotcapsule/micro3d/v3/Graphics3D", "<init>", "()V", Some(g3d), &[], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    NativeBridge::dispatch("com/mascotcapsule/micro3d/v3/FigureLayout", "<init>", "()V", Some(layout), &[], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    NativeBridge::dispatch("com/mascotcapsule/micro3d/v3/Effect3D", "<init>", "()V", Some(eff), &[], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();

    // PRIMITVE_TRIANGLES (0x04000000) | 1 primitive
    let command = 0x0400_0001i32;
    let verts = heap.alloc_array(ArrayData::Int(vec![
        0, 200, 100,
        -200, -200, 100,
        200, -200, 100,
    ]));
    let colors = heap.alloc_array(ArrayData::Int(vec![0x00FF_0000])); // Red

    NativeBridge::dispatch(
        "com/mascotcapsule/micro3d/v3/Graphics3D",
        "renderPrimitives",
        "(Lcom/mascotcapsule/micro3d/v3/Texture;IILcom/mascotcapsule/micro3d/v3/FigureLayout;Lcom/mascotcapsule/micro3d/v3/Effect3D;II[I[I[I[I)V",
        Some(g3d),
        &[
            JavaValue::Object(None),
            JavaValue::Int(0),
            JavaValue::Int(0),
            JavaValue::Object(Some(layout)),
            JavaValue::Object(Some(eff)),
            JavaValue::Int(command),
            JavaValue::Int(1),
            JavaValue::Object(Some(verts)),
            JavaValue::Object(None),
            JavaValue::Object(None),
            JavaValue::Object(Some(colors)),
        ],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .unwrap();

    let drawn = ctx.framebuffer.iter().filter(|&&px| px != 0).count();
    assert!(
        drawn > 50,
        "MascotCapsule Graphics3D.renderPrimitives must rasterize visible triangle pixels, got {drawn}"
    );
}
