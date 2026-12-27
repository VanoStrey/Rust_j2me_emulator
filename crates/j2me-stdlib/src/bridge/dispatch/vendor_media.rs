//! Vendor extensions (Nokia/Samsung/Siemens/Sprint) & MMAPI (Manager, Player, Controls)

#[allow(unused_imports)]
use crate::bridge::context::{
    FormState, GraphicsTarget, ListElement, ListState, StringItemState, TextBoxState,
    TiledLayerState, VmContext,
};
#[allow(unused_imports)]
use crate::bridge::native_bridge::{
    graphics_target_name, is_builtin_interface, with_graphics_target_mut, with_graphics_target_ref,
    ArrayCopyError, NativeBridge,
};
#[allow(unused_imports)]
use crate::midp::lcdui::font::FontSpec;
#[allow(unused_imports)]
use crate::midp::lcdui::image::{make_rgba, unpack_rgba, Image};
#[allow(unused_imports)]
use crate::nokia::direct_graphics::DirectGraphics;
#[allow(unused_imports)]
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
#[allow(unused_imports)]
use j2me_core::heap::value::JavaValue;
#[allow(unused_imports)]
use j2me_core::threads::green_thread::ThreadState;
#[allow(unused_imports)]
use j2me_core::threads::scheduler::Scheduler;
#[allow(unused_imports)]
use j2me_core::vm::class_loader::ClassLoader;
#[allow(unused_imports)]
use j2me_core::vm::frame::Frame;
#[allow(unused_imports)]
use std::sync::Arc;

impl NativeBridge {
    #[allow(clippy::too_many_arguments, clippy::ptr_arg, clippy::needless_borrow, clippy::collapsible_match, unused_variables)]
    pub(in crate::bridge) fn dispatch_vendor_media(
        cls: &str,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Option<Result<Option<JavaValue>, String>> {
        // 23. Nokia DirectUtils & DirectGraphics
        if cls == "com/nokia/mid/ui/DirectUtils" {
            match method_name {
                "getDirectGraphics" => {
                    let g_id = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .unwrap_or(ObjectId(0));
                    if let Some((&dg_id, _)) =
                        context.dg_to_graphics.iter().find(|(_, &v)| v == g_id)
                    {
                        if matches!(
                            heap.get(dg_id),
                            Some(ObjectData::Instance(inst))
                                if inst.class_name == "com/nokia/mid/ui/DirectGraphics"
                        ) {
                            return Some(Ok(Some(JavaValue::Object(Some(dg_id)))));
                        }
                    }
                    let dg_id = heap.alloc_instance("com/nokia/mid/ui/DirectGraphics");
                    context.dg_to_graphics.insert(dg_id, g_id);
                    return Some(Ok(Some(JavaValue::Object(Some(dg_id)))));
                }
                "createImage" => {
                    if descriptor.starts_with("([BII)")
                        || (args.len() == 3
                            && matches!(args[0].as_object(), Ok(Some(_))))
                    {
                        let byte_arr_id = args[0].as_object().ok().flatten();
                        let offset = args[1].as_int().unwrap_or(0);
                        let len = args[2].as_int().unwrap_or(0);

                        if offset < 0 || len < 0 {
                            let exc =
                                heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                            return Some(Err(format!(
                                "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                exc.0
                            )));
                        }
                        let (off_u, len_u) = (offset as usize, len as usize);

                        if let Some(id) = byte_arr_id {
                            if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(id) {
                                if off_u.checked_add(len_u).is_none_or(|end| end > b.len()) {
                                    let exc = heap
                                        .alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                        exc.0
                                    )));
                                }
                                let raw_slice: Vec<u8> =
                                    b[off_u..off_u + len_u].iter().map(|&x| x as u8).collect();
                                match Image::from_bytes(&raw_slice) {
                                    Ok(img) => {
                                        let img_id =
                                            heap.alloc_instance("javax/microedition/lcdui/Image");
                                        context.images.insert(img_id, img);
                                        return Some(Ok(Some(JavaValue::Object(Some(img_id)))));
                                    }
                                    Err(_) if context.strict_mode => {
                                        let exc = heap
                                            .alloc_instance("java/lang/IllegalArgumentException");
                                        return Some(Err(format!(
                                            "EXC:java/lang/IllegalArgumentException:{}",
                                            exc.0
                                        )));
                                    }
                                    Err(_) => {}
                                }
                            }
                        }
                        return Some(Ok(Some(JavaValue::NULL)));
                    } else if descriptor.starts_with("(III)")
                        || (args.len() == 3 && args[0].as_int().is_ok())
                    {
                        let w = args[0].as_int().unwrap_or(0);
                        let h = args[1].as_int().unwrap_or(0);
                        let argb = args[2].as_int().unwrap_or(0) as u32;

                        if w <= 0 || h <= 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            )));
                        }

                        let img = Image::new_mutable_with_color(w, h, argb);
                        let id = heap.alloc_instance("javax/microedition/lcdui/Image");
                        context.images.insert(id, img);
                        return Some(Ok(Some(JavaValue::Object(Some(id)))));
                    } else if args.len() == 2 {
                        let w = args[0].as_int().unwrap_or(0);
                        let h = args[1].as_int().unwrap_or(0);

                        if w <= 0 || h <= 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            )));
                        }

                        let img = Image::new_mutable(w, h);
                        let id = heap.alloc_instance("javax/microedition/lcdui/Image");
                        context.images.insert(id, img);
                        return Some(Ok(Some(JavaValue::Object(Some(id)))));
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                _ => {}
            }
        }

        if cls == "com/nokia/mid/ui/DirectGraphics"
            || cls.ends_with("/DirectGraphics")
            || cls.ends_with("/DirectGraphicsImpl")
            || class_loader.is_instance_of(&cls, "com/nokia/mid/ui/DirectGraphics")
        {
            if method_name == "getNativePixelFormat" {
                return Some(Ok(Some(JavaValue::Int(4444)))); // DirectGraphics::TYPE_USHORT_4444_ARGB
            }

            let dg_id = receiver.unwrap_or(ObjectId(0));
            let g_id = context
                .dg_to_graphics
                .get(&dg_id)
                .copied()
                .unwrap_or(ObjectId(0));
            context.get_or_create_graphics(g_id, GraphicsTarget::Display);
            let target = context
                .graphics_contexts
                .get(&g_id)
                .map(|gc| gc.target)
                .unwrap_or(GraphicsTarget::Display);

            match method_name {
                "setARGBColor" => {
                    let argb = args[0].as_int().unwrap_or(0);
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.set_color_argb(argb);
                    }
                    return Some(Ok(None));
                }
                "drawPixels" => {
                    context.draw_pixels_count = context.draw_pixels_count.wrapping_add(1);
                    // drawPixels(int[] or short[], boolean transparency, int offset, int scanlength, int x, int y, int width, int height, int manipulation, int format)
                    let arr_id = match args[0].as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };
                    let transparency = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                    let offset = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let scanlength = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let x = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(5).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let width = args.get(6).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let height = args.get(7).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let manipulation = args.get(8).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let format = args.get(9).and_then(|v| v.as_int().ok()).unwrap_or(1);

                    if offset < 0 {
                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }
                    if width <= 0 || height <= 0 {
                        return Some(Ok(None));
                    }
                    let rot = manipulation & 0x1FFF;
                    let allowed_rot = rot == 0 || rot == 90 || rot == 180 || rot == 270;
                    let flags = manipulation & !0x1FFF;
                    let allowed_flags = (flags & !(0x2000 | 0x4000)) == 0;
                    if !allowed_rot || !allowed_flags {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Some(Err(format!(
                            "EXC:java/lang/IllegalArgumentException:{}",
                            exc.0
                        )));
                    }

                    let arr_obj = heap.get(arr_id).cloned();
                    match arr_obj {
                        Some(ObjectData::Array(ArrayData::Int(ref i_vec))) => {
                            let norm_format = match format {
                                DirectGraphics::TYPE_INT_8888_ARGB | 1 => {
                                    DirectGraphics::TYPE_INT_8888_ARGB
                                }
                                DirectGraphics::TYPE_INT_888_RGB | 6 => {
                                    DirectGraphics::TYPE_INT_888_RGB
                                }
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    )));
                                }
                            };
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                DirectGraphics::draw_pixels_int(
                                    &g_copy,
                                    buf,
                                    i_vec,
                                    transparency,
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    manipulation,
                                    norm_format,
                                );
                            });
                        }
                        Some(ObjectData::Array(ArrayData::Short(ref s_vec))) => {
                            let norm_format = match format {
                                DirectGraphics::TYPE_USHORT_4444_ARGB | 2 => {
                                    DirectGraphics::TYPE_USHORT_4444_ARGB
                                }
                                DirectGraphics::TYPE_USHORT_565_RGB | 3 => {
                                    DirectGraphics::TYPE_USHORT_565_RGB
                                }
                                DirectGraphics::TYPE_USHORT_444_RGB | 4 => {
                                    DirectGraphics::TYPE_USHORT_444_RGB
                                }
                                DirectGraphics::TYPE_USHORT_1555_ARGB | 5 => {
                                    DirectGraphics::TYPE_USHORT_1555_ARGB
                                }
                                DirectGraphics::TYPE_USHORT_555_RGB => {
                                    DirectGraphics::TYPE_USHORT_555_RGB
                                }
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    )));
                                }
                            };
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                DirectGraphics::draw_pixels_short(
                                    &g_copy,
                                    buf,
                                    s_vec,
                                    transparency,
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    manipulation,
                                    norm_format,
                                );
                            });
                        }
                        Some(ObjectData::Array(ArrayData::Byte(ref b_vec))) => {
                            match format {
                                DirectGraphics::TYPE_BYTE_1_GRAY
                                | DirectGraphics::TYPE_BYTE_1_GRAY_VERTICAL
                                | DirectGraphics::TYPE_BYTE_2_GRAY
                                | DirectGraphics::TYPE_BYTE_4_GRAY
                                | DirectGraphics::TYPE_BYTE_8_GRAY
                                | DirectGraphics::TYPE_BYTE_332_RGB => {}
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    )));
                                }
                            }
                            let norm_format = format;
                            let mask_vec = match args[1].as_object().ok().flatten() {
                                Some(mask_id) => {
                                    if let Some(ObjectData::Array(ArrayData::Byte(ref m))) =
                                        heap.get(mask_id)
                                    {
                                        Some(m.clone())
                                    } else {
                                        None
                                    }
                                }
                                None => None,
                            };
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                DirectGraphics::draw_pixels_byte(
                                    &g_copy,
                                    buf,
                                    b_vec,
                                    mask_vec.as_deref(),
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    manipulation,
                                    norm_format,
                                );
                            });
                        }
                        _ => {}
                    }
                    return Some(Ok(None));
                }
                "getPixels" => {
                    let arr_id = match args[0].as_object().ok().flatten() {
                        Some(id) => id,
                        None => return Some(Ok(None)),
                    };
                    let offset = args[1].as_int().unwrap_or(0);
                    let scanlength = args[2].as_int().unwrap_or(0);
                    let x = args[3].as_int().unwrap_or(0);
                    let y = args[4].as_int().unwrap_or(0);
                    let width = args[5].as_int().unwrap_or(0);
                    let height = args[6].as_int().unwrap_or(0);
                    let format = args[7].as_int().unwrap_or(1);

                    if offset < 0 {
                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }
                    if width <= 0 || height <= 0 {
                        return Some(Ok(None));
                    }

                    let g_copy = match context.graphics_contexts.get(&g_id) {
                        Some(gc) => gc.graphics.clone(),
                        None => return Some(Ok(None)),
                    };

                    match heap.get_mut(arr_id) {
                        Some(ObjectData::Array(ArrayData::Int(ref mut i_vec))) => {
                            let norm_format = match format {
                                DirectGraphics::TYPE_INT_8888_ARGB | 1 => {
                                    DirectGraphics::TYPE_INT_8888_ARGB
                                }
                                DirectGraphics::TYPE_INT_888_RGB | 6 => {
                                    DirectGraphics::TYPE_INT_888_RGB
                                }
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    )));
                                }
                            };
                            let req_len = ((offset + (height - 1) * scanlength + width).max(0)) as usize;
                            if i_vec.len() < req_len {
                                i_vec.resize(req_len, 0);
                            }
                            with_graphics_target_ref(context, target, |buf| {
                                DirectGraphics::get_pixels_int(
                                    &g_copy,
                                    buf,
                                    i_vec,
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    norm_format,
                                );
                            });
                        }
                        Some(ObjectData::Array(ArrayData::Short(ref mut s_vec))) => {
                            let norm_format = match format {
                                DirectGraphics::TYPE_USHORT_4444_ARGB | 2 => {
                                    DirectGraphics::TYPE_USHORT_4444_ARGB
                                }
                                DirectGraphics::TYPE_USHORT_565_RGB | 3 => {
                                    DirectGraphics::TYPE_USHORT_565_RGB
                                }
                                DirectGraphics::TYPE_USHORT_444_RGB | 4 => {
                                    DirectGraphics::TYPE_USHORT_444_RGB
                                }
                                DirectGraphics::TYPE_USHORT_1555_ARGB | 5 => {
                                    DirectGraphics::TYPE_USHORT_1555_ARGB
                                }
                                DirectGraphics::TYPE_USHORT_555_RGB => {
                                    DirectGraphics::TYPE_USHORT_555_RGB
                                }
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    )));
                                }
                            };
                            let req_len = ((offset + (height - 1) * scanlength + width).max(0)) as usize;
                            if s_vec.len() < req_len {
                                s_vec.resize(req_len, 0);
                            }
                            with_graphics_target_ref(context, target, |buf| {
                                DirectGraphics::get_pixels_short(
                                    &g_copy,
                                    buf,
                                    s_vec,
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    norm_format,
                                );
                            });
                        }
                        Some(ObjectData::Array(ArrayData::Byte(ref mut b_vec))) => {
                            match format {
                                DirectGraphics::TYPE_BYTE_1_GRAY
                                | DirectGraphics::TYPE_BYTE_1_GRAY_VERTICAL
                                | DirectGraphics::TYPE_BYTE_2_GRAY
                                | DirectGraphics::TYPE_BYTE_4_GRAY
                                | DirectGraphics::TYPE_BYTE_8_GRAY
                                | DirectGraphics::TYPE_BYTE_332_RGB => {}
                                _ => {
                                    let exc =
                                        heap.alloc_instance("java/lang/IllegalArgumentException");
                                    return Some(Err(format!(
                                        "EXC:java/lang/IllegalArgumentException:{}",
                                        exc.0
                                    )));
                                }
                            }
                            let norm_format = format;
                            with_graphics_target_ref(context, target, |buf| {
                                DirectGraphics::get_pixels_byte(
                                    &g_copy, buf, b_vec, offset, scanlength, x, y, width,
                                    height, norm_format,
                                );
                            });
                        }
                        _ => {}
                    }
                    return Some(Ok(None));
                }
                "drawImage" => {
                    let img_id = match args[0].as_object().ok().flatten() {
                        Some(id) => id,
                        None => return Some(Ok(None)),
                    };
                    let x = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let anchor = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let manipulation = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let rot = manipulation & 0x1FFF;
                    let allowed_rot = rot == 0 || rot == 90 || rot == 180 || rot == 270;
                    let flags = manipulation & !0x1FFF;
                    let allowed_flags = (flags & !(0x2000 | 0x4000)) == 0;
                    if !allowed_rot || !allowed_flags {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                    }

                    let src_img = if let Some(img) = context.images.get(&img_id) {
                        img.clone()
                    } else {
                        Image::new_immutable(1, 1, vec![0])
                    };
                    if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let g_copy = gc.graphics.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            DirectGraphics::draw_image(
                                &g_copy,
                                buf,
                                &src_img,
                                x,
                                y,
                                anchor,
                                manipulation,
                            );
                        });
                    }
                    return Some(Ok(None));
                }
                "fillPolygon" => {
                    let x_arr_id = match args[0].as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };
                    let x_off = args[1].as_int().unwrap_or(0);
                    let y_arr_id = match args[2].as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };
                    let y_off = args[3].as_int().unwrap_or(0);
                    let n_pts = args[4].as_int().unwrap_or(0);
                    let argb = args[5].as_int().unwrap_or(0);

                    if n_pts < 0 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                    }
                    if x_off < 0 || y_off < 0 {
                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }
                    let x_pts: Vec<i32> = match heap.get(x_arr_id).and_then(|o| o.as_array()) {
                        Some(ArrayData::Int(v)) => {
                            let end = x_off as usize + n_pts as usize;
                            if end > v.len() {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Some(Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                )));
                            }
                            v[x_off as usize..end].to_vec()
                        }
                        _ => {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            )));
                        }
                    };
                    let y_pts: Vec<i32> = match heap.get(y_arr_id).and_then(|o| o.as_array()) {
                        Some(ArrayData::Int(v)) => {
                            let end = y_off as usize + n_pts as usize;
                            if end > v.len() {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Some(Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                )));
                            }
                            v[y_off as usize..end].to_vec()
                        }
                        _ => {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            )));
                        }
                    };

                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        DirectGraphics::fill_polygon(
                            &g_copy,
                            buf,
                            &x_pts,
                            &y_pts,
                            n_pts as usize,
                            argb,
                        );
                    });
                    return Some(Ok(None));
                }
                "drawPolygon" => {
                    let x_arr_id = match args[0].as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };
                    let x_off = args[1].as_int().unwrap_or(0);
                    let y_arr_id = match args[2].as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };
                    let y_off = args[3].as_int().unwrap_or(0);
                    let n_pts = args[4].as_int().unwrap_or(0);
                    let argb = args[5].as_int().unwrap_or(0);

                    if n_pts < 0 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                    }
                    if x_off < 0 || y_off < 0 {
                        let exc = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                        return Some(Err(format!(
                            "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                            exc.0
                        )));
                    }
                    let x_pts: Vec<i32> = match heap.get(x_arr_id).and_then(|o| o.as_array()) {
                        Some(ArrayData::Int(v)) => {
                            let end = x_off as usize + n_pts as usize;
                            if end > v.len() {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Some(Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                )));
                            }
                            v[x_off as usize..end].to_vec()
                        }
                        _ => {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            )));
                        }
                    };
                    let y_pts: Vec<i32> = match heap.get(y_arr_id).and_then(|o| o.as_array()) {
                        Some(ArrayData::Int(v)) => {
                            let end = y_off as usize + n_pts as usize;
                            if end > v.len() {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Some(Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                )));
                            }
                            v[y_off as usize..end].to_vec()
                        }
                        _ => {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            )));
                        }
                    };

                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        DirectGraphics::draw_polygon(
                            &g_copy,
                            buf,
                            &x_pts,
                            &y_pts,
                            n_pts as usize,
                            argb,
                        );
                    });
                    return Some(Ok(None));
                }
                "fillTriangle" | "drawTriangle" => {
                    let x1 = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y1 = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let x2 = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y2 = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let x3 = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y3 = args.get(5).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let argb = args.get(6).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let xs = [x1, x2, x3];
                    let ys = [y1, y2, y3];
                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        if method_name == "fillTriangle" {
                            DirectGraphics::fill_polygon(&g_copy, buf, &xs, &ys, 3, argb);
                        } else {
                            DirectGraphics::draw_polygon(&g_copy, buf, &xs, &ys, 3, argb);
                        }
                    });
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        // 24. Nokia DeviceControl
        if cls == "com/nokia/mid/ui/DeviceControl" {
            match method_name {
                "startVibra" => {
                    context.vibration_active = true;
                    return Some(Ok(None));
                }
                "stopVibra" => {
                    context.vibration_active = false;
                    return Some(Ok(None));
                }
                "setLights" => {
                    let lvl = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(100);
                    context.lights_level = lvl;
                    return Some(Ok(None));
                }
                "flashLights" => return Some(Ok(None)),
                _ => {}
            }
        }

        // Nokia Sound
        if cls == "com/nokia/mid/sound/Sound"
            || class_loader.is_instance_of(&cls, "com/nokia/mid/sound/Sound")
        {
            match method_name {
                "<init>" | "init" => {
                    if let Some(r) = receiver {
                        if !args.is_empty() {
                            if let Some(arr_id) = args[0].as_object().ok().flatten() {
                                if let Some(ObjectData::Array(ArrayData::Byte(ref b))) =
                                    heap.get(arr_id)
                                {
                                    let bytes: Vec<u8> = b.iter().map(|&x| x as u8).collect();
                                    let fmt_type = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                                    let content_type = if fmt_type == 1
                                        || (bytes.len() >= 3
                                            && bytes[0] == 0x02
                                            && bytes[1] == 0x4A
                                            && bytes[2] == 0x3A)
                                    {
                                        "audio/x-nokia-ott"
                                    } else if bytes.starts_with(b"MMMD") {
                                        "audio/x-smaf"
                                    } else if bytes.starts_with(b"MThd")
                                        || (bytes.len() >= 12
                                            && &bytes[0..4] == b"RIFF"
                                            && &bytes[8..12] == b"RMID")
                                    {
                                        "audio/midi"
                                    } else if fmt_type == 5 || bytes.starts_with(b"RIFF") {
                                        "audio/wav"
                                    } else if bytes.starts_with(b"#!AMR\n") {
                                        "audio/amr"
                                    } else if bytes.starts_with(b".snd") {
                                        "audio/basic"
                                    } else {
                                        "audio/midi"
                                    };
                                    let (_, mut player) = context.alloc_player(content_type, bytes);
                                    if !player.media_data.is_empty() {
                                        if let Some(cached) =
                                            context.media_blob_cache.get(&player.media_hash)
                                        {
                                            player.media_data = Arc::clone(cached);
                                        } else {
                                            context.cache_media_blob(
                                                player.media_hash,
                                                Arc::clone(&player.media_data),
                                            );
                                        }
                                    }
                                    context.players.insert(r, player);
                                }
                            } else if let Ok(freq) = args[0].as_int() {
                                let dur = args
                                    .get(1)
                                    .and_then(|v| v.as_long().ok().or_else(|| v.as_int().ok().map(|i| i as i64)))
                                    .unwrap_or(200) as i32;
                                context.players.remove(&r);
                                heap.set_field(r, "freq", JavaValue::Int(freq));
                                heap.set_field(r, "duration", JavaValue::Int(dur));
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "play" => {
                    context.audio_api_invoked = true;
                    let loop_count = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            let loops = if loop_count <= 0 { -1 } else { loop_count };
                            player.set_loop_count(loops);
                            player.start(&mut context.audio);
                        } else {
                            let freq = heap.get_field(r, "freq").as_int().unwrap_or(0);
                            let dur = heap.get_field(r, "duration").as_int().unwrap_or(0);
                            if freq > 0 && dur > 0 {
                                let note =
                                    (69.0 + 12.0 * ((freq as f32) / 440.0).log2()).round() as i32;
                                context.audio.synthesize_tone(note.clamp(0, 127), dur, 80);
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "stop" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.stop();
                        }
                    }
                    return Some(Ok(None));
                }
                "resume" => {
                    context.audio_api_invoked = true;
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.start(&mut context.audio);
                        }
                    }
                    return Some(Ok(None));
                }
                "getState" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get(&r) {
                            if player.state == crate::media::manager::STATE_STARTED {
                                return Some(Ok(Some(JavaValue::Int(0)))); // SOUND_PLAYING
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(1)))); // SOUND_STOPPED
                }
                "setGain" => {
                    let gain = args.first().and_then(|v| v.as_int().ok()).unwrap_or(255).clamp(0, 255);
                    let scaled_vol = (gain * 100) / 255;
                    if let Some(r) = receiver {
                        heap.set_field(r, "gain", JavaValue::Int(gain));
                        if let Some(player) = context.players.get_mut(&r) {
                            player.set_volume(scaled_vol);
                        }
                    }
                    return Some(Ok(None));
                }
                "getGain" => {
                    let gain = receiver
                        .map(|r| heap.get_field(r, "gain").as_int().unwrap_or(255))
                        .unwrap_or(255);
                    return Some(Ok(Some(JavaValue::Int(gain))));
                }
                "release" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.close();
                        }
                    }
                    return Some(Ok(None));
                }
                "getConcurrentSoundCount" => return Some(Ok(Some(JavaValue::Int(1)))),
                "getSupportedFormats" => {
                    // FORMAT_TONE = 1, FORMAT_WAV = 5
                    let arr = heap.alloc_array(ArrayData::Int(vec![1, 5]));
                    return Some(Ok(Some(JavaValue::Object(Some(arr)))));
                }
                "setSoundListener" => {
                    if let (Some(r), Some(listener)) = (receiver, args.first()) {
                        heap.set_field(r, "soundListener", *listener);
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "com/samsung/util/AudioClip" {
            match method_name {
                "<init>" => {
                    if let Some(r) = receiver {
                        let clip_type = args.first().and_then(|v| v.as_int().ok()).unwrap_or(3);
                        let mut bytes = Vec::new();
                        let mut source_jar_path: Option<String> = None;
                        if let Some(arg1_id) = args.get(1).and_then(|v| v.as_object().ok()).flatten()
                        {
                            if let Some(filename) = heap.get_string_utf8(arg1_id) {
                                if let Some(ref jar) = context.jar {
                                    let norm = Self::normalize_jar_resource_path(
                                        filename.trim_start_matches('/'),
                                    );
                                    if let Some(data) = jar.get_entry(&norm) {
                                        bytes = data.to_vec();
                                        source_jar_path = Some(norm);
                                    }
                                }
                            } else if let Some(ObjectData::Array(ArrayData::Byte(b))) =
                                heap.get(arg1_id)
                            {
                                let off = args
                                    .get(2)
                                    .and_then(|v| v.as_int().ok())
                                    .unwrap_or(0)
                                    .max(0) as usize;
                                let len = args
                                    .get(3)
                                    .and_then(|v| v.as_int().ok())
                                    .unwrap_or(b.len() as i32)
                                    .max(0) as usize;
                                let start = off.min(b.len());
                                let end = start.saturating_add(len).min(b.len());
                                bytes = b[start..end].iter().map(|&x| x as u8).collect();
                            }
                        }
                        let content_type = if bytes.starts_with(b"MMMD") {
                            "audio/x-smaf"
                        } else if bytes.starts_with(b"MThd")
                            || (bytes.starts_with(b"RIFF")
                                && bytes.len() >= 12
                                && &bytes[8..12] == b"RMID")
                        {
                            "audio/midi"
                        } else if bytes.starts_with(b"RIFF") {
                            "audio/wav"
                        } else if bytes.starts_with(b"#!AMR\n") {
                            "audio/amr"
                        } else if bytes.starts_with(b".snd") {
                            "audio/basic"
                        } else if clip_type == 1 {
                            "audio/x-smaf"
                        } else if clip_type == 2 {
                            "audio/mpeg"
                        } else {
                            "audio/midi"
                        };
                        let (_, mut player) = context.alloc_player(content_type, bytes);
                        player.media_source_jar_path = source_jar_path;
                        if !player.media_data.is_empty() {
                            if let Some(cached) = context.media_blob_cache.get(&player.media_hash) {
                                player.media_data = Arc::clone(cached);
                            } else {
                                context.cache_media_blob(
                                    player.media_hash,
                                    Arc::clone(&player.media_data),
                                );
                            }
                        }
                        context.players.insert(r, player);
                    }
                    return Some(Ok(None));
                }
                "play" => {
                    context.audio_api_invoked = true;
                    let lp = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    let vol = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(5);
                    let scaled_vol = if vol <= 5 {
                        (vol * 20).clamp(0, 100)
                    } else {
                        vol.clamp(0, 100)
                    };
                    if let Some(r) = receiver {
                        let audio = &mut context.audio;
                        if let Some(player) = context.players.get_mut(&r) {
                            player.set_loop_count(if lp == 0 { -1 } else { lp });
                            player.set_volume(scaled_vol);
                            player.start(audio);
                        }
                    }
                    return Some(Ok(None));
                }
                "stop" | "pause" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.stop();
                        }
                    }
                    return Some(Ok(None));
                }
                "resume" => {
                    if let Some(r) = receiver {
                        let audio = &mut context.audio;
                        if let Some(player) = context.players.get_mut(&r) {
                            player.start(audio);
                        }
                    }
                    return Some(Ok(None));
                }
                "isSupported" => return Some(Ok(Some(JavaValue::Int(1)))),
                _ => {}
            }
        }

        if cls == "com/samsung/util/LCDLight" {
            match method_name {
                "isSupported" => return Some(Ok(Some(JavaValue::Int(1)))),
                "on" | "off" => return Some(Ok(None)),
                _ => {}
            }
        }

        if cls == "com/samsung/util/Vibration" {
            match method_name {
                "<init>" | "start" | "stop" => return Some(Ok(None)),
                "isSupported" => return Some(Ok(Some(JavaValue::Int(1)))),
                _ => {}
            }
        }

        if cls.starts_with("com/nokia/mid/m3d/") {
            match method_name {
                "createInstance" => {
                    let m_id = heap.alloc_instance("com/nokia/mid/m3d/M3D");
                    return Some(Ok(Some(JavaValue::Object(Some(m_id)))));
                }
                "enable" => {
                    if let (Some(r), Some(flag)) = (receiver, args.first().and_then(|v| v.as_int().ok())) {
                        let cur = heap.get_field(r, "enabledFlags").as_int().unwrap_or(0);
                        heap.set_field(r, "enabledFlags", JavaValue::Int(cur | flag));
                    }
                    return Some(Ok(None));
                }
                "disable" => {
                    if let (Some(r), Some(flag)) = (receiver, args.first().and_then(|v| v.as_int().ok())) {
                        let cur = heap.get_field(r, "enabledFlags").as_int().unwrap_or(0);
                        heap.set_field(r, "enabledFlags", JavaValue::Int(cur & !flag));
                    }
                    return Some(Ok(None));
                }
                "enableClientState" => {
                    if let (Some(r), Some(flag)) = (receiver, args.first().and_then(|v| v.as_int().ok())) {
                        let cur = heap.get_field(r, "clientStateFlags").as_int().unwrap_or(0);
                        heap.set_field(r, "clientStateFlags", JavaValue::Int(cur | flag));
                    }
                    return Some(Ok(None));
                }
                "disableClientState" => {
                    if let (Some(r), Some(flag)) = (receiver, args.first().and_then(|v| v.as_int().ok())) {
                        let cur = heap.get_field(r, "clientStateFlags").as_int().unwrap_or(0);
                        heap.set_field(r, "clientStateFlags", JavaValue::Int(cur & !flag));
                    }
                    return Some(Ok(None));
                }
                "matrixMode" => {
                    if let (Some(r), Some(mode)) = (receiver, args.first()) {
                        heap.set_field(r, "matrixMode", *mode);
                    }
                    return Some(Ok(None));
                }
                "<init>" | "setupCamera" | "setTexture" | "render" | "bindTarget"
                | "releaseTarget" | "clear" | "loadIdentity" | "pushMatrix" | "popMatrix"
                | "scale" | "scalexi" | "translate" | "translatexi" | "rotate" | "rotatexi"
                | "frustum" | "frustumxi" | "ortho" | "viewport" | "cullFace" | "setupBuffers"
                | "vertexPointer" | "vertexPointerub" | "colorPointer" | "texCoordPointer"
                | "texCoordPointerub" | "drawElements" | "drawElementsub" | "drawArrays"
                | "bindTexture" | "color4ub" | "clearColor" | "clearColor4ub" | "blit" => {
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "com/nokia/mid/ui/orientation/Orientation" {
            match method_name {
                "setAppOrientation" => return Some(Ok(None)),
                "getAppOrientation" => return Some(Ok(Some(JavaValue::Int(0)))),
                _ => {}
            }
        }

        if cls == "com/sprintpcs/util/Muglet" {
            match method_name {
                "getMuglet" => {
                    let m_id = heap.alloc_instance("com/sprintpcs/util/Muglet");
                    return Some(Ok(Some(JavaValue::Object(Some(m_id)))));
                }
                "getURI" | "getReferringURI" | "getMediaType" => {
                    let s = heap.alloc_string("");
                    return Some(Ok(Some(JavaValue::Object(Some(s)))));
                }
                _ => {}
            }
        }

        if cls == "com/siemens/mp/game/MelodyComposer" {
            match method_name {
                "<init>" => {
                    if let Some(r) = receiver {
                        heap.set_field(r, "bpm", JavaValue::Int(120));
                        heap.set_field(r, "noteCount", JavaValue::Int(0));
                    }
                    return Some(Ok(None));
                }
                "setBPM" => {
                    if let (Some(r), Some(bpm)) = (receiver, args.first().and_then(|v| v.as_int().ok())) {
                        heap.set_field(r, "bpm", JavaValue::Int(bpm.max(1)));
                    }
                    return Some(Ok(None));
                }
                "appendNote" => {
                    if let Some(r) = receiver {
                        let cnt = heap.get_field(r, "noteCount").as_int().unwrap_or(0);
                        heap.set_field(r, "noteCount", JavaValue::Int(cnt + 1));
                    }
                    return Some(Ok(None));
                }
                "resetMelody" => {
                    if let Some(r) = receiver {
                        heap.set_field(r, "noteCount", JavaValue::Int(0));
                    }
                    return Some(Ok(None));
                }
                "length" => {
                    let cnt = receiver
                        .map(|r| heap.get_field(r, "noteCount").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(cnt))));
                }
                "getMelody" => {
                    let m = heap.alloc_instance("com/siemens/mp/game/Melody");
                    return Some(Ok(Some(JavaValue::Object(Some(m)))));
                }
                _ => {}
            }
        }

        if cls == "com/siemens/mp/io/File" {
            match method_name {
                "<init>" => {
                    if let Some(r) = receiver {
                        heap.set_field(r, "pos", JavaValue::Int(0));
                    }
                    return Some(Ok(None));
                }
                "open" => {
                    let name = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_else(|| "siemens_file".to_string());
                    let store_name = format!("__siemens_file_{}", name);
                    let _ = context.rms.open(&store_name, true);
                    if let Some(r) = receiver {
                        let s_id = heap.alloc_string(&store_name);
                        heap.set_field(r, "storeName", JavaValue::Object(Some(s_id)));
                        heap.set_field(r, "pos", JavaValue::Int(0));
                    }
                    return Some(Ok(Some(JavaValue::Int(1))));
                }
                "write" => {
                    // write(int fileDescriptor, byte[] buf, int offset, int numBytes)
                    let store_name = receiver
                        .and_then(|r| heap.get_field(r, "storeName").as_object().ok().flatten())
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_else(|| "__siemens_file_default".to_string());
                    let buf_id = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    let off = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let len = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let mut written = 0i32;
                    if let Some(bid) = buf_id {
                        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(bid) {
                            let end = (off + len).min(b.len());
                            if off <= end {
                                let slice: Vec<u8> = b[off..end].iter().map(|&x| x as u8).collect();
                                written = slice.len() as i32;
                                if let Ok(store) = context.rms.open(&store_name, true) {
                                    if store.get_num_records() == 0 {
                                        let _ = store.add_record(&slice);
                                    } else {
                                        let _ = store.set_record(1, &slice);
                                    }
                                }
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(written))));
                }
                "read" => {
                    let store_name = receiver
                        .and_then(|r| heap.get_field(r, "storeName").as_object().ok().flatten())
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_else(|| "__siemens_file_default".to_string());
                    let buf_id = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    let off = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let len = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let data = context
                        .rms
                        .open(&store_name, false)
                        .ok()
                        .and_then(|s| s.get_record(1).map(|d| d.to_vec()))
                        .unwrap_or_default();
                    let mut nread = 0i32;
                    if let Some(bid) = buf_id {
                        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get_mut(bid) {
                            let avail = data.len().min(len).min(b.len().saturating_sub(off));
                            for i in 0..avail {
                                b[off + i] = data[i] as i8;
                            }
                            nread = avail as i32;
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(nread))));
                }
                "length" => {
                    let store_name = receiver
                        .and_then(|r| heap.get_field(r, "storeName").as_object().ok().flatten())
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_else(|| "__siemens_file_default".to_string());
                    let sz = context
                        .rms
                        .open(&store_name, false)
                        .ok()
                        .and_then(|s| s.get_record(1).map(|d| d.len() as i32))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(sz))));
                }
                "seek" => {
                    let pos = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0);
                    if let Some(r) = receiver {
                        heap.set_field(r, "pos", JavaValue::Int(pos));
                    }
                    return Some(Ok(Some(JavaValue::Int(pos))));
                }
                "close" => {
                    if let Some(r) = receiver {
                        heap.set_field(r, "pos", JavaValue::Int(0));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "exists" => {
                    let name = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let store_name = format!("__siemens_file_{}", name);
                    let ok = context.rms.open(&store_name, false).is_ok();
                    return Some(Ok(Some(JavaValue::Int(if ok { 1 } else { -1 }))));
                }
                "delete" => {
                    let name = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let store_name = format!("__siemens_file_{}", name);
                    let _ = context.rms.delete(&store_name);
                    return Some(Ok(Some(JavaValue::Int(1))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/location/Criteria" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "horizontalAccuracy", JavaValue::Int(0));
                    heap.set_field(r, "verticalAccuracy", JavaValue::Int(0));
                    heap.set_field(r, "costAllowed", JavaValue::Int(1));
                    heap.set_field(r, "powerConsumption", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "setHorizontalAccuracy" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "horizontalAccuracy", *v);
                    }
                    return Some(Ok(None));
                }
                "getHorizontalAccuracy" => {
                    return Some(Ok(Some(heap.get_field(r, "horizontalAccuracy"))));
                }
                "setVerticalAccuracy" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "verticalAccuracy", *v);
                    }
                    return Some(Ok(None));
                }
                "getVerticalAccuracy" => {
                    return Some(Ok(Some(heap.get_field(r, "verticalAccuracy"))));
                }
                "setCostAllowed" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "costAllowed", *v);
                    }
                    return Some(Ok(None));
                }
                "isAllowedToCost" => {
                    return Some(Ok(Some(heap.get_field(r, "costAllowed"))));
                }
                "setPreferredPowerConsumption" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "powerConsumption", *v);
                    }
                    return Some(Ok(None));
                }
                "getPreferredPowerConsumption" => {
                    return Some(Ok(Some(heap.get_field(r, "powerConsumption"))));
                }
                "setAltitudeRequired" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "altitudeRequired", *v);
                    }
                    return Some(Ok(None));
                }
                "isAltitudeRequired" => {
                    return Some(Ok(Some(heap.get_field(r, "altitudeRequired"))));
                }
                "setSpeedAndCourseRequired" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "speedRequired", *v);
                    }
                    return Some(Ok(None));
                }
                "isSpeedAndCourseRequired" => {
                    return Some(Ok(Some(heap.get_field(r, "speedRequired"))));
                }
                "setAddressInfoRequired" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "addressRequired", *v);
                    }
                    return Some(Ok(None));
                }
                "isAddressInfoRequired" => {
                    return Some(Ok(Some(heap.get_field(r, "addressRequired"))));
                }
                "setPreferredResponseTime" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "responseTime", *v);
                    }
                    return Some(Ok(None));
                }
                "getPreferredResponseTime" => {
                    return Some(Ok(Some(heap.get_field(r, "responseTime"))));
                }
                _ => {}
            }
        }

        if cls == "org/xml/sax/helpers/DefaultHandler"
            || class_loader.is_instance_of(&cls, "org/xml/sax/helpers/DefaultHandler")
        {
            match method_name {
                // SPEC-NOOP: SAX2 DefaultHandler base constructor and default empty callbacks
                "<init>" | "startDocument" | "endDocument" | "startElement" | "endElement"
                | "characters" | "ignorableWhitespace" | "processingInstruction"
                | "setDocumentLocator" | "warning" | "error" | "fatalError" => {
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "com/siemens/mp/media/Manager" {
            match method_name {
                "createPlayer" => {
                    let p_id = heap.alloc_instance("com/siemens/mp/media/Player");
                    return Some(Ok(Some(JavaValue::Object(Some(p_id)))));
                }
                "getSupportedContentTypes" | "getSupportedProtocols" => {
                    let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
                    return Some(Ok(Some(JavaValue::Object(Some(arr)))));
                }
                "playTone" => {
                    context.audio_api_invoked = true;
                    let note = args.first().and_then(|v| v.as_int().ok()).unwrap_or(60);
                    let dur = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(200);
                    let vol = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(80);
                    if dur > 0 {
                        context
                            .audio
                            .synthesize_tone(note.clamp(0, 127), dur, vol.clamp(0, 100));
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "com/siemens/mp/media/Player" {
            match method_name {
                "realize" | "prefetch" | "start" | "stop" | "deallocate" | "close"
                | "setLoopCount" | "addPlayerListener" | "removePlayerListener" => {
                    return Some(Ok(None));
                }
                "getState" => return Some(Ok(Some(JavaValue::Int(300)))),
                "getDuration" | "getMediaTime" | "setMediaTime" => {
                    return Some(Ok(Some(JavaValue::Long(0))));
                }
                "getControl" => return Some(Ok(Some(JavaValue::NULL))),
                "getControls" => {
                    let arr = heap.alloc_array(ArrayData::Reference(Vec::new()));
                    return Some(Ok(Some(JavaValue::Object(Some(arr)))));
                }
                _ => {}
            }
        }

        if cls == "mmpp/media/MediaPlayer" {
            match method_name {
                "setMediaLocation" => {
                    if let (Some(r), Some(arg0_id)) =
                        (receiver, args.first().and_then(|v| v.as_object().ok()).flatten())
                    {
                        if let Some(loc) = heap.get_string_utf8(arg0_id) {
                            let stripped = loc
                                .trim_start_matches("resource:")
                                .trim_start_matches('/')
                                .to_string();
                            let norm = Self::normalize_jar_resource_path(&stripped);
                            let bytes = context
                                .jar
                                .as_ref()
                                .and_then(|j| j.get_entry(&norm))
                                .map(|d| d.to_vec())
                                .unwrap_or_default();
                            if !bytes.is_empty() {
                                let ct = if bytes.starts_with(b"MMMD") {
                                    "audio/x-smaf"
                                } else if bytes.starts_with(b"RIFF") {
                                    "audio/wav"
                                } else if bytes.starts_with(b"#!AMR\n") {
                                    "audio/amr"
                                } else {
                                    "audio/midi"
                                };
                                let (_, mut player) = context.alloc_player(ct, bytes);
                                player.media_source_jar_path = Some(norm);
                                if !player.media_data.is_empty() {
                                    if let Some(cached) =
                                        context.media_blob_cache.get(&player.media_hash)
                                    {
                                        player.media_data = Arc::clone(cached);
                                    } else {
                                        context.cache_media_blob(
                                            player.media_hash,
                                            Arc::clone(&player.media_data),
                                        );
                                    }
                                }
                                context.players.insert(r, player);
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "start" | "resume" => {
                    context.audio_api_invoked = true;
                    if let Some(r) = receiver {
                        let audio = &mut context.audio;
                        if let Some(player) = context.players.get_mut(&r) {
                            player.start(audio);
                        }
                    }
                    return Some(Ok(None));
                }
                "stop" | "pause" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.stop();
                        }
                    }
                    return Some(Ok(None));
                }
                "close" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.close();
                        }
                    }
                    return Some(Ok(None));
                }
                "setLoopCount" => {
                    let lp = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.set_loop_count(if lp == 0 { -1 } else { lp });
                        }
                    }
                    return Some(Ok(None));
                }
                "setVolume" => {
                    let vol = args.first().and_then(|v| v.as_int().ok()).unwrap_or(100);
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.set_volume(vol.clamp(0, 100));
                        }
                    }
                    return Some(Ok(None));
                }
                "getState" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get(&r) {
                            let st = if player.state == crate::media::manager::STATE_STARTED {
                                1
                            } else {
                                0
                            };
                            return Some(Ok(Some(JavaValue::Int(st))));
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "<init>" => return Some(Ok(None)),
                _ => {}
            }
        }

        // 25. MMAPI (Media)
        if cls == "javax/microedition/media/Manager" {
            match method_name {
                "createPlayer" => {
                    let mut media_bytes = Vec::new();
                    let mut content_type = "audio/midi".to_string();
                    let mut source_jar_path: Option<String> = None;

                    if !args.is_empty() {
                        if let Some(arg0_id) = args[0].as_object().ok().flatten() {
                            if let Some(s) = heap.get_string_utf8(arg0_id) {
                                // Manager.createPlayer(String locator)
                                content_type = s.clone();
                                if let Some(ref jar) = context.jar {
                                    let stripped = s
                                        .trim_start_matches("resource:")
                                        .trim_start_matches("jar:")
                                        .trim_start_matches("file://")
                                        .trim_start_matches('/');
                                    let norm = Self::normalize_jar_resource_path(stripped);
                                    if let Some(entry_data) = jar.get_entry(&norm) {
                                        media_bytes = entry_data.to_vec();
                                        source_jar_path = Some(norm);
                                    }
                                }
                            } else {
                                // Manager.createPlayer(InputStream stream, String type)
                                let mut cur_stream = arg0_id;
                                for _ in 0..10 {
                                    if let Some(buf_id) =
                                        heap.get_field(cur_stream, "buf").as_object().ok().flatten()
                                    {
                                        if let Some(ObjectData::Array(ArrayData::Byte(ref b))) =
                                            heap.get(buf_id)
                                        {
                                            let pos = heap
                                                .get_field(cur_stream, "pos")
                                                .as_int()
                                                .unwrap_or(0)
                                                .max(0) as usize;
                                            let count = heap
                                                .get_field(cur_stream, "count")
                                                .as_int()
                                                .unwrap_or(b.len() as i32)
                                                .max(0) as usize;
                                            let end = count.min(b.len());
                                            if pos < end {
                                                media_bytes =
                                                    b[pos..end].iter().map(|&x| x as u8).collect();
                                            } else if !b.is_empty() {
                                                media_bytes =
                                                    b.iter().map(|&x| x as u8).collect();
                                            }
                                            break;
                                        }
                                    }
                                    if let Some(inner) =
                                        heap.get_field(cur_stream, "in").as_object().ok().flatten()
                                    {
                                        cur_stream = inner;
                                    } else {
                                        break;
                                    }
                                }
                            }
                        }
                    }

                    if args.len() >= 2 {
                        if let Some(type_id) = args[1].as_object().ok().flatten() {
                            if let Some(t) = heap.get_string_utf8(type_id) {
                                content_type = t;
                            }
                        }
                    }

                    // Auto-detect format from magic bytes if available
                    if media_bytes.len() >= 12
                        && &media_bytes[0..4] == b"RIFF"
                        && &media_bytes[8..12] == b"RMID"
                    {
                        content_type = "audio/midi".to_string();
                    } else if media_bytes.len() >= 4 {
                        if &media_bytes[0..4] == b"MThd" {
                            content_type = "audio/midi".to_string();
                        } else if &media_bytes[0..4] == b"RIFF" {
                            content_type = "audio/x-wav".to_string();
                        } else if &media_bytes[0..4] == b".snd" {
                            content_type = "audio/basic".to_string();
                        } else if &media_bytes[0..4] == b"MMMD" {
                            content_type = "audio/x-smaf".to_string();
                        }
                    }

                    let (pid, mut player) = context.alloc_player(&content_type, media_bytes);
                    player.media_source_jar_path = source_jar_path;
                    if !player.media_data.is_empty() {
                        if let Some(cached) = context.media_blob_cache.get(&player.media_hash) {
                            player.media_data = Arc::clone(cached);
                        } else {
                            context.cache_media_blob(
                                player.media_hash,
                                Arc::clone(&player.media_data),
                            );
                        }
                    }
                    let inst = heap.alloc_instance("javax/microedition/media/Player");
                    heap.set_field(inst, "playerId", JavaValue::Int(pid));
                    context.players.insert(inst, player);
                    return Some(Ok(Some(JavaValue::Object(Some(inst)))));
                }
                "playTone" => {
                    context.audio_api_invoked = true;
                    let note = args.first().and_then(|v| v.as_int().ok()).unwrap_or(69);
                    let dur = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(100);
                    let vol = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(80);
                    context.audio.synthesize_tone(note, dur, vol);
                    return Some(Ok(None));
                }
                "getSupportedContentTypes" => {
                    let types = vec![
                        Some(heap.alloc_string("audio/x-wav")),
                        Some(heap.alloc_string("audio/wav")),
                        Some(heap.alloc_string("audio/midi")),
                        Some(heap.alloc_string("audio/mid")),
                        Some(heap.alloc_string("audio/x-mid")),
                        Some(heap.alloc_string("audio/sp-midi")),
                        Some(heap.alloc_string("audio/amr")),
                        Some(heap.alloc_string("audio/amr-wb")),
                        Some(heap.alloc_string("audio/3gpp")),
                        Some(heap.alloc_string("audio/mpeg")),
                        Some(heap.alloc_string("audio/mp3")),
                        Some(heap.alloc_string("audio/x-mp3")),
                        Some(heap.alloc_string("audio/x-tone-seq")),
                        Some(heap.alloc_string("audio/tone")),
                    ];
                    let arr_id = heap.alloc_array_typed(
                        ArrayData::Reference(types),
                        "[Ljava/lang/String;".to_string(),
                    );
                    return Some(Ok(Some(JavaValue::Object(Some(arr_id)))));
                }
                "getSupportedProtocols" => {
                    let protos = vec![
                        Some(heap.alloc_string("device")),
                        Some(heap.alloc_string("capture")),
                        Some(heap.alloc_string("http")),
                        Some(heap.alloc_string("file")),
                    ];
                    let arr_id = heap.alloc_array_typed(
                        ArrayData::Reference(protos),
                        "[Ljava/lang/String;".to_string(),
                    );
                    return Some(Ok(Some(JavaValue::Object(Some(arr_id)))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/media/Player" {
            match method_name {
                "start" => {
                    context.audio_api_invoked = true;
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.start(&mut context.audio);
                        }
                    }
                    return Some(Ok(None));
                }
                "stop" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.stop();
                        }
                    }
                    return Some(Ok(None));
                }
                "resume" => {
                    context.audio_api_invoked = true;
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.start(&mut context.audio);
                        }
                    }
                    return Some(Ok(None));
                }
                "close" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.close();
                        }
                    }
                    return Some(Ok(None));
                }
                "prefetch" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.prefetch();
                        }
                    }
                    return Some(Ok(None));
                }
                "realize" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.realize();
                        }
                    }
                    return Some(Ok(None));
                }
                "deallocate" => {
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.deallocate();
                        }
                    }
                    return Some(Ok(None));
                }
                "setLoopCount" => {
                    let count = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    if let Some(r) = receiver {
                        if let Some(player) = context.players.get_mut(&r) {
                            player.set_loop_count(count);
                        }
                    }
                    return Some(Ok(None));
                }
                "getState" => {
                    let state = receiver
                        .and_then(|r| context.players.get(&r))
                        .map(|p| p.state)
                        .unwrap_or(crate::media::manager::STATE_UNREALIZED);
                    return Some(Ok(Some(JavaValue::Int(state))));
                }
                "setMediaTime" => {
                    let us = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0);
                    let landed = receiver
                        .and_then(|r| context.players.get_mut(&r))
                        .map(|p| p.set_media_time_us(us))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Long(landed))));
                }
                "setTimeBase" => {
                    if let (Some(r), Some(tb)) = (receiver, args.first()) {
                        heap.set_field(r, "timeBase", *tb);
                    }
                    return Some(Ok(None));
                }
                "getTimeBase" => {
                    if let Some(r) = receiver {
                        let existing = heap.get_field(r, "timeBase");
                        if matches!(existing, JavaValue::Object(Some(_))) {
                            return Some(Ok(Some(existing)));
                        }
                        let tb = heap.alloc_instance("javax/microedition/media/TimeBase");
                        heap.set_field(r, "timeBase", JavaValue::Object(Some(tb)));
                        return Some(Ok(Some(JavaValue::Object(Some(tb)))));
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "getMediaTime" => {
                    let us = receiver
                        .and_then(|r| context.players.get(&r))
                        .map(|p| p.media_time_us())
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Long(us))));
                }
                "getDuration" => return Some(Ok(Some(JavaValue::Long(-1)))),
                "getContentType" => {
                    let ct = receiver
                        .and_then(|r| context.players.get(&r))
                        .map(|p| p.content_type.as_str())
                        .unwrap_or("audio/midi");
                    let s = heap.alloc_string(ct);
                    return Some(Ok(Some(JavaValue::Object(Some(s)))));
                }
                "getControl" => {
                    let ctrl_type = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    if ctrl_type.ends_with("ToneControl") {
                        let tc_id =
                            heap.alloc_instance("javax/microedition/media/control/ToneControl");
                        if let Some(r) = receiver {
                            heap.set_field(tc_id, "playerObj", JavaValue::Object(Some(r)));
                        }
                        return Some(Ok(Some(JavaValue::Object(Some(tc_id)))));
                    }
                    if ctrl_type.ends_with("VolumeControl") {
                        let vc_id = if let Some(r) = receiver {
                            if let Some(&id) = context.player_volume_controls.get(&r) {
                                id
                            } else {
                                let id = heap.alloc_instance(
                                    "javax/microedition/media/control/VolumeControl",
                                );
                                heap.set_field(id, "playerObj", JavaValue::Object(Some(r)));
                                context.player_volume_controls.insert(r, id);
                                context.volume_controls.insert(
                                    id,
                                    crate::bridge::context::VolumeControlState {
                                        level: 100,
                                        muted: false,
                                        player_obj: Some(r),
                                    },
                                );
                                id
                            }
                        } else {
                            let id = heap
                                .alloc_instance("javax/microedition/media/control/VolumeControl");
                            context.volume_controls.insert(
                                id,
                                crate::bridge::context::VolumeControlState::default(),
                            );
                            id
                        };
                        return Some(Ok(Some(JavaValue::Object(Some(vc_id)))));
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "getControls" => {
                    let vc_id = if let Some(r) = receiver {
                        if let Some(&id) = context.player_volume_controls.get(&r) {
                            id
                        } else {
                            let id =
                                heap.alloc_instance("javax/microedition/media/control/VolumeControl");
                            heap.set_field(id, "playerObj", JavaValue::Object(Some(r)));
                            context.player_volume_controls.insert(r, id);
                            context.volume_controls.insert(
                                id,
                                crate::bridge::context::VolumeControlState {
                                    level: 100,
                                    muted: false,
                                    player_obj: Some(r),
                                },
                            );
                            id
                        }
                    } else {
                        let id =
                            heap.alloc_instance("javax/microedition/media/control/VolumeControl");
                        context
                            .volume_controls
                            .insert(id, crate::bridge::context::VolumeControlState::default());
                        id
                    };
                    let tc_id =
                        heap.alloc_instance("javax/microedition/media/control/ToneControl");
                    if let Some(r) = receiver {
                        heap.set_field(tc_id, "playerObj", JavaValue::Object(Some(r)));
                    }
                    let arr_id = heap.alloc_array_typed(
                        ArrayData::Reference(vec![Some(vc_id), Some(tc_id)]),
                        "[Ljavax/microedition/media/Control;".to_string(),
                    );
                    return Some(Ok(Some(JavaValue::Object(Some(arr_id)))));
                }
                "addPlayerListener" | "removePlayerListener" => return Some(Ok(None)),
                _ => {}
            }
        }

        if cls == "javax/microedition/media/control/VolumeControl"
            || class_loader.is_instance_of(&cls, "javax/microedition/media/control/VolumeControl")
        {
            let rec = receiver.unwrap_or(ObjectId(0));
            let state = context.volume_controls.entry(rec).or_default();
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls,
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Some(Ok(None));
                    }
                }
                "setLevel" => {
                    let level = args
                        .first()
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(100)
                        .clamp(0, 100);
                    state.level = level;
                    let p_obj = state.player_obj.or_else(|| {
                        heap.get_field(rec, "playerObj").as_object().ok().flatten()
                    });
                    if let Some(player_obj) = p_obj {
                        if let Some(player) = context.players.get_mut(&player_obj) {
                            player.set_volume(if state.muted { 0 } else { level });
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(level))));
                }
                "getLevel" => {
                    return Some(Ok(Some(JavaValue::Int(state.level))));
                }
                "setMute" => {
                    let mute = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                    state.muted = mute;
                    let p_obj = state.player_obj.or_else(|| {
                        heap.get_field(rec, "playerObj").as_object().ok().flatten()
                    });
                    if let Some(player_obj) = p_obj {
                        if let Some(player) = context.players.get_mut(&player_obj) {
                            player.set_volume(if mute { 0 } else { state.level });
                        }
                    }
                    return Some(Ok(None));
                }
                "isMuted" => {
                    return Some(Ok(Some(JavaValue::Int(if state.muted { 1 } else { 0 }))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/media/control/ToneControl"
            || class_loader.is_instance_of(&cls, "javax/microedition/media/control/ToneControl")
        {
            let rec = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls,
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Some(Ok(None));
                    }
                }
                "setSequence" => {
                    let seq_arr_id = match args.first().and_then(|v| v.as_object().ok()).flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                        }
                    };
                    let seq_bytes: Vec<i8> = match heap.get(seq_arr_id) {
                        Some(ObjectData::Array(ArrayData::Byte(b))) => b.clone(),
                        _ => Vec::new(),
                    };
                    let p_obj = heap.get_field(rec, "playerObj").as_object().ok().flatten();
                    if let Some(player_obj) = p_obj {
                        let sr = context.audio.sample_rate;
                        if let Ok(dec) =
                            crate::media::wav::WavDecoder::parse_tone_sequence(&seq_bytes, sr)
                        {
                            #[cfg(not(target_arch = "wasm32"))]
                            dump_tone_wav_if_enabled(&dec, &seq_bytes);
                            let raw_seq: Vec<u8> = seq_bytes.iter().map(|&b| b as u8).collect();
                            let seq_hash =
                                crate::media::manager::Player::compute_media_hash(&raw_seq);
                            let shared_seq = if let Some(cached) =
                                context.media_blob_cache.get(&seq_hash)
                            {
                                Arc::clone(cached)
                            } else {
                                let arc = Arc::new(raw_seq);
                                context.cache_media_blob(seq_hash, Arc::clone(&arc));
                                arc
                            };
                            if let Some(player) = context.players.get_mut(&player_obj) {
                                player.content_type = "audio/x-tone-seq".to_string();
                                player.media_data = shared_seq;
                                player.media_hash = seq_hash;
                                player.media_source_jar_path = None;
                                player.wav_decoder = Some(dec);
                                player.wav_play_head = 0;
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }


        None
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn dump_tone_wav_if_enabled(dec: &crate::media::wav::WavDecoder, seq_bytes: &[i8]) {
    let dir = match std::env::var("J2MEKIOSK_DUMP_TONE_DIR") {
        Ok(d) if !d.is_empty() => d,
        _ => return,
    };
    if dec.samples.is_empty() {
        return;
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in seq_bytes {
        hash ^= (b as u8) as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let _ = std::fs::create_dir_all(&dir);
    let path = std::path::Path::new(&dir).join(format!("tone_{hash:016x}.wav"));
    if path.exists() {
        return;
    }
    let data_bytes = (dec.samples.len() as u32).saturating_mul(2);
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36u32.saturating_add(data_bytes)).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes());  // PCM format
    out.extend_from_slice(&1u16.to_le_bytes());  // mono
    out.extend_from_slice(&dec.sample_rate.to_le_bytes());
    out.extend_from_slice(&(dec.sample_rate.saturating_mul(2)).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());  // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in &dec.samples {
        let pcm = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        out.extend_from_slice(&pcm.to_le_bytes());
    }
    let _ = std::fs::write(path, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_wav(rate: u32, frames: usize) -> Vec<u8> {
        let pcm = vec![0u8; frames * 2];
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(&pcm);
        out
    }

    #[test]
    fn player_get_control_returns_null_for_unsupported_controls() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut sched = Scheduler::new(1000);
        let mut ctx = VmContext::new(240, 320, 44100);

        let p_obj = heap.alloc_instance("javax/microedition/media/Player");
        let (_, player) = ctx.alloc_player("audio/x-wav", test_wav(8000, 800));
        ctx.players.insert(p_obj, player);

        for supported in [
            "VolumeControl",
            "javax.microedition.media.control.VolumeControl",
            "ToneControl",
            "javax.microedition.media.control.ToneControl",
        ] {
            let s = heap.alloc_string(supported);
            let res = NativeBridge::dispatch_vendor_media(
                "javax/microedition/media/Player",
                "javax/microedition/media/Player",
                "getControl",
                "(Ljava/lang/String;)Ljavax/microedition/media/Control;",
                Some(p_obj),
                &[JavaValue::Object(Some(s))],
                &mut heap,
                &mut cl,
                &mut sched,
                &mut ctx,
                0,
            )
            .expect("handled")
            .expect("ok");
            assert!(
                matches!(res, Some(JavaValue::Object(Some(_)))),
                "expected non-null control for {supported}"
            );
        }

        for unsupported in ["VideoControl", "TempoControl", "MIDIControl", ""] {
            let s = heap.alloc_string(unsupported);
            let res = NativeBridge::dispatch_vendor_media(
                "javax/microedition/media/Player",
                "javax/microedition/media/Player",
                "getControl",
                "(Ljava/lang/String;)Ljavax/microedition/media/Control;",
                Some(p_obj),
                &[JavaValue::Object(Some(s))],
                &mut heap,
                &mut cl,
                &mut sched,
                &mut ctx,
                0,
            )
            .expect("handled")
            .expect("ok");
            assert_eq!(
                res,
                Some(JavaValue::NULL),
                "expected NULL control for unsupported {unsupported}"
            );
        }
    }

    #[test]
    fn player_media_time_bridge_uses_microseconds() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut sched = Scheduler::new(1000);
        let mut ctx = VmContext::new(240, 320, 8000);

        let p_obj = heap.alloc_instance("javax/microedition/media/Player");
        let (_, player) = ctx.alloc_player("audio/x-wav", test_wav(8000, 800));
        ctx.players.insert(p_obj, player);

        let landed = NativeBridge::dispatch_vendor_media(
            "javax/microedition/media/Player",
            "javax/microedition/media/Player",
            "setMediaTime",
            "(J)J",
            Some(p_obj),
            &[JavaValue::Long(50_000)],
            &mut heap,
            &mut cl,
            &mut sched,
            &mut ctx,
            0,
        )
        .expect("handled")
        .expect("ok");
        assert_eq!(landed, Some(JavaValue::Long(50_000)));
        assert_eq!(ctx.players[&p_obj].wav_play_head, 400);

        let current = NativeBridge::dispatch_vendor_media(
            "javax/microedition/media/Player",
            "javax/microedition/media/Player",
            "getMediaTime",
            "()J",
            Some(p_obj),
            &[],
            &mut heap,
            &mut cl,
            &mut sched,
            &mut ctx,
            0,
        )
        .expect("handled")
        .expect("ok");
        assert_eq!(current, Some(JavaValue::Long(50_000)));
    }

    #[test]
    fn direct_utils_create_image_throws_iae_in_strict_mode_on_invalid_bytes() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut sched = Scheduler::new(1000);
        let mut ctx = VmContext::new(240, 320, 44100);
        let bad = heap.alloc_array(ArrayData::Byte(vec![1, 2, 3, 4]));

        ctx.strict_mode = true;
        let strict_res = NativeBridge::dispatch_vendor_media(
            "com/nokia/mid/ui/DirectUtils",
            "com/nokia/mid/ui/DirectUtils",
            "createImage",
            "([BII)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Object(Some(bad)), JavaValue::Int(0), JavaValue::Int(4)],
            &mut heap,
            &mut cl,
            &mut sched,
            &mut ctx,
            0,
        )
        .expect("handled");
        assert!(
            strict_res
                .as_ref()
                .is_err_and(|e| e.contains("EXC:java/lang/IllegalArgumentException:")),
            "expected IllegalArgumentException in strict mode, got {strict_res:?}"
        );

        ctx.strict_mode = false;
        let lenient_res = NativeBridge::dispatch_vendor_media(
            "com/nokia/mid/ui/DirectUtils",
            "com/nokia/mid/ui/DirectUtils",
            "createImage",
            "([BII)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Object(Some(bad)), JavaValue::Int(0), JavaValue::Int(4)],
            &mut heap,
            &mut cl,
            &mut sched,
            &mut ctx,
            0,
        )
        .expect("handled");
        assert_eq!(lenient_res, Ok(Some(JavaValue::NULL)));
    }
}
