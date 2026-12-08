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
fn test_cluster3_sprite_and_layer_contracts() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Create an Image in context
    let img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
    let test_img = Image::new_mutable_with_color(64, 48, 0xFF0000FF);
    context.images.insert(img_id, test_img);

    // Create Sprite with Image and frame size 16x16
    let sprite_id = heap.alloc_instance("javax/microedition/lcdui/game/Sprite");
    let _ = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "<init>",
        "(Ljavax/microedition/lcdui/Image;II)V",
        Some(sprite_id),
        &[
            JavaValue::Object(Some(img_id)),
            JavaValue::Int(16),
            JavaValue::Int(16),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Verify getWidth and getHeight are strictly positive
    let w = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "getWidth",
        "()I",
        Some(sprite_id),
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
    assert_eq!(w, 16);

    let h = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "getHeight",
        "()I",
        Some(sprite_id),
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
    assert_eq!(h, 16);

    // Position and move
    let _ = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "setPosition",
        "(II)V",
        Some(sprite_id),
        &[JavaValue::Int(10), JavaValue::Int(20)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );

    let _ = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "move",
        "(II)V",
        Some(sprite_id),
        &[JavaValue::Int(5), JavaValue::Int(-3)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );

    let x = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "getX",
        "()I",
        Some(sprite_id),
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
    assert_eq!(x, 15);

    let y = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "getY",
        "()I",
        Some(sprite_id),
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
    assert_eq!(y, 17);

    // Frame count: 64/16 * 48/16 = 4 * 3 = 12 frames
    let frames = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "getRawFrameCount",
        "()I",
        Some(sprite_id),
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
    assert_eq!(frames, 12);
}

#[test]
fn test_phase47_lcdui_canvas_array_reflection_contracts() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(176, 208, 44100);

    // 1. canvas.isDoubleBuffered() == true on standard Canvas and FullCanvas
    let canvas_id = heap.alloc_instance("javax/microedition/lcdui/Canvas");
    let is_db = NativeBridge::dispatch(
        "javax/microedition/lcdui/Canvas",
        "isDoubleBuffered",
        "()Z",
        Some(canvas_id),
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
    assert_eq!(is_db, 1);

    let full_canvas_id = heap.alloc_instance("com/nokia/mid/ui/FullCanvas");
    let is_db_full = NativeBridge::dispatch(
        "com/nokia/mid/ui/FullCanvas",
        "isDoubleBuffered",
        "()Z",
        Some(full_canvas_id),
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
    assert_eq!(is_db_full, 1);

    // 2. Class.forName array descriptors
    // a. Class.forName("[B").getName().equals("[B")
    let b_str_id = heap.alloc_string("[B");
    let b_cls = NativeBridge::dispatch(
        "java/lang/Class",
        "forName",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        None,
        &[JavaValue::Object(Some(b_str_id))],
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

    let b_name_id = NativeBridge::dispatch(
        "java/lang/Class",
        "getName",
        "()Ljava/lang/String;",
        Some(b_cls),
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
    assert_eq!(heap.get_string_utf8(b_name_id).unwrap(), "[B");

    // b. Class.forName("[Ljava.lang.String;").getName().equals("[Ljava.lang.String;")
    let str_arr_id = heap.alloc_string("[Ljava.lang.String;");
    let str_arr_cls = NativeBridge::dispatch(
        "java/lang/Class",
        "forName",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        None,
        &[JavaValue::Object(Some(str_arr_id))],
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

    let str_arr_name_id = NativeBridge::dispatch(
        "java/lang/Class",
        "getName",
        "()Ljava/lang/String;",
        Some(str_arr_cls),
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
    assert_eq!(
        heap.get_string_utf8(str_arr_name_id).unwrap(),
        "[Ljava.lang.String;"
    );

    // 3. Subclass of FullCanvas via Class.forName(...).newInstance()
    let fc_sub_name = heap.alloc_string("com.nokia.mid.ui.FullCanvas");
    let fc_cls = NativeBridge::dispatch(
        "java/lang/Class",
        "forName",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        None,
        &[JavaValue::Object(Some(fc_sub_name))],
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

    let fc_inst = NativeBridge::dispatch(
        "java/lang/Class",
        "newInstance",
        "()Ljava/lang/Object;",
        Some(fc_cls),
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

    // Verify getWidth(), getHeight(), isDoubleBuffered()
    let w = NativeBridge::dispatch(
        "com/nokia/mid/ui/FullCanvas",
        "getWidth",
        "()I",
        Some(fc_inst),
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
    assert_eq!(w, 176);

    let h = NativeBridge::dispatch(
        "com/nokia/mid/ui/FullCanvas",
        "getHeight",
        "()I",
        Some(fc_inst),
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
    assert_eq!(h, 208);

    // Verify Display.getDisplay(midlet)
    let midlet_id = heap.alloc_instance("javax/microedition/midlet/MIDlet");
    let disp_id = NativeBridge::dispatch(
        "javax/microedition/lcdui/Display",
        "getDisplay",
        "(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;",
        None,
        &[JavaValue::Object(Some(midlet_id))],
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

    if let Some(ObjectData::Instance(inst)) = heap.get(disp_id) {
        assert_eq!(inst.class_name, "javax/microedition/lcdui/Display");
    } else {
        panic!("Display.getDisplay must return a valid Display instance");
    }
}

#[test]
fn test_phase49_integer_hex_and_gauge_contracts() {
    use j2me_core::heap::value::JavaValue;
    use j2me_stdlib::bridge::NativeBridge;
    use j2me_stdlib::J2meEmulator;

    let mut emu = J2meEmulator::new(240, 320, 44100);

    // 1. Integer.toHexString
    let hex_res = NativeBridge::dispatch(
        "java/lang/Integer",
        "toHexString",
        "(I)Ljava/lang/String;",
        None,
        &[JavaValue::Int(255)],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("Integer.toHexString must succeed");
    let hex_id = hex_res.unwrap().as_object().unwrap().unwrap();
    assert_eq!(emu.heap.get_string_utf8(hex_id).unwrap(), "ff");

    // Negative int to hex (unsigned 32-bit: -1 -> ffffffff)
    let neg_res = NativeBridge::dispatch(
        "java/lang/Integer",
        "toHexString",
        "(I)Ljava/lang/String;",
        None,
        &[JavaValue::Int(-1)],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("Integer.toHexString(-1) must succeed");
    let neg_id = neg_res.unwrap().as_object().unwrap().unwrap();
    assert_eq!(emu.heap.get_string_utf8(neg_id).unwrap(), "ffffffff");

    // 2. Gauge contracts
    let gauge_id = emu.heap.alloc_instance("javax/microedition/lcdui/Gauge");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/Gauge",
        "<init>",
        "(Ljava/lang/String;ZII)V",
        Some(gauge_id),
        &[
            JavaValue::Object(None),
            JavaValue::Int(0),
            JavaValue::Int(50),
            JavaValue::Int(10),
        ],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("Gauge.<init> must succeed");

    let max_v = NativeBridge::dispatch(
        "javax/microedition/lcdui/Gauge",
        "getMaxValue",
        "()I",
        Some(gauge_id),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("Gauge.getMaxValue must succeed");
    assert_eq!(max_v.unwrap().as_int().unwrap(), 50);

    let cur_v = NativeBridge::dispatch(
        "javax/microedition/lcdui/Gauge",
        "getValue",
        "()I",
        Some(gauge_id),
        &[],
        &mut emu.heap,
        &mut emu.class_loader,
        &mut emu.scheduler,
        &mut emu.context,
        0,
    )
    .expect("Gauge.getValue must succeed");
    assert_eq!(cur_v.unwrap().as_int().unwrap(), 10);
}

#[test]
fn test_phase51_asymmetric_4x4_sprite_transforms_contract() {
    use j2me_stdlib::midp::lcdui::graphics::Graphics;
    use j2me_stdlib::midp::lcdui::image::Image;
    use j2me_stdlib::nokia::direct_graphics::*;

    const RED: u32 = 0xFFFF0000;
    const GREEN: u32 = 0xFF00FF00;
    const BLUE: u32 = 0xFF0000FF;
    const WHITE: u32 = 0xFFFFFFFF;
    const TRANS: u32 = 0x00000000;

    // Asymmetric 4x4 image:
    // (0,0) = RED,   (3,0) = GREEN
    // (0,3) = BLUE,  (3,3) = WHITE
    let mut pixels_4x4 = vec![TRANS; 16];
    pixels_4x4[0 * 4 + 0] = RED;
    pixels_4x4[0 * 4 + 3] = GREEN;
    pixels_4x4[3 * 4 + 0] = BLUE;
    pixels_4x4[3 * 4 + 3] = WHITE;

    let img = Image::new_immutable(4, 4, pixels_4x4);

    let render_transform = |transform: i32| -> Vec<u32> {
        let mut dest = vec![TRANS; 16];
        let mut g = Graphics::new(4, 4);
        g.set_clip(0, 0, 4, 4);
        g.draw_region(&mut dest, &img, 0, 0, 4, 4, transform, 0, 0, 0);
        dest
    };

    // 1. TRANS_NONE (0): (0,0)=RED, (3,0)=GREEN, (0,3)=BLUE, (3,3)=WHITE
    let t0 = render_transform(0);
    assert_eq!(t0[0 * 4 + 0], RED);
    assert_eq!(t0[0 * 4 + 3], GREEN);
    assert_eq!(t0[3 * 4 + 0], BLUE);
    assert_eq!(t0[3 * 4 + 3], WHITE);

    // 2. TRANS_MIRROR_ROT180 (1) = FLIP_Y: (0,0)=BLUE, (3,0)=WHITE, (0,3)=RED, (3,3)=GREEN
    let t1 = render_transform(1);
    assert_eq!(t1[0 * 4 + 0], BLUE, "FLIP_Y top-left must be BLUE");
    assert_eq!(t1[0 * 4 + 3], WHITE, "FLIP_Y top-right must be WHITE");
    assert_eq!(t1[3 * 4 + 0], RED, "FLIP_Y bottom-left must be RED");
    assert_eq!(t1[3 * 4 + 3], GREEN, "FLIP_Y bottom-right must be GREEN");

    // 3. TRANS_MIRROR (2) = FLIP_X: (0,0)=GREEN, (3,0)=RED, (0,3)=WHITE, (3,3)=BLUE
    let t2 = render_transform(2);
    assert_eq!(t2[0 * 4 + 0], GREEN, "FLIP_X top-left must be GREEN");
    assert_eq!(t2[0 * 4 + 3], RED, "FLIP_X top-right must be RED");
    assert_eq!(t2[3 * 4 + 0], WHITE, "FLIP_X bottom-left must be WHITE");
    assert_eq!(t2[3 * 4 + 3], BLUE, "FLIP_X bottom-right must be BLUE");

    // 4. TRANS_ROT180 (3) = FLIP_X + FLIP_Y: (0,0)=WHITE, (3,0)=BLUE, (0,3)=GREEN, (3,3)=RED
    let t3 = render_transform(3);
    assert_eq!(t3[0 * 4 + 0], WHITE);
    assert_eq!(t3[0 * 4 + 3], BLUE);
    assert_eq!(t3[3 * 4 + 0], GREEN);
    assert_eq!(t3[3 * 4 + 3], RED);

    // 5. TRANS_MIRROR_ROT270 (4) = Transpose: (row, col)
    let t4 = render_transform(4);
    assert_eq!(t4[0 * 4 + 0], RED);
    assert_eq!(t4[0 * 4 + 3], BLUE);
    assert_eq!(t4[3 * 4 + 0], GREEN);
    assert_eq!(t4[3 * 4 + 3], WHITE);

    // 6. TRANS_ROT90 (5) = 90 deg CW
    let t5 = render_transform(5);
    assert_eq!(t5[0 * 4 + 0], BLUE);
    assert_eq!(t5[0 * 4 + 3], RED);
    assert_eq!(t5[3 * 4 + 0], WHITE);
    assert_eq!(t5[3 * 4 + 3], GREEN);

    // 7. TRANS_ROT270 (6) = 270 deg CW
    let t6 = render_transform(6);
    assert_eq!(t6[0 * 4 + 0], GREEN);
    assert_eq!(t6[0 * 4 + 3], WHITE);
    assert_eq!(t6[3 * 4 + 0], RED);
    assert_eq!(t6[3 * 4 + 3], BLUE);

    // 8. TRANS_MIRROR_ROT90 (7) = Anti-transpose
    let t7 = render_transform(7);
    assert_eq!(t7[0 * 4 + 0], WHITE);
    assert_eq!(t7[0 * 4 + 3], GREEN);
    assert_eq!(t7[3 * 4 + 0], BLUE);
    assert_eq!(t7[3 * 4 + 3], RED);

    // --- DirectGraphics manipulation tests ---
    // FLIP_HORIZONTAL: (0,0) -> (3,0)
    let (c1, r1, _, _) = transform_coords(0, 0, 4, 4, FLIP_HORIZONTAL);
    assert_eq!((c1, r1), (3, 0));

    // FLIP_VERTICAL: (0,0) -> (0,3)
    let (c2, r2, _, _) = transform_coords(0, 0, 4, 4, FLIP_VERTICAL);
    assert_eq!((c2, r2), (0, 3));

    // ROTATE_180: (0,0) -> (3,3)
    let (c3, r3, _, _) = transform_coords(0, 0, 4, 4, ROTATE_180);
    assert_eq!((c3, r3), (3, 3));

    // FLIP_VERTICAL | ROTATE_180: (0,0) -> (3,0) (horizontal mirror)
    let (c4, r4, _, _) = transform_coords(0, 0, 4, 4, FLIP_VERTICAL | ROTATE_180);
    assert_eq!((c4, r4), (3, 0));

    // FLIP_HORIZONTAL | ROTATE_180: (0,0) -> (0,3) (vertical mirror)
    let (c5, r5, _, _) = transform_coords(0, 0, 4, 4, FLIP_HORIZONTAL | ROTATE_180);
    assert_eq!((c5, r5), (0, 3));
}

#[test]
fn test_phase51_layer_manager_reverse_z_order_and_view_window() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(64, 64, 44100);

    // 1. Create two 8x8 images: red (bg) and green (fg)
    let red_img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
    let mut red_img = Image::new_mutable(8, 8);
    red_img.pixels.fill(0xFFFF0000); // Red
    context.images.insert(red_img_id, red_img);

    let green_img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
    let mut green_img = Image::new_mutable(8, 8);
    green_img.pixels.fill(0xFF00FF00); // Green
    context.images.insert(green_img_id, green_img);

    // 2. Create Sprite 0 (red) and Sprite 1 (green)
    let sprite0 = heap.alloc_instance("javax/microedition/lcdui/game/Sprite");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "<init>",
        "(Ljavax/microedition/lcdui/Image;)V",
        Some(sprite0),
        &[JavaValue::Object(Some(red_img_id))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let sprite1 = heap.alloc_instance("javax/microedition/lcdui/game/Sprite");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "<init>",
        "(Ljavax/microedition/lcdui/Image;)V",
        Some(sprite1),
        &[JavaValue::Object(Some(green_img_id))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // 3. Create LayerManager
    let lm_id = heap.alloc_instance("javax/microedition/lcdui/game/LayerManager");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/LayerManager",
        "<init>",
        "()V",
        Some(lm_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // In MIDP: index 0 is topmost, index size-1 is bottommost.
    // In our LayerManager: paint renders in reverse order (size - 1 down to 0),
    // so index 0 renders LAST (on top of index 1)!
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/LayerManager",
        "append",
        "(Ljavax/microedition/lcdui/game/Layer;)V",
        Some(lm_id),
        &[JavaValue::Object(Some(sprite0))], // index 0 (topmost)
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/LayerManager",
        "append",
        "(Ljavax/microedition/lcdui/game/Layer;)V",
        Some(lm_id),
        &[JavaValue::Object(Some(sprite1))], // index 1 (bottommost)
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let sz = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/LayerManager",
        "getSize",
        "()I",
        Some(lm_id),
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
    assert_eq!(sz, 2);

    // Set view window
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/LayerManager",
        "setViewWindow",
        "(IIII)V",
        Some(lm_id),
        &[
            JavaValue::Int(0),
            JavaValue::Int(0),
            JavaValue::Int(8),
            JavaValue::Int(8),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Create Graphics and paint
    let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
    context.get_or_create_graphics(g_id, GraphicsTarget::Display);

    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/LayerManager",
        "paint",
        "(Ljavax/microedition/lcdui/Graphics;II)V",
        Some(lm_id),
        &[
            JavaValue::Object(Some(g_id)),
            JavaValue::Int(0),
            JavaValue::Int(0),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Pixel at (0, 0) should be Red (sprite0) because index 0 renders last (topmost) over index 1!
    let top_left = context.framebuffer[0];
    assert_eq!(top_left, 0xFFFF0000, "LayerManager: layer at index 0 must render on top in reverse Z-order");

    // Test remove
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/LayerManager",
        "remove",
        "(Ljavax/microedition/lcdui/game/Layer;)V",
        Some(lm_id),
        &[JavaValue::Object(Some(sprite0))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let sz_after = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/LayerManager",
        "getSize",
        "()I",
        Some(lm_id),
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
    assert_eq!(sz_after, 1);
}

#[test]
fn test_phase51_lcdui_list_and_command_action() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let title_id = heap.alloc_string("Main Menu");
    let list_id = heap.alloc_instance("javax/microedition/lcdui/List");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/List",
        "<init>",
        "(Ljava/lang/String;I)V",
        Some(list_id),
        &[JavaValue::Object(Some(title_id)), JavaValue::Int(3)], // IMPLICIT
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Append 3 items
    for item in &["Start Game", "Options", "Exit"] {
        let sid = heap.alloc_string(item);
        NativeBridge::dispatch(
            "javax/microedition/lcdui/List",
            "append",
            "(Ljava/lang/String;Ljavax/microedition/lcdui/Image;)I",
            Some(list_id),
            &[JavaValue::Object(Some(sid)), JavaValue::Object(None)],
            &mut heap,
            &mut cl,
            &mut scheduler,
            &mut context,
            0,
        )
        .unwrap();
    }

    let sz = NativeBridge::dispatch(
        "javax/microedition/lcdui/List",
        "size",
        "()I",
        Some(list_id),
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
    assert_eq!(sz, 3);

    // Get string of item 1
    let item1_str_val = NativeBridge::dispatch(
        "javax/microedition/lcdui/List",
        "getString",
        "(I)Ljava/lang/String;",
        Some(list_id),
        &[JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();
    let item1_str = heap.get_string_utf8(item1_str_val.as_object().unwrap().unwrap()).unwrap();
    assert_eq!(item1_str, "Options");

    // Set selected index
    NativeBridge::dispatch(
        "javax/microedition/lcdui/List",
        "setSelectedIndex",
        "(IZ)V",
        Some(list_id),
        &[JavaValue::Int(2), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let sel = NativeBridge::dispatch(
        "javax/microedition/lcdui/List",
        "getSelectedIndex",
        "()I",
        Some(list_id),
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
    assert_eq!(sel, 2);
}

#[test]
fn test_sprite_ref_pixel_and_sequence() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 1. Create Image 32x32 (4 frames of 16x16)
    let raw_pixels = vec![0xFFFFFFFFu32; 32 * 32];
    let img = Image::new_immutable(32, 32, raw_pixels);
    let img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
    context.images.insert(img_id, img);

    // 2. Create Sprite
    let spr_id = heap.alloc_instance("javax/microedition/lcdui/game/Sprite");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "<init>",
        "(Ljavax/microedition/lcdui/Image;II)V",
        Some(spr_id),
        &[JavaValue::Object(Some(img_id)), JavaValue::Int(16), JavaValue::Int(16)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // 3. Define reference pixel (4, 8)
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "defineReferencePixel",
        "(II)V",
        Some(spr_id),
        &[JavaValue::Int(4), JavaValue::Int(8)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // TRANS_NONE (0): dx = 4, dy = 8
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/Sprite",
        "setRefPixelPosition",
        "(II)V",
        Some(spr_id),
        &[JavaValue::Int(100), JavaValue::Int(100)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let x = NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getX", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    let y = NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getY", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(x, 96, "TRANS_NONE: x = 100 - 4 = 96");
    assert_eq!(y, 92, "TRANS_NONE: y = 100 - 8 = 92");

    let rx = NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getRefPixelX", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    let ry = NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getRefPixelY", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(rx, 100);
    assert_eq!(ry, 100);

    // TRANS_MIRROR (2): dx = 16 - 1 - 4 = 11, dy = 8
    NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "setTransform", "(I)V", Some(spr_id), &[JavaValue::Int(2)], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "setRefPixelPosition", "(II)V", Some(spr_id), &[JavaValue::Int(100), JavaValue::Int(100)], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    let x_m = NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getX", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    let y_m = NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getY", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(x_m, 89, "TRANS_MIRROR: x = 100 - 11 = 89");
    assert_eq!(y_m, 92, "TRANS_MIRROR: y = 100 - 8 = 92");

    // TRANS_ROT90 (5): dx = 16 - 1 - 8 = 7, dy = 4
    NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "setTransform", "(I)V", Some(spr_id), &[JavaValue::Int(5)], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "setRefPixelPosition", "(II)V", Some(spr_id), &[JavaValue::Int(100), JavaValue::Int(100)], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    let x_r = NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getX", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    let y_r = NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getY", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(x_r, 93, "TRANS_ROT90: x = 100 - 7 = 93");
    assert_eq!(y_r, 96, "TRANS_ROT90: y = 100 - 4 = 96");

    // 4. Test frame sequence [2, 0, 1]
    let seq_arr = heap.alloc_array(ArrayData::Int(vec![2, 0, 1]));
    NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "setFrameSequence", "([I)V", Some(spr_id), &[JavaValue::Object(Some(seq_arr))], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();

    let seq_len = NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getFrameSequenceLength", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(seq_len, 3);

    let f0 = NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getFrame", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap();
    assert_eq!(f0, 0, "Initial sequence index must be 0");
    assert_eq!(heap.get_field(spr_id, "frame").as_int().unwrap(), 2, "Real frame must be 2");

    NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "nextFrame", "()V", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    assert_eq!(NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getFrame", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap(), 1);
    assert_eq!(heap.get_field(spr_id, "frame").as_int().unwrap(), 0);

    NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "nextFrame", "()V", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    assert_eq!(NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getFrame", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap(), 2);
    assert_eq!(heap.get_field(spr_id, "frame").as_int().unwrap(), 1);

    // Re-setting sequence resets sequence index to 0
    NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "setFrameSequence", "([I)V", Some(spr_id), &[JavaValue::Object(Some(seq_arr))], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap();
    assert_eq!(NativeBridge::dispatch("javax/microedition/lcdui/game/Sprite", "getFrame", "()I", Some(spr_id), &[], &mut heap, &mut cl, &mut scheduler, &mut context, 0).unwrap().unwrap().as_int().unwrap(), 0);
}

#[test]
fn test_tiled_layer_grid_and_animated_tiles() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // Create 32x32 image with 4 distinct tiles (Tile 1: Red, Tile 2: Green, Tile 3: Blue, Tile 4: Yellow)
    let mut pixels = vec![0u32; 32 * 32];
    for y in 0..32 {
        for x in 0..32 {
            let color = match (x < 16, y < 16) {
                (true, true) => 0xFFFF0000,   // Tile 1 (top-left): Red
                (false, true) => 0xFF00FF00,  // Tile 2 (top-right): Green
                (true, false) => 0xFF0000FF,  // Tile 3 (bottom-left): Blue
                (false, false) => 0xFFFFFF00, // Tile 4 (bottom-right): Yellow
            };
            pixels[y * 32 + x] = color;
        }
    }
    let img = Image::new_immutable(32, 32, pixels);
    let img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
    context.images.insert(img_id, img);

    // Create TiledLayer(4, 4, img, 16, 16)
    let tl_id = heap.alloc_instance("javax/microedition/lcdui/game/TiledLayer");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/TiledLayer",
        "<init>",
        "(IILjavax/microedition/lcdui/Image;II)V",
        Some(tl_id),
        &[
            JavaValue::Int(4),
            JavaValue::Int(4),
            JavaValue::Object(Some(img_id)),
            JavaValue::Int(16),
            JavaValue::Int(16),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // setCell(1, 2, 3) and verify getCell
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/TiledLayer",
        "setCell",
        "(III)V",
        Some(tl_id),
        &[JavaValue::Int(1), JavaValue::Int(2), JavaValue::Int(3)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let cell_val = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/TiledLayer",
        "getCell",
        "(II)I",
        Some(tl_id),
        &[JavaValue::Int(1), JavaValue::Int(2)],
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
    assert_eq!(cell_val, 3);

    // Create animated tile initially bound to static tile 2 (Green)
    let anim_idx = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/TiledLayer",
        "createAnimatedTile",
        "(I)I",
        Some(tl_id),
        &[JavaValue::Int(2)],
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
    assert_eq!(anim_idx, -1);

    // Place animated tile at (0, 0)
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/TiledLayer",
        "setCell",
        "(III)V",
        Some(tl_id),
        &[JavaValue::Int(0), JavaValue::Int(0), JavaValue::Int(-1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Change animated tile -1 to point to static tile 4 (Yellow)
    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/TiledLayer",
        "setAnimatedTile",
        "(II)V",
        Some(tl_id),
        &[JavaValue::Int(-1), JavaValue::Int(4)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let anim_cur = NativeBridge::dispatch(
        "javax/microedition/lcdui/game/TiledLayer",
        "getAnimatedTile",
        "(I)I",
        Some(tl_id),
        &[JavaValue::Int(-1)],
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
    assert_eq!(anim_cur, 4);

    // Paint onto Graphics display
    let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
    context.get_or_create_graphics(g_id, GraphicsTarget::Display);

    NativeBridge::dispatch(
        "javax/microedition/lcdui/game/TiledLayer",
        "paint",
        "(Ljavax/microedition/lcdui/Graphics;)V",
        Some(tl_id),
        &[JavaValue::Object(Some(g_id))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    // Pixel at (0, 0) must be Yellow (0xFFFFFF00) from Tile 4
    assert_eq!(context.framebuffer[0], 0xFFFFFF00, "Animated tile must render tile 4 (Yellow)");
}

#[test]
fn test_graphics_draw_image_null_safe_and_clamp_dimensions() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // 1. createImage(0, 0) should clamp dimensions to >= 1x1
    let img_val = NativeBridge::dispatch(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(II)Ljavax/microedition/lcdui/Image;",
        None,
        &[JavaValue::Int(0), JavaValue::Int(0)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();
    let img_ref = img_val.as_object().unwrap();

    let w_val = NativeBridge::dispatch(
        "javax/microedition/lcdui/Image",
        "getWidth",
        "()I",
        img_ref,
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

    let h_val = NativeBridge::dispatch(
        "javax/microedition/lcdui/Image",
        "getHeight",
        "()I",
        img_ref,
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

    assert!(w_val >= 1, "Width should be clamped to >= 1");
    assert!(h_val >= 1, "Height should be clamped to >= 1");

    // 2. Graphics.drawImage with img == null (0) should be a no-op
    let g_val = NativeBridge::dispatch(
        "javax/microedition/lcdui/Image",
        "getGraphics",
        "()Ljavax/microedition/lcdui/Graphics;",
        img_ref,
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .unwrap();
    let g_ref = g_val.as_object().unwrap();

    let draw_res = NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "drawImage",
        "(Ljavax/microedition/lcdui/Image;III)V",
        g_ref,
        &[
            JavaValue::NULL,
            JavaValue::Int(10),
            JavaValue::Int(10),
            JavaValue::Int(20),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    );
    assert!(draw_res.is_ok(), "drawImage with null image must be no-op");
}

#[test]
fn test_draw_region_rotated_anchor_dimensions() {
    use j2me_stdlib::midp::lcdui::graphics::{Graphics, BOTTOM, RIGHT};
    use j2me_stdlib::midp::lcdui::game::sprite::TRANS_ROT90;
    use j2me_stdlib::midp::lcdui::image::Image;

    let mut fb = vec![0u32; 200 * 200];
    let g = Graphics::new(200, 200);

    // Image with width = 10, height = 20 filled with red (0xFFFF0000)
    let src_w = 10;
    let src_h = 20;
    let pixels = vec![0xFFFF0000; (src_w * src_h) as usize];
    let img = Image::new_immutable(src_w, src_h, pixels);

    // drawRegion at (100, 100) with TRANS_ROT90 and RIGHT | BOTTOM
    // Rotated dimensions should be w=20, h=10.
    // Anchors RIGHT | BOTTOM mean draw_x = 100 - 20 = 80, draw_y = 100 - 10 = 90.
    // So rendered bounding box is x in [80..100), y in [90..100).
    g.draw_region(&mut fb, &img, 0, 0, src_w, src_h, TRANS_ROT90, 100, 100, RIGHT | BOTTOM);

    // Check pixel at (80, 90) - top-left of rotated image: MUST BE RED
    assert_eq!(fb[(90 * 200 + 80) as usize], 0xFFFF0000, "Pixel at (80, 90) must be drawn");
    // Check pixel at (99, 99) - bottom-right of rotated image: MUST BE RED
    assert_eq!(fb[(99 * 200 + 99) as usize], 0xFFFF0000, "Pixel at (99, 99) must be drawn");

    // Check that (79, 90) is NOT drawn (it's outside)
    assert_eq!(fb[(90 * 200 + 79) as usize], 0, "Pixel at (79, 90) must be untouched");
    // Check that (100, 90) is NOT drawn (it's outside, since 80..100 is exclusive of 100)
    assert_eq!(fb[(90 * 200 + 100) as usize], 0, "Pixel at (100, 90) must be untouched");
    // Check that (85, 89) is NOT drawn
    assert_eq!(fb[(89 * 200 + 85) as usize], 0, "Pixel at (85, 89) must be untouched");
    // Check that (85, 100) is NOT drawn
    assert_eq!(fb[(100 * 200 + 85) as usize], 0, "Pixel at (85, 100) must be untouched");

    // If anchor had used unrotated w=10, h=20, draw_x would be 90, draw_y would be 80.
    // Verify (85, 85) is NOT drawn
    assert_eq!(fb[(85 * 200 + 85) as usize], 0, "Unrotated anchor bounding box must not be used");
}

#[test]
fn test_font_vcenter_anchor_and_substring_metrics() {
    use j2me_stdlib::midp::lcdui::font::FontSpec;
    use j2me_stdlib::midp::lcdui::graphics::{Graphics, HCENTER, VCENTER};

    let font = FontSpec::default();
    let text = "Hello FreeJ2ME";
    let sub = "Free";

    // Test substring width
    let sub_w = font.substring_width(text, 6, 4);
    let direct_w = font.string_width(sub);
    assert_eq!(sub_w, direct_w, "substringWidth must equal stringWidth of substring");
    assert!(sub_w > 0);

    // Test drawString with HCENTER | VCENTER doesn't panic and renders centered
    let mut fb = vec![0u32; 100 * 100];
    let g = Graphics::new(100, 100);
    g.draw_string(&mut fb, text, 50, 50, HCENTER | VCENTER);

    // Count drawn non-zero pixels
    let non_zero = fb.iter().filter(|&&p| p != 0).count();
    assert!(non_zero > 0, "Drawn string with HCENTER | VCENTER must produce non-zero pixels");
}

#[test]
fn test_lifecycle_shownotify_called_before_first_paint() {
    use j2me_core::classfile::class_file::ACC_PUBLIC;
    use j2me_core::vm::class_loader::PredecodedMethod;
    use j2me_core::vm::instruction::Instruction;
    use j2me_stdlib::J2meEmulator;

    let mut emu = J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;

    // Define custom canvas class: MyCanvas extends javax/microedition/lcdui/Canvas
    // showNotify sets a static field flag to 42
    let show_method = PredecodedMethod {
        method_id: 5,
        class_name: "MyCanvas".to_string(),
        name: "showNotify".to_string(),
        descriptor: "()V".to_string(),
        access_flags: ACC_PUBLIC,
        max_locals: 1,
        max_stack: 2,
        instructions: Arc::new(vec![
            Instruction::BiPush(42),
            Instruction::PutStatic {
                class_name: "MyCanvas".to_string(),
                field_name: "shown".to_string(),
                descriptor: "I".to_string(),
            },
            Instruction::Return,
        ]),
        pc_map: Arc::new(HashMap::new()),
        exception_table: Vec::new(),
    };

    // paint divides by MyCanvas.shown: if shown == 0, throws ArithmeticException!
    let paint_method = PredecodedMethod {
        method_id: 6,
        class_name: "MyCanvas".to_string(),
        name: "paint".to_string(),
        descriptor: "(Ljavax/microedition/lcdui/Graphics;)V".to_string(),
        access_flags: ACC_PUBLIC,
        max_locals: 2,
        max_stack: 2,
        instructions: Arc::new(vec![
            Instruction::BiPush(100),
            Instruction::GetStatic {
                class_name: "MyCanvas".to_string(),
                field_name: "shown".to_string(),
                descriptor: "I".to_string(),
            },
            Instruction::IDiv,
            Instruction::Pop,
            Instruction::Return,
        ]),
        pc_map: Arc::new(HashMap::new()),
        exception_table: Vec::new(),
    };

    emu.class_loader.predecoded_methods.insert(
        (
            "MyCanvas".to_string(),
            "showNotify".to_string(),
            "()V".to_string(),
        ),
        Arc::new(show_method),
    );
    emu.class_loader.predecoded_methods.insert(
        (
            "MyCanvas".to_string(),
            "paint".to_string(),
            "(Ljavax/microedition/lcdui/Graphics;)V".to_string(),
        ),
        Arc::new(paint_method),
    );

    let canvas_obj = emu.heap.alloc_instance("MyCanvas");

    // Thread executes:
    // 1. Display.getDisplay(null).setCurrent(canvas_obj)
    // 2. canvas_obj.serviceRepaints()
    let caller_frame = Frame::new(
        "Main".to_string(),
        "run".to_string(),
        "()V".to_string(),
        Arc::new(vec![
            Instruction::AConstNull,
            Instruction::InvokeStatic {
                class_name: "javax/microedition/lcdui/Display".to_string(),
                method_name: "getDisplay".to_string(),
                descriptor: "(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;".to_string(),
            },
            Instruction::ALoad(0),
            Instruction::InvokeVirtual {
                class_name: "javax/microedition/lcdui/Display".to_string(),
                method_name: "setCurrent".to_string(),
                descriptor: "(Ljavax/microedition/lcdui/Displayable;)V".to_string(),
            },
            Instruction::ALoad(0),
            Instruction::InvokeVirtual {
                class_name: "MyCanvas".to_string(),
                method_name: "serviceRepaints".to_string(),
                descriptor: "()V".to_string(),
            },
            Instruction::Return,
        ]),
        2,
        4,
        Vec::new(),
        Arc::new(HashMap::new()),
    );

    let _tid = emu.scheduler.spawn("MainThread", caller_frame, None);
    emu.scheduler.threads[0].call_stack[0].set_local(0, JavaValue::Object(Some(canvas_obj)));

    for _ in 0..10 {
        emu.tick(16.0);
    }

    let shown_val = emu.class_loader.get_static("MyCanvas", "shown", "I");
    assert_eq!(
        shown_val,
        JavaValue::Int(42),
        "showNotify must have been executed before paint()"
    );
}

#[test]
fn test_offscreen_image_graphics_initial_clip_rect() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let img_ref = NativeBridge::dispatch(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(II)Ljavax/microedition/lcdui/Image;",
        None,
        &[JavaValue::Int(64), JavaValue::Int(48)],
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

    let g_ref = NativeBridge::dispatch(
        "javax/microedition/lcdui/Image",
        "getGraphics",
        "()Ljavax/microedition/lcdui/Graphics;",
        img_ref,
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

    let cw = NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "getClipWidth",
        "()I",
        g_ref,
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

    let ch = NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "getClipHeight",
        "()I",
        g_ref,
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
        cw, 64,
        "Initial clip width on Image.getGraphics() must match image width"
    );
    assert_eq!(
        ch, 48,
        "Initial clip height on Image.getGraphics() must match image height"
    );
}

#[test]
fn test_canvas_dimensions_available_in_constructor_before_set_current() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(176, 208, 44100);

    assert!(context.current_displayable.is_none());

    let canvas_ref = heap.alloc_instance("javax/microedition/lcdui/Canvas");

    let w = NativeBridge::dispatch(
        "javax/microedition/lcdui/Canvas",
        "getWidth",
        "()I",
        Some(canvas_ref),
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

    let h = NativeBridge::dispatch(
        "javax/microedition/lcdui/Canvas",
        "getHeight",
        "()I",
        Some(canvas_ref),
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
        w, 176,
        "Canvas.getWidth() before Display.setCurrent must return screen width"
    );
    assert!(
        h > 0,
        "Canvas.getHeight() before Display.setCurrent must be positive"
    );
    assert!(
        h == 208 || h == 184,
        "Canvas.getHeight() should reflect screen height (208 or 208-24=184)"
    );
}

#[test]
fn test_phase59_round_rect_1px_clamp_resilience() {
    let mut pixels = vec![0u32; 100 * 100];
    let g = j2me_stdlib::midp::lcdui::graphics::Graphics::new(100, 100);

    // w = 1, h = 1, arc_w = 10, arc_h = 10 previously panicked at clamp(1, 0)
    g.fill_round_rect(&mut pixels, 10, 10, 1, 1, 10, 10);
    g.draw_round_rect(&mut pixels, 20, 20, 1, 1, 10, 10);
    g.fill_round_rect(&mut pixels, 30, 30, 0, 0, 5, 5);
    g.draw_round_rect(&mut pixels, 40, 40, -5, -5, 5, 5);
}

#[test]
fn test_phase511_font_and_sprite_no_horizontal_scanline_gaps() {
    use j2me_stdlib::midp::lcdui::font::{FontSpec, FACE_SYSTEM, STYLE_PLAIN, SIZE_SMALL, SIZE_MEDIUM, SIZE_LARGE};

    // 1. Check all standard font sizes (SMALL=9, MEDIUM=13, LARGE=18)
    for &size in &[SIZE_SMALL, SIZE_MEDIUM, SIZE_LARGE] {
        let font = FontSpec::new(FACE_SYSTEM, STYLE_PLAIN, size);
        let font_h = font.get_height();

        // For glyphs with known solid vertical stems: "I", "L", "E", "B", "M"
        for &ch in &['I', 'L', 'E', 'B', 'M'] {
            let mut fb = vec![0u32; 100 * 100];
            font.render_string(
                &mut fb,
                100,
                100,
                (0, 0, 100, 100),
                &ch.to_string(),
                10,
                10,
                0xFFFFFFFF,
            );

            let char_w = font.char_width(ch);
            let glyph = j2me_stdlib::midp::lcdui::font::get_glyph_8x8(ch);

            // Verify that for every column and every scanline, pixels match source sampling perfectly
            // (i.e. every dy from 0 to font_h is rendered without skipped scanline gaps)
            for dx in 0..char_w {
                let src_col = ((dx * 8) / char_w).min(7) as usize;
                for dy in 0..font_h {
                    let src_row = ((dy * 8) / font_h).min(7) as usize;
                    let should_be_painted = (glyph[src_row] & (1 << (7 - src_col))) != 0;
                    let is_painted = fb[((10 + dy) * 100 + (10 + dx)) as usize] == 0xFFFFFFFF;
                    assert_eq!(
                        is_painted,
                        should_be_painted,
                        "Horizontal scanline gap at dy={}, dx={} for glyph '{}' size {}",
                        dy, dx, ch, size
                    );
                }
            }
        }
    }

    // 2. Check High-Level UI List rendering
    let mut emu = j2me_stdlib::emulator::J2meEmulator::new(240, 320, 44100);
    let list_id = emu.heap.alloc_instance("javax/microedition/lcdui/List");
    emu.context.lists.insert(
        list_id,
        j2me_stdlib::bridge::context::ListState {
            title: "Options".to_string(),
            list_type: 3, // IMPLICIT
            elements: vec![
                j2me_stdlib::bridge::context::ListElement {
                    string_part: "My List".to_string(),
                    image_part: None,
                    selected: false,
                },
                j2me_stdlib::bridge::context::ListElement {
                    string_part: "Opponent List".to_string(),
                    image_part: None,
                    selected: false,
                },
                j2me_stdlib::bridge::context::ListElement {
                    string_part: "Back".to_string(),
                    image_part: None,
                    selected: false,
                },
            ],
            selected_index: 0,
            fit_policy: 0,
            select_command: None,
        },
    );
    emu.render_list(list_id);

    // Verify non-empty pixels exist and letters do not have single-scanline gaps in vertical spans
    let text_pixels = emu
        .context
        .framebuffer
        .iter()
        .filter(|&&px| px == 0xFFFFFFFF || px == 0xFFE2E8F0)
        .count();
    assert!(text_pixels > 50, "List menu text must be rendered");
}

#[test]
fn test_phase511_frame_pacing_one_repaint_per_tick() {
    use j2me_core::classfile::class_file::ACC_PUBLIC;
    use j2me_core::vm::class_loader::PredecodedMethod;
    use j2me_core::vm::instruction::Instruction;

    let mut emu = j2me_stdlib::emulator::J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;

    // Define Dummy Canvas with paint method
    let paint_method = PredecodedMethod {
        method_id: 8,
        class_name: "PacedCanvas".to_string(),
        name: "paint".to_string(),
        descriptor: "(Ljavax/microedition/lcdui/Graphics;)V".to_string(),
        access_flags: ACC_PUBLIC,
        max_locals: 2,
        max_stack: 2,
        instructions: Arc::new(vec![Instruction::Return]),
        pc_map: Arc::new(HashMap::new()),
        exception_table: Vec::new(),
    };

    emu.class_loader.predecoded_methods.insert(
        (
            "PacedCanvas".to_string(),
            "paint".to_string(),
            "(Ljavax/microedition/lcdui/Graphics;)V".to_string(),
        ),
        Arc::new(paint_method),
    );

    let canvas_obj = emu.heap.alloc_instance("PacedCanvas");

    // Game loop bytecode:
    // 0: AConstNull
    // 1: InvokeStatic Display.getDisplay
    // 2: ALoad(0)
    // 3: InvokeVirtual Display.setCurrent
    // --- Loop ---
    // 4: ALoad(0)
    // 5: InvokeVirtual Canvas.repaint
    // 6: ALoad(0)
    // 7: InvokeVirtual Canvas.serviceRepaints
    // 8: InvokeStatic Thread.yield
    // 9: Goto(4)
    let loop_frame = Frame::new(
        "GameMain".to_string(),
        "run".to_string(),
        "()V".to_string(),
        Arc::new(vec![
            Instruction::AConstNull,
            Instruction::InvokeStatic {
                class_name: "javax/microedition/lcdui/Display".to_string(),
                method_name: "getDisplay".to_string(),
                descriptor: "(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;".to_string(),
            },
            Instruction::ALoad(0),
            Instruction::InvokeVirtual {
                class_name: "javax/microedition/lcdui/Display".to_string(),
                method_name: "setCurrent".to_string(),
                descriptor: "(Ljavax/microedition/lcdui/Displayable;)V".to_string(),
            },
            // Loop start
            Instruction::ALoad(0),
            Instruction::InvokeVirtual {
                class_name: "javax/microedition/lcdui/Canvas".to_string(),
                method_name: "repaint".to_string(),
                descriptor: "()V".to_string(),
            },
            Instruction::ALoad(0),
            Instruction::InvokeVirtual {
                class_name: "PacedCanvas".to_string(),
                method_name: "serviceRepaints".to_string(),
                descriptor: "()V".to_string(),
            },
            Instruction::InvokeStatic {
                class_name: "java/lang/Thread".to_string(),
                method_name: "yield".to_string(),
                descriptor: "()V".to_string(),
            },
            Instruction::Goto(4),
        ]),
        2,
        4,
        Vec::new(),
        Arc::new(HashMap::new()),
    );

    let _tid = emu.scheduler.spawn("GameLoopThread", loop_frame, None);
    emu.scheduler.threads[0].call_stack[0].set_local(0, JavaValue::Object(Some(canvas_obj)));

    // Execute first tick: must execute exactly 1 paint, then yield until next tick
    assert_eq!(emu.context.paint_calls_count, 0);
    emu.tick(33.3);
    assert_eq!(
        emu.context.paint_calls_count, 1,
        "Exactly 1 paint must execute in first tick despite while(true) yield loop"
    );

    // Execute second tick: must execute exactly 1 more paint
    emu.tick(33.3);
    assert_eq!(
        emu.context.paint_calls_count, 2,
        "Exactly 1 paint must execute in second tick"
    );

    // Execute 5 more ticks
    for _ in 0..5 {
        emu.tick(33.3);
    }
    assert_eq!(
        emu.context.paint_calls_count, 7,
        "Exactly 7 paints must execute across 7 ticks (1 paint per tick)"
    );
}

#[test]
fn test_cycle2_item_does_not_shadow_choicegroup_or_textfield() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    // ChoiceGroup must not be shadowed by StringItem/Item
    let cg_id = heap.alloc_instance("javax/microedition/lcdui/ChoiceGroup");
    let cg_label = heap.alloc_string("Difficulty");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/ChoiceGroup",
        "<init>",
        "(Ljava/lang/String;I)V",
        Some(cg_id),
        &[JavaValue::Object(Some(cg_label)), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let opt0 = heap.alloc_string("Easy");
    let opt1 = heap.alloc_string("Hard");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/ChoiceGroup",
        "append",
        "(Ljava/lang/String;Ljavax/microedition/lcdui/Image;)I",
        Some(cg_id),
        &[JavaValue::Object(Some(opt0)), JavaValue::NULL],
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
        &[JavaValue::Object(Some(opt1)), JavaValue::NULL],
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
    let sel = NativeBridge::dispatch(
        "javax/microedition/lcdui/ChoiceGroup",
        "getSelectedIndex",
        "()I",
        Some(cg_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .expect("ChoiceGroup.getSelectedIndex must return I")
    .as_int()
    .unwrap();
    assert_eq!(sel, 1);

    // TextField must not be shadowed by StringItem/Item
    let tf_id = heap.alloc_instance("javax/microedition/lcdui/TextField");
    let tf_label = heap.alloc_string("Name");
    let tf_init = heap.alloc_string("Player1");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/TextField",
        "<init>",
        "(Ljava/lang/String;Ljava/lang/String;II)V",
        Some(tf_id),
        &[
            JavaValue::Object(Some(tf_label)),
            JavaValue::Object(Some(tf_init)),
            JavaValue::Int(32),
            JavaValue::Int(0),
        ],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let got_str_id = NativeBridge::dispatch(
        "javax/microedition/lcdui/TextField",
        "getString",
        "()Ljava/lang/String;",
        Some(tf_id),
        &[],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap()
    .expect("TextField.getString must return String")
    .as_object()
    .unwrap()
    .unwrap();
    assert_eq!(heap.get_string_utf8(got_str_id).as_deref(), Some("Player1"));
    assert!(
        !context.string_items.contains_key(&cg_id) && !context.string_items.contains_key(&tf_id),
        "ChoiceGroup/TextField must not register spurious StringItemState entries"
    );
}

#[test]
fn test_cycle3_call_serially_self_reschedule_paces_once_per_tick() {
    use j2me_core::classfile::class_file::ACC_PUBLIC;
    use j2me_core::vm::class_loader::PredecodedMethod;
    use j2me_core::vm::instruction::Instruction;

    let mut emu = j2me_stdlib::emulator::J2meEmulator::new(240, 320, 44100);
    emu.is_running = true;

    // run(): count += 1; Display.getDisplay(null).callSerially(this); return;
    let run_method = PredecodedMethod {
        method_id: 42,
        class_name: "SeriallyLoop".to_string(),
        name: "run".to_string(),
        descriptor: "()V".to_string(),
        access_flags: ACC_PUBLIC,
        max_locals: 1,
        max_stack: 4,
        instructions: Arc::new(vec![
            Instruction::GetStatic {
                class_name: "SeriallyLoop".to_string(),
                field_name: "ticks".to_string(),
                descriptor: "I".to_string(),
            },
            Instruction::IConst(1),
            Instruction::IAdd,
            Instruction::PutStatic {
                class_name: "SeriallyLoop".to_string(),
                field_name: "ticks".to_string(),
                descriptor: "I".to_string(),
            },
            Instruction::AConstNull,
            Instruction::InvokeStatic {
                class_name: "javax/microedition/lcdui/Display".to_string(),
                method_name: "getDisplay".to_string(),
                descriptor: "(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;".to_string(),
            },
            Instruction::ALoad(0),
            Instruction::InvokeVirtual {
                class_name: "javax/microedition/lcdui/Display".to_string(),
                method_name: "callSerially".to_string(),
                descriptor: "(Ljava/lang/Runnable;)V".to_string(),
            },
            Instruction::Return,
        ]),
        pc_map: Arc::new(HashMap::new()),
        exception_table: Vec::new(),
    };
    emu.class_loader.predecoded_methods.insert(
        ("SeriallyLoop".to_string(), "run".to_string(), "()V".to_string()),
        Arc::new(run_method),
    );
    emu.class_loader
        .set_static("SeriallyLoop", "ticks", "I", JavaValue::Int(0));

    let runner = emu.heap.alloc_instance("SeriallyLoop");
    emu.context.ui_queue.post_call_serially(runner);

    for expected in 1..=5 {
        emu.tick(16.67);
        let val = emu
            .class_loader
            .get_static("SeriallyLoop", "ticks", "I")
            .as_int()
            .unwrap_or(-1);
        assert_eq!(
            val, expected,
            "callSerially self-rescheduling runnable must execute once per display tick"
        );
    }
}

#[test]
fn test_cycle3_datefield_handles_set_get_date() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let df = heap.alloc_instance("javax/microedition/lcdui/DateField");
    let lbl = heap.alloc_string("Reminder");
    let dt = heap.alloc_instance("java/util/Date");
    NativeBridge::dispatch(
        "javax/microedition/lcdui/DateField",
        "<init>",
        "(Ljava/lang/String;I)V",
        Some(df),
        &[JavaValue::Object(Some(lbl)), JavaValue::Int(1)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    NativeBridge::dispatch(
        "javax/microedition/lcdui/DateField",
        "setDate",
        "(Ljava/util/Date;)V",
        Some(df),
        &[JavaValue::Object(Some(dt))],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();
    let got_dt = NativeBridge::dispatch(
        "javax/microedition/lcdui/DateField",
        "getDate",
        "()Ljava/util/Date;",
        Some(df),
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
    assert_eq!(got_dt, Some(dt));
    assert_eq!(context.unhandled_native_calls, 0);
}

#[test]
fn test_cycle4_graphics_color_component_and_display_color_getters() {
    let mut heap = Heap::new();
    let mut cl = ClassLoader::new();
    let mut scheduler = Scheduler::new(1000);
    let mut context = VmContext::new(240, 320, 44100);

    let img_id = NativeBridge::dispatch(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(II)Ljavax/microedition/lcdui/Image;",
        None,
        &[JavaValue::Int(16), JavaValue::Int(16)],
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

    let g_id = NativeBridge::dispatch(
        "javax/microedition/lcdui/Image",
        "getGraphics",
        "()Ljavax/microedition/lcdui/Graphics;",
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
    .as_object()
    .unwrap()
    .unwrap();

    NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "setColor",
        "(III)V",
        Some(g_id),
        &[JavaValue::Int(0x12), JavaValue::Int(0xAB), JavaValue::Int(0xEF)],
        &mut heap,
        &mut cl,
        &mut scheduler,
        &mut context,
        0,
    )
    .unwrap();

    let r = NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "getRedComponent",
        "()I",
        Some(g_id),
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
    let g = NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "getGreenComponent",
        "()I",
        Some(g_id),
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
    let b = NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "getBlueComponent",
        "()I",
        Some(g_id),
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
    let disp = NativeBridge::dispatch(
        "javax/microedition/lcdui/Graphics",
        "getDisplayColor",
        "(I)I",
        Some(g_id),
        &[JavaValue::Int(0xFF12_ABEF_u32 as i32)],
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

    assert_eq!(r, 0x12);
    assert_eq!(g, 0xAB);
    assert_eq!(b, 0xEF);
    assert_eq!(disp, 0x0012_ABEF);
    assert_eq!(context.unhandled_native_calls, 0);
}
