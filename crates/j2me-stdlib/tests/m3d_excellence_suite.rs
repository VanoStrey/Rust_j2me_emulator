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

#[test]
fn test_m3g_binary_loader_parses_geometry_and_renders_mesh() {
    use j2me_core::heap::object::{ArrayData, Heap, ObjectData};
    use j2me_core::heap::value::JavaValue;
    use j2me_core::threads::scheduler::Scheduler;
    use j2me_core::vm::class_loader::ClassLoader;
    use j2me_stdlib::bridge::context::VmContext;
    use j2me_stdlib::bridge::native_bridge::NativeBridge;

    // Build a minimal valid JSR-184 M3G 1.0 stream:
    // [1] HeaderObject (otype=0)
    // [2] VertexArray (otype=20, 3 vertices, i16x3, raw)
    // [3] VertexBuffer (otype=21, defaultColor=red, pos=2)
    // [4] TriangleStripArray (otype=11, enc=128 explicit u32, [0,1,2], strips=[3])
    // [5] CompositingMode (otype=6, depthTest=0, depthWrite=0, blending=68)
    // [6] PolygonMode (otype=8, CULL_NONE=162, SHADE_SMOOTH=165, WINDING_CCW=168)
    // [7] Material (otype=13, specular=0x00FF00)
    // [8] Appearance (otype=3, cm=5, pm=6, mat=7)
    // [9] Mesh (otype=14, translate(0, 0, -5), vb=3, sub0=(ib=4, ap=8))
    // [10] Group (otype=9, children=[9])
    fn push_obj(sec: &mut Vec<u8>, otype: u8, body: &[u8]) {
        sec.push(otype);
        sec.extend_from_slice(&(body.len() as u32).to_le_bytes());
        sec.extend_from_slice(body);
    }
    fn obj3d_header(uid: u32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&uid.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // animTrackCount
        b.extend_from_slice(&0u32.to_le_bytes()); // userParamCount
        b
    }

    let mut sec0 = Vec::new();
    push_obj(&mut sec0, 0, &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

    let mut sec1 = Vec::new();
    // [2] VertexArray
    let mut va = obj3d_header(0);
    va.extend_from_slice(&[2, 3, 0]); // compSize=2, compCount=3, enc=0
    va.extend_from_slice(&3u16.to_le_bytes()); // vcount=3
    for &c in &[0i16, 2, 0, -2, -2, 0, 2, -2, 0] {
        va.extend_from_slice(&c.to_le_bytes());
    }
    push_obj(&mut sec1, 20, &va);

    // [3] VertexBuffer
    let mut vb = obj3d_header(0);
    vb.extend_from_slice(&[255, 0, 0, 255]); // defaultColor RGBA = red
    vb.extend_from_slice(&2u32.to_le_bytes()); // positions = [2]
    for &f in &[0.0f32, 0.0, 0.0, 1.0] {
        vb.extend_from_slice(&f.to_le_bytes());
    }
    vb.extend_from_slice(&0u32.to_le_bytes()); // normals
    vb.extend_from_slice(&0u32.to_le_bytes()); // colors
    vb.extend_from_slice(&0u32.to_le_bytes()); // texCoordCount
    push_obj(&mut sec1, 21, &vb);

    // [4] TriangleStripArray
    let mut tsa = obj3d_header(0);
    tsa.push(128); // explicit u32
    tsa.extend_from_slice(&3u32.to_le_bytes());
    for i in 0u32..3 {
        tsa.extend_from_slice(&i.to_le_bytes());
    }
    tsa.extend_from_slice(&1u32.to_le_bytes());
    tsa.extend_from_slice(&3u32.to_le_bytes());
    push_obj(&mut sec1, 11, &tsa);

    // [5] CompositingMode (depthTest=false, depthWrite=false)
    let mut cm = obj3d_header(0);
    cm.extend_from_slice(&[0, 0, 1, 1, 68, 0]);
    cm.extend_from_slice(&0.0f32.to_le_bytes());
    cm.extend_from_slice(&0.0f32.to_le_bytes());
    push_obj(&mut sec1, 6, &cm);

    // [6] PolygonMode (CULL_NONE=162)
    let mut pm = obj3d_header(0);
    pm.extend_from_slice(&[162, 165, 168, 0, 0, 1]);
    push_obj(&mut sec1, 8, &pm);

    // [7] Material (specular = 0x00FF00)
    let mut mat = obj3d_header(0);
    mat.extend_from_slice(&[100, 100, 100]); // ambient
    mat.extend_from_slice(&[200, 200, 200, 255]); // diffuse
    mat.extend_from_slice(&[0, 0, 0]); // emissive
    mat.extend_from_slice(&[0, 255, 0]); // specular = 0x00FF00
    mat.extend_from_slice(&64.0f32.to_le_bytes());
    mat.push(0);
    push_obj(&mut sec1, 13, &mat);

    // [8] Appearance
    let mut ap = obj3d_header(0);
    ap.push(0); // layer
    ap.extend_from_slice(&5u32.to_le_bytes()); // cm
    ap.extend_from_slice(&0u32.to_le_bytes()); // fog
    ap.extend_from_slice(&6u32.to_le_bytes()); // pm
    ap.extend_from_slice(&7u32.to_le_bytes()); // mat
    ap.extend_from_slice(&0u32.to_le_bytes()); // texCount
    push_obj(&mut sec1, 3, &ap);

    // [9] Mesh with translation (0, 0, -5)
    let mut mesh = obj3d_header(42);
    mesh.push(1); // hasComponentTransform
    for &f in &[0.0f32, 0.0, -5.0, 1.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0] {
        mesh.extend_from_slice(&f.to_le_bytes());
    }
    mesh.push(0); // hasGeneralTransform
    mesh.extend_from_slice(&[1, 1, 255]); // enR, enP, alpha
    mesh.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // scope
    mesh.push(0); // hasAlignment
    mesh.extend_from_slice(&3u32.to_le_bytes()); // vb=[3]
    mesh.extend_from_slice(&1u32.to_le_bytes()); // submeshCount=1
    mesh.extend_from_slice(&4u32.to_le_bytes()); // ib=[4]
    mesh.extend_from_slice(&8u32.to_le_bytes()); // ap=[8]
    push_obj(&mut sec1, 14, &mesh);

    // [10] Group with child [9]
    let mut grp = obj3d_header(0);
    grp.extend_from_slice(&[0, 0]); // no comp/gen transform
    grp.extend_from_slice(&[1, 1, 255]);
    grp.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    grp.push(0);
    grp.extend_from_slice(&1u32.to_le_bytes()); // childCount=1
    grp.extend_from_slice(&9u32.to_le_bytes()); // child=[9]
    push_obj(&mut sec1, 9, &grp);

    let mut m3g = Vec::new();
    m3g.extend_from_slice(b"\xabJSR184\xbb\r\n\x1a\n");
    for sec in [&sec0, &sec1] {
        let total_len = (sec.len() + 13) as u32;
        m3g.push(0); // uncompressed
        m3g.extend_from_slice(&total_len.to_le_bytes());
        m3g.extend_from_slice(&(sec.len() as u32).to_le_bytes());
        m3g.extend_from_slice(sec);
        m3g.extend_from_slice(&0u32.to_le_bytes()); // checksum placeholder
    }

    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(1000);
    let mut ctx = VmContext::new(176, 220, 44100);

    let byte_arr = heap.alloc_array(ArrayData::Byte(m3g.into_iter().map(|b| b as i8).collect()));
    let loaded = NativeBridge::dispatch(
        "javax/microedition/m3g/Loader",
        "load",
        "([BI)[Ljavax/microedition/m3g/Object3D;",
        None,
        &[JavaValue::Object(Some(byte_arr)), JavaValue::Int(0)],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();

    let root_id = match heap.get(loaded) {
        Some(ObjectData::Array(ArrayData::Reference(v))) => v[0].unwrap(),
        other => panic!("expected Object3D[] from Loader.load, got {:?}", other),
    };

    // Render loaded Group through Graphics3D
    let g3d = NativeBridge::dispatch(
        "javax/microedition/m3g/Graphics3D",
        "getInstance",
        "()Ljavax/microedition/m3g/Graphics3D;",
        None,
        &[],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .unwrap()
    .unwrap()
    .as_object()
    .unwrap()
    .unwrap();

    ctx.framebuffer.fill(0);
    NativeBridge::dispatch(
        "javax/microedition/m3g/Graphics3D",
        "bindTarget",
        "(Ljava/lang/Object;)V",
        Some(g3d),
        &[JavaValue::Object(None)],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .unwrap();

    NativeBridge::dispatch(
        "javax/microedition/m3g/Graphics3D",
        "render",
        "(Ljavax/microedition/m3g/Node;Ljavax/microedition/m3g/Transform;)V",
        Some(g3d),
        &[JavaValue::Object(Some(root_id)), JavaValue::Object(None)],
        &mut heap,
        &mut cl,
        &mut sched,
        &mut ctx,
        0,
    )
    .unwrap();

    let drawn = ctx.framebuffer.iter().filter(|&&px| px != 0).count();
    assert!(
        drawn > 100,
        "M3G Loader.load + Graphics3D.render must rasterize loaded binary mesh triangles, got {drawn}"
    );
    // Verify depthWrite=false from CompositingMode left depth buffer untouched (all 1.0)
    assert!(
        ctx.renderer_3d.depth_buffer.iter().all(|&z| (z - 1.0).abs() < 1e-6),
        "CompositingMode depthWrite=false must not write into depth buffer"
    );
}

#[test]
fn test_m3g_world_retained_mode_camera_background_image_sprite3d_and_animate() {
    use j2me_core::heap::object::{ArrayData, Heap};
    use j2me_core::heap::value::JavaValue;
    use j2me_core::threads::scheduler::Scheduler;
    use j2me_core::vm::class_loader::ClassLoader;
    use j2me_stdlib::bridge::context::VmContext;
    use j2me_stdlib::bridge::native_bridge::NativeBridge;
    use j2me_stdlib::midp::lcdui::image::{make_rgba, Image};

    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(1000);
    let mut ctx = VmContext::new(128, 128, 44100);

    // 1. Create World + Camera (positioned at z=+5, projection kept separate from node transform!)
    let world = heap.alloc_instance("javax/microedition/m3g/World");
    let cam = heap.alloc_instance("javax/microedition/m3g/Camera");
    NativeBridge::dispatch("javax/microedition/m3g/Camera", "<init>", "()V", Some(cam), &[], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    NativeBridge::dispatch(
        "javax/microedition/m3g/Camera",
        "setPerspective",
        "(FFFF)V",
        Some(cam),
        &[JavaValue::Float(60.0), JavaValue::Float(1.0), JavaValue::Float(0.5), JavaValue::Float(100.0)],
        &mut heap, &mut cl, &mut sched, &mut ctx, 0,
    ).unwrap();
    NativeBridge::dispatch(
        "javax/microedition/m3g/Transformable",
        "setTranslation",
        "(FFF)V",
        Some(cam),
        &[JavaValue::Float(0.0), JavaValue::Float(0.0), JavaValue::Float(5.0)],
        &mut heap, &mut cl, &mut sched, &mut ctx, 0,
    ).unwrap();
    NativeBridge::dispatch("javax/microedition/m3g/Group", "addChild", "(Ljavax/microedition/m3g/Node;)V", Some(world), &[JavaValue::Object(Some(cam))], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    NativeBridge::dispatch("javax/microedition/m3g/World", "setActiveCamera", "(Ljavax/microedition/m3g/Camera;)V", Some(world), &[JavaValue::Object(Some(cam))], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();

    // 2. Background with blue Image2D
    let bg = heap.alloc_instance("javax/microedition/m3g/Background");
    NativeBridge::dispatch("javax/microedition/m3g/Background", "<init>", "()V", Some(bg), &[], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    let bg_lcdui = heap.alloc_instance("javax/microedition/lcdui/Image");
    ctx.images.insert(bg_lcdui, Image::new_immutable(4, 4, vec![make_rgba(10, 20, 200, 255); 16]));
    let bg_img2d = heap.alloc_instance("javax/microedition/m3g/Image2D");
    NativeBridge::dispatch("javax/microedition/m3g/Image2D", "<init>", "(ILjava/lang/Object;)V", Some(bg_img2d), &[JavaValue::Int(99), JavaValue::Object(Some(bg_lcdui))], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    NativeBridge::dispatch("javax/microedition/m3g/Background", "setImage", "(Ljavax/microedition/m3g/Image2D;)V", Some(bg), &[JavaValue::Object(Some(bg_img2d))], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    NativeBridge::dispatch("javax/microedition/m3g/World", "setBackground", "(Ljavax/microedition/m3g/Background;)V", Some(world), &[JavaValue::Object(Some(bg))], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();

    // 3. Sprite3D with green Image2D at origin (0, 0, 0), visible from Camera at z=+5
    let sp_lcdui = heap.alloc_instance("javax/microedition/lcdui/Image");
    ctx.images.insert(sp_lcdui, Image::new_immutable(16, 16, vec![make_rgba(0, 240, 0, 255); 256]));
    let sp_img2d = heap.alloc_instance("javax/microedition/m3g/Image2D");
    NativeBridge::dispatch("javax/microedition/m3g/Image2D", "<init>", "(ILjava/lang/Object;)V", Some(sp_img2d), &[JavaValue::Int(100), JavaValue::Object(Some(sp_lcdui))], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    let sprite = heap.alloc_instance("javax/microedition/m3g/Sprite3D");
    NativeBridge::dispatch(
        "javax/microedition/m3g/Sprite3D",
        "<init>",
        "(ZLjavax/microedition/m3g/Image2D;Ljavax/microedition/m3g/Appearance;)V",
        Some(sprite),
        &[JavaValue::Int(0), JavaValue::Object(Some(sp_img2d)), JavaValue::NULL],
        &mut heap, &mut cl, &mut sched, &mut ctx, 0,
    ).unwrap();
    NativeBridge::dispatch("javax/microedition/m3g/Group", "addChild", "(Ljavax/microedition/m3g/Node;)V", Some(world), &[JavaValue::Object(Some(sprite))], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();

    // 4. Render World (1-arg retained mode!)
    let g3d = NativeBridge::dispatch("javax/microedition/m3g/Graphics3D", "getInstance", "()Ljavax/microedition/m3g/Graphics3D;", None, &[], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap().unwrap().as_object().unwrap().unwrap();
    NativeBridge::dispatch("javax/microedition/m3g/Graphics3D", "bindTarget", "(Ljava/lang/Object;)V", Some(g3d), &[JavaValue::NULL], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    ctx.framebuffer.fill(0);
    NativeBridge::dispatch("javax/microedition/m3g/Graphics3D", "render", "(Ljavax/microedition/m3g/World;)V", Some(g3d), &[JavaValue::Object(Some(world))], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();

    let blue_bg = make_rgba(10, 20, 200, 255);
    let green_sp = make_rgba(0, 240, 0, 255);
    let bg_count = ctx.framebuffer.iter().filter(|&&px| px == blue_bg).count();
    let sp_count = ctx.framebuffer.iter().filter(|&&px| px == green_sp).count();
    assert!(bg_count > 10_000, "Background Image2D must fill viewport, got {bg_count}");
    assert!(sp_count >= 200, "Sprite3D must render at screen center, got {sp_count}");

    // 5. Animate sprite translation via KeyframeSequence + AnimationTrack + Object3D.animate(500)
    let ks = heap.alloc_instance("javax/microedition/m3g/KeyframeSequence");
    heap.set_field(ks, "componentCount", JavaValue::Int(3));
    heap.set_field(ks, "duration", JavaValue::Int(1000));
    heap.set_field(ks, "repeatMode", JavaValue::Int(192));
    let times = heap.alloc_array(ArrayData::Int(vec![0, 1000]));
    let vals = heap.alloc_array(ArrayData::Float(vec![0.0, 0.0, 0.0, 10.0, 0.0, 0.0]));
    heap.set_field(ks, "times", JavaValue::Object(Some(times)));
    heap.set_field(ks, "values", JavaValue::Object(Some(vals)));
    let track = heap.alloc_instance("javax/microedition/m3g/AnimationTrack");
    heap.set_field(track, "keyframeSequence", JavaValue::Object(Some(ks)));
    heap.set_field(track, "property", JavaValue::Int(274)); // TRANSLATION
    NativeBridge::dispatch("javax/microedition/m3g/Object3D", "addAnimationTrack", "(Ljavax/microedition/m3g/AnimationTrack;)V", Some(sprite), &[JavaValue::Object(Some(track))], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    NativeBridge::dispatch("javax/microedition/m3g/Object3D", "animate", "(I)I", Some(world), &[JavaValue::Int(500)], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();

    let tr = ctx.m3g_transforms.get(&sprite).copied().unwrap_or_default();
    assert!((tr.m[3] - 5.0).abs() < 1e-3, "animate(500) must interpolate sprite X translation to 5.0, got {}", tr.m[3]);
}

#[test]
fn test_m3g_texture2d_func_replace_ignores_black_vertex_color() {
    let mut renderer = SoftwareRenderer3D::new(32, 32);
    let mut fb = vec![0xFF00_0000u32; 32 * 32];
    let tex = j2me_stdlib::midp::lcdui::image::Image::new_immutable(
        2,
        2,
        vec![0xFF11_2233u32; 4],
    );
    let mvp = Mat4::identity();
    let v0 = Vertex3D { pos: [-1.0, -1.0, 0.0], uv: [0.0, 0.0], color: 0xFF00_0000 };
    let v1 = Vertex3D { pos: [1.0, -1.0, 0.0], uv: [1.0, 0.0], color: 0xFF00_0000 };
    let v2 = Vertex3D { pos: [0.0, 1.0, 0.0], uv: [0.5, 1.0], color: 0xFF00_0000 };

    // FUNC_MODULATE (227) multiplies black vertex color with texture -> stays black
    renderer.draw_triangle_ex(&mut fb, &v0, &v1, &v2, &mvp, Some(&tex), false, false, 162, 68, 0.0, 241, 241, 227);
    assert_eq!(fb[16 * 32 + 16] & 0x00FF_FFFF, 0);

    // FUNC_REPLACE (228) replaces vertex color with texture color -> renders texture pixels
    renderer.draw_triangle_ex(&mut fb, &v0, &v1, &v2, &mvp, Some(&tex), false, false, 162, 68, 0.0, 241, 241, 228);
    assert_ne!(fb[16 * 32 + 16] & 0x00FF_FFFF, 0, "FUNC_REPLACE must render texture color even when vertex defaultColor is black");
}

#[test]
fn test_m3g_clear_default_black_background_clears_previous_frame() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut sched = Scheduler::new(5000);
    let mut ctx = VmContext::new(16, 16, 44100);
    ctx.framebuffer.fill(0xFFAA_BBCC);

    let g3d = heap.alloc_instance("javax/microedition/m3g/Graphics3D");
    let bg = heap.alloc_instance("javax/microedition/m3g/Background");
    NativeBridge::dispatch("javax/microedition/m3g/Background", "<init>", "()V", Some(bg), &[], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    NativeBridge::dispatch("javax/microedition/m3g/Graphics3D", "clear", "(Ljavax/microedition/m3g/Background;)V", Some(g3d), &[JavaValue::Object(Some(bg))], &mut heap, &mut cl, &mut sched, &mut ctx, 0).unwrap();
    assert_eq!(ctx.framebuffer[0], 0xFF00_0000, "clear(new Background()) must clear stale frame pixels to black");
}
