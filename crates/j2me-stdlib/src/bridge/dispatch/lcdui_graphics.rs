//! MIDP 2.0 Game API & 2D Graphics: Sprite, Layer, LayerManager, TiledLayer, Graphics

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
    #[allow(clippy::too_many_arguments, clippy::needless_borrow, clippy::collapsible_match, unused_variables)]
    pub(in crate::bridge) fn dispatch_lcdui_graphics(
        cls: &str,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        context: &mut VmContext,
    ) -> Option<Result<Option<JavaValue>, String>> {
        // 21b. javax/microedition/lcdui/game/Sprite & Layer (excluding TiledLayer, which is handled in 21d)
        // Fast-skip hierarchy checks for leaf Graphics/DirectGraphics/Image/Font classes (hottest draw path).
        let is_leaf_graphics = matches!(
            cls,
            "javax/microedition/lcdui/Graphics"
                | "com/nokia/mid/ui/DirectGraphics"
                | "javax/microedition/lcdui/Image"
                | "javax/microedition/lcdui/Font"
        );
        let is_tiled_layer = !is_leaf_graphics
            && (cls == "javax/microedition/lcdui/game/TiledLayer"
                || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/TiledLayer"));
        let is_sprite_or_layer = !is_leaf_graphics
            && !is_tiled_layer
            && (cls == "javax/microedition/lcdui/game/Sprite"
                || cls == "javax/microedition/lcdui/game/Layer"
                || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/Sprite")
                || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/Layer"));
        if is_sprite_or_layer {
            match method_name {
                "<init>" => {
                    if let Some(r) = receiver {
                        let first_obj = args.first().and_then(|v| v.as_object().ok()).flatten();
                        if descriptor == "(Ljavax/microedition/lcdui/game/Sprite;)V" {
                            if let Some(src_spr) = first_obj {
                                let img_id = heap.get_field(src_spr, "image").as_object().ok().flatten();
                                let fw = heap.get_field(src_spr, "frameWidth").as_int().unwrap_or(16).max(1);
                                let fh = heap.get_field(src_spr, "frameHeight").as_int().unwrap_or(16).max(1);
                                let x = heap.get_field(src_spr, "x").as_int().unwrap_or(0);
                                let y = heap.get_field(src_spr, "y").as_int().unwrap_or(0);
                                let vis = heap.get_field(src_spr, "visible").as_int().unwrap_or(1);
                                let frm = heap.get_field(src_spr, "frame").as_int().unwrap_or(0);
                                let trn = heap.get_field(src_spr, "transform").as_int().unwrap_or(0);
                                heap.set_field(r, "image", JavaValue::Object(img_id));
                                heap.set_field(r, "frameWidth", JavaValue::Int(fw));
                                heap.set_field(r, "frameHeight", JavaValue::Int(fh));
                                heap.set_field(r, "x", JavaValue::Int(x));
                                heap.set_field(r, "y", JavaValue::Int(y));
                                heap.set_field(r, "visible", JavaValue::Int(vis));
                                heap.set_field(r, "frame", JavaValue::Int(frm));
                                heap.set_field(r, "transform", JavaValue::Int(trn));
                                if let Some(st) = context.sprites.get(&src_spr).cloned() {
                                    context.sprites.insert(r, st);
                                }
                            } else {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                            }
                            return Some(Ok(None));
                        }
                        let img_id = first_obj;
                        let (w, h) = if let Some(id) = img_id {
                            context
                                .images
                                .get(&id)
                                .map(|img| (img.width, img.height))
                                .unwrap_or((16, 16))
                        } else {
                            (16, 16)
                        };
                        let fw = args
                            .get(1)
                            .and_then(|v| v.as_int().ok())
                            .unwrap_or(w)
                            .max(1);
                        let fh = args
                            .get(2)
                            .and_then(|v| v.as_int().ok())
                            .unwrap_or(h)
                            .max(1);
                        heap.set_field(r, "image", JavaValue::Object(img_id));
                        heap.set_field(r, "frameWidth", JavaValue::Int(fw));
                        heap.set_field(r, "frameHeight", JavaValue::Int(fh));
                        heap.set_field(r, "x", JavaValue::Int(0));
                        heap.set_field(r, "y", JavaValue::Int(0));
                        heap.set_field(r, "visible", JavaValue::Int(1));
                        heap.set_field(r, "frame", JavaValue::Int(0));
                        heap.set_field(r, "transform", JavaValue::Int(0));
                    }
                    return Some(Ok(None));
                }
                "getWidth" => {
                    let w = receiver
                        .map(|r| {
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);
                            if matches!(transform, 4..=7) {
                                fh
                            } else {
                                fw
                            }
                        })
                        .unwrap_or(16);
                    return Some(Ok(Some(JavaValue::Int(w))));
                }
                "getHeight" => {
                    let h = receiver
                        .map(|r| {
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);
                            if matches!(transform, 4..=7) {
                                fw
                            } else {
                                fh
                            }
                        })
                        .unwrap_or(16);
                    return Some(Ok(Some(JavaValue::Int(h))));
                }
                "getX" => {
                    let x = receiver
                        .and_then(|r| heap.get_field(r, "x").as_int().ok())
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(x))));
                }
                "getY" => {
                    let y = receiver
                        .and_then(|r| heap.get_field(r, "y").as_int().ok())
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(y))));
                }
                "setPosition" => {
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        heap.set_field(r, "x", JavaValue::Int(x));
                        heap.set_field(r, "y", JavaValue::Int(y));
                        if let Some(wb) = context.whitebox.as_mut() {
                            wb.record_canvas_event(
                                crate::bridge::whitebox::CanvasObsKind::SpritePosition,
                                r.0,
                                x,
                                y,
                                0,
                            );
                        }
                    }
                    return Some(Ok(None));
                }
                "move" => {
                    let dx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dy = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        let x = heap.get_field(r, "x").as_int().unwrap_or(0);
                        let y = heap.get_field(r, "y").as_int().unwrap_or(0);
                        let nx = x + dx;
                        let ny = y + dy;
                        heap.set_field(r, "x", JavaValue::Int(nx));
                        heap.set_field(r, "y", JavaValue::Int(ny));
                        if let Some(wb) = context.whitebox.as_mut() {
                            wb.record_canvas_event(
                                crate::bridge::whitebox::CanvasObsKind::SpritePosition,
                                r.0,
                                nx,
                                ny,
                                0,
                            );
                        }
                    }
                    return Some(Ok(None));
                }
                "setVisible" => {
                    let v = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    if let Some(r) = receiver {
                        heap.set_field(r, "visible", JavaValue::Int(v));
                    }
                    return Some(Ok(None));
                }
                "isVisible" => {
                    let v = receiver
                        .and_then(|r| heap.get_field(r, "visible").as_int().ok())
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "defineReferencePixel" => {
                    let rx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let ry = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        heap.set_field(r, "refX", JavaValue::Int(rx));
                        heap.set_field(r, "refY", JavaValue::Int(ry));
                        let spr = context.sprites.entry(r).or_default();
                        spr.ref_x = rx;
                        spr.ref_y = ry;
                    }
                    return Some(Ok(None));
                }
                "setRefPixelPosition" => {
                    let target_x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let target_y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        let spr = context.sprites.entry(r).or_default();
                        let ref_x = spr.ref_x;
                        let ref_y = spr.ref_y;
                        let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                        let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                        let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);

                        let (dx, dy) = match transform {
                            0 /* TRANS_NONE */ => (ref_x, ref_y),
                            1 /* TRANS_MIRROR_ROT180 */ => (ref_x, fh - 1 - ref_y),
                            2 /* TRANS_MIRROR */ => (fw - 1 - ref_x, ref_y),
                            3 /* TRANS_ROT180 */ => (fw - 1 - ref_x, fh - 1 - ref_y),
                            4 /* TRANS_MIRROR_ROT270 */ => (ref_y, ref_x),
                            5 /* TRANS_ROT90 */ => (fh - 1 - ref_y, ref_x),
                            6 /* TRANS_ROT270 */ => (ref_y, fw - 1 - ref_x),
                            7 /* TRANS_MIRROR_ROT90 */ => (fh - 1 - ref_y, fw - 1 - ref_x),
                            _ => (ref_x, ref_y),
                        };

                        let new_x = target_x - dx;
                        let new_y = target_y - dy;
                        heap.set_field(r, "x", JavaValue::Int(new_x));
                        heap.set_field(r, "y", JavaValue::Int(new_y));
                    }
                    return Some(Ok(None));
                }
                "getRefPixelX" => {
                    if let Some(r) = receiver {
                        let sx = heap.get_field(r, "x").as_int().unwrap_or(0);
                        let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                        let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                        let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);
                        let spr = context.sprites.entry(r).or_default();
                        let ref_x = spr.ref_x;
                        let ref_y = spr.ref_y;

                        let dx = match transform {
                            0 => ref_x,
                            1 => ref_x,
                            2 => fw - 1 - ref_x,
                            3 => fw - 1 - ref_x,
                            4 => ref_y,
                            5 => fh - 1 - ref_y,
                            6 => ref_y,
                            7 => fh - 1 - ref_y,
                            _ => ref_x,
                        };
                        return Some(Ok(Some(JavaValue::Int(sx + dx))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "getRefPixelY" => {
                    if let Some(r) = receiver {
                        let sy = heap.get_field(r, "y").as_int().unwrap_or(0);
                        let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                        let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                        let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);
                        let spr = context.sprites.entry(r).or_default();
                        let ref_x = spr.ref_x;
                        let ref_y = spr.ref_y;

                        let dy = match transform {
                            0 => ref_y,
                            1 => fh - 1 - ref_y,
                            2 => ref_y,
                            3 => fh - 1 - ref_y,
                            4 => ref_x,
                            5 => ref_x,
                            6 => fw - 1 - ref_x,
                            7 => fw - 1 - ref_x,
                            _ => ref_y,
                        };
                        return Some(Ok(Some(JavaValue::Int(sy + dy))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "setFrameSequence" => {
                    let r = match receiver {
                        Some(r) => r,
                        None => return Some(Ok(None)),
                    };
                    let raw_frames = {
                        let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                        let img = img_id.and_then(|id| context.images.get(&id));
                        let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                        let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                        img.map(|im| (im.width / fw) * (im.height / fh))
                            .unwrap_or(1)
                            .max(1)
                    };

                    let seq_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let spr = context.sprites.entry(r).or_default();
                    if let Some(arr_id) = seq_opt {
                        let ints: Vec<i32> = match heap.get(arr_id) {
                            Some(ObjectData::Array(ArrayData::Int(arr))) => arr.clone(),
                            _ => Vec::new(),
                        };
                        if ints.is_empty() {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                        }
                        for &frame_idx in &ints {
                            if frame_idx < 0 || frame_idx >= raw_frames {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Some(Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                )));
                            }
                        }
                        spr.frame_sequence = Some(ints.clone());
                        spr.sequence_index = 0;
                        heap.set_field(r, "frame", JavaValue::Int(ints[0]));
                    } else {
                        spr.frame_sequence = None;
                        spr.sequence_index = 0;
                        heap.set_field(r, "frame", JavaValue::Int(0));
                    }
                    return Some(Ok(None));
                }
                "getFrameSequenceLength" => {
                    let r = receiver.unwrap_or(ObjectId(0));
                    let spr = context.sprites.entry(r).or_default();
                    if let Some(ref seq) = spr.frame_sequence {
                        return Some(Ok(Some(JavaValue::Int(seq.len() as i32))));
                    } else {
                        let raw_frames = {
                            let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                            let img = img_id.and_then(|id| context.images.get(&id));
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            img.map(|im| (im.width / fw) * (im.height / fh))
                                .unwrap_or(1)
                                .max(1)
                        };
                        return Some(Ok(Some(JavaValue::Int(raw_frames))));
                    }
                }
                "setFrame" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        let spr = context.sprites.entry(r).or_default();
                        let seq_len = if let Some(ref seq) = spr.frame_sequence {
                            seq.len() as i32
                        } else {
                            let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                            let img = img_id.and_then(|id| context.images.get(&id));
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            img.map(|im| (im.width / fw) * (im.height / fh))
                                .unwrap_or(1)
                                .max(1)
                        };
                        if idx < 0 || idx >= seq_len {
                            let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                            return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                        }
                        spr.sequence_index = idx as usize;
                        let real_frame = if let Some(ref seq) = spr.frame_sequence {
                            seq[spr.sequence_index]
                        } else {
                            idx
                        };
                        heap.set_field(r, "frame", JavaValue::Int(real_frame));
                        if let Some(wb) = context.whitebox.as_mut() {
                            wb.record_canvas_event(
                                crate::bridge::whitebox::CanvasObsKind::SpriteFrame,
                                r.0,
                                0,
                                0,
                                real_frame,
                            );
                        }
                    }
                    return Some(Ok(None));
                }
                "getFrame" => {
                    let r = receiver.unwrap_or(ObjectId(0));
                    let spr = context.sprites.entry(r).or_default();
                    return Some(Ok(Some(JavaValue::Int(spr.sequence_index as i32))));
                }
                "nextFrame" => {
                    if let Some(r) = receiver {
                        let spr = context.sprites.entry(r).or_default();
                        let seq_len = if let Some(ref seq) = spr.frame_sequence {
                            seq.len()
                        } else {
                            let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                            let img = img_id.and_then(|id| context.images.get(&id));
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            img.map(|im| ((im.width / fw) * (im.height / fh)) as usize)
                                .unwrap_or(1)
                                .max(1)
                        };
                        spr.sequence_index = (spr.sequence_index + 1) % seq_len;
                        let real_frame = if let Some(ref seq) = spr.frame_sequence {
                            seq[spr.sequence_index]
                        } else {
                            spr.sequence_index as i32
                        };
                        heap.set_field(r, "frame", JavaValue::Int(real_frame));
                        if let Some(wb) = context.whitebox.as_mut() {
                            wb.record_canvas_event(
                                crate::bridge::whitebox::CanvasObsKind::SpriteFrame,
                                r.0,
                                0,
                                0,
                                real_frame,
                            );
                        }
                    }
                    return Some(Ok(None));
                }
                "prevFrame" => {
                    if let Some(r) = receiver {
                        let spr = context.sprites.entry(r).or_default();
                        let seq_len = if let Some(ref seq) = spr.frame_sequence {
                            seq.len()
                        } else {
                            let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                            let img = img_id.and_then(|id| context.images.get(&id));
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            img.map(|im| ((im.width / fw) * (im.height / fh)) as usize)
                                .unwrap_or(1)
                                .max(1)
                        };
                        spr.sequence_index = if spr.sequence_index == 0 {
                            seq_len - 1
                        } else {
                            spr.sequence_index - 1
                        };
                        let real_frame = if let Some(ref seq) = spr.frame_sequence {
                            seq[spr.sequence_index]
                        } else {
                            spr.sequence_index as i32
                        };
                        heap.set_field(r, "frame", JavaValue::Int(real_frame));
                        if let Some(wb) = context.whitebox.as_mut() {
                            wb.record_canvas_event(
                                crate::bridge::whitebox::CanvasObsKind::SpriteFrame,
                                r.0,
                                0,
                                0,
                                real_frame,
                            );
                        }
                    }
                    return Some(Ok(None));
                }
                "getRawFrameCount" => {
                    let total = receiver
                        .and_then(|r| {
                            let img_id = heap.get_field(r, "image").as_object().ok().flatten()?;
                            let img = context.images.get(&img_id)?;
                            let fw = heap
                                .get_field(r, "frameWidth")
                                .as_int()
                                .ok()
                                .unwrap_or(16)
                                .max(1);
                            let fh = heap
                                .get_field(r, "frameHeight")
                                .as_int()
                                .ok()
                                .unwrap_or(16)
                                .max(1);
                            Some((img.width / fw) * (img.height / fh))
                        })
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(total.max(1)))));
                }
                "setImage" => {
                    let img_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let fw = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(16)
                        .max(1);
                    let fh = args
                        .get(2)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(16)
                        .max(1);
                    if let Some(r) = receiver {
                        heap.set_field(r, "image", JavaValue::Object(img_id));
                        heap.set_field(r, "frameWidth", JavaValue::Int(fw));
                        heap.set_field(r, "frameHeight", JavaValue::Int(fh));
                    }
                    return Some(Ok(None));
                }
                "setTransform" => {
                    let new_t = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(r) = receiver {
                        let old_t = heap.get_field(r, "transform").as_int().unwrap_or(0);
                        if old_t != new_t {
                            let fw = heap.get_field(r, "frameWidth").as_int().unwrap_or(16).max(1);
                            let fh = heap.get_field(r, "frameHeight").as_int().unwrap_or(16).max(1);
                            let spr = context.sprites.entry(r).or_default();
                            let ref_x = spr.ref_x;
                            let ref_y = spr.ref_y;

                            let calc_d = |t: i32| -> (i32, i32) {
                                match t {
                                    0 /* TRANS_NONE */ => (ref_x, ref_y),
                                    1 /* TRANS_MIRROR_ROT180 */ => (ref_x, fh - 1 - ref_y),
                                    2 /* TRANS_MIRROR */ => (fw - 1 - ref_x, ref_y),
                                    3 /* TRANS_ROT180 */ => (fw - 1 - ref_x, fh - 1 - ref_y),
                                    4 /* TRANS_MIRROR_ROT270 */ => (ref_y, ref_x),
                                    5 /* TRANS_ROT90 */ => (fh - 1 - ref_y, ref_x),
                                    6 /* TRANS_ROT270 */ => (ref_y, fw - 1 - ref_x),
                                    7 /* TRANS_MIRROR_ROT90 */ => (fh - 1 - ref_y, fw - 1 - ref_x),
                                    _ => (ref_x, ref_y),
                                }
                            };

                            let (dx_old, dy_old) = calc_d(old_t);
                            let (dx_new, dy_new) = calc_d(new_t);

                            let cur_x = heap.get_field(r, "x").as_int().unwrap_or(0);
                            let cur_y = heap.get_field(r, "y").as_int().unwrap_or(0);

                            let new_x = cur_x + dx_old - dx_new;
                            let new_y = cur_y + dy_old - dy_new;

                            heap.set_field(r, "x", JavaValue::Int(new_x));
                            heap.set_field(r, "y", JavaValue::Int(new_y));
                            heap.set_field(r, "transform", JavaValue::Int(new_t));
                        }
                    }
                    return Some(Ok(None));
                }
                "paint" => {
                    let g_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let (Some(r), Some(gid)) = (receiver, g_id) {
                        let visible = heap.get_field(r, "visible").as_int().unwrap_or(1) != 0;
                        let img_id = heap.get_field(r, "image").as_object().ok().flatten();
                        if let (true, Some(iid)) = (visible, img_id) {
                            let sx = heap.get_field(r, "x").as_int().unwrap_or(0);
                            let sy = heap.get_field(r, "y").as_int().unwrap_or(0);
                            let fw = heap
                                .get_field(r, "frameWidth")
                                .as_int()
                                .ok()
                                .unwrap_or(16)
                                .max(1);
                            let fh = heap
                                .get_field(r, "frameHeight")
                                .as_int()
                                .ok()
                                .unwrap_or(16)
                                .max(1);
                            let frame = heap.get_field(r, "frame").as_int().unwrap_or(0);
                            let transform = heap.get_field(r, "transform").as_int().unwrap_or(0);
                            if let Some(img) = context.images.get(&iid).cloned() {
                                let cols = (img.width / fw).max(1);
                                let col = frame % cols;
                                let row = frame / cols;
                                let src_x = col * fw;
                                let src_y = row * fh;
                                if let Some(gc) = context.graphics_contexts.get(&gid) {
                                    let target = gc.target;
                                    let g_clone = gc.graphics.clone();
                                    with_graphics_target_mut(context, target, |target_pixels| {
                                        g_clone.draw_region(
                                            target_pixels,
                                            &img,
                                            src_x,
                                            src_y,
                                            fw,
                                            fh,
                                            transform,
                                            sx,
                                            sy,
                                            0,
                                        );
                                    });
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "defineCollisionRectangle" => {
                    let cx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let cy = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let cw = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let ch = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if cw < 0 || ch < 0 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                    }
                    if let Some(r) = receiver {
                        let spr = context.sprites.entry(r).or_default();
                        spr.col_x = cx;
                        spr.col_y = cy;
                        spr.col_w = Some(cw);
                        spr.col_h = Some(ch);
                    }
                    return Some(Ok(None));
                }
                "collidesWith" => {
                    let r = match receiver {
                        Some(r) => r,
                        None => return Some(Ok(Some(JavaValue::Int(0)))),
                    };
                    let self_vis = heap.get_field(r, "visible").as_int().unwrap_or(1) != 0;
                    if !self_vis {
                        return Some(Ok(Some(JavaValue::Int(0))));
                    }

                    // Helper to compute transformed collision rectangle and pixel sampling for a Sprite ObjectId
                    let get_sprite_info = |spr_id: ObjectId,
                                           heap: &Heap,
                                           context: &VmContext|
                     -> (i32, i32, i32, i32, i32, i32, i32, i32, Option<Image>) {
                        let sx = heap.get_field(spr_id, "x").as_int().unwrap_or(0);
                        let sy = heap.get_field(spr_id, "y").as_int().unwrap_or(0);
                        let fw = heap.get_field(spr_id, "frameWidth").as_int().unwrap_or(16).max(1);
                        let fh = heap.get_field(spr_id, "frameHeight").as_int().unwrap_or(16).max(1);
                        let transform = heap.get_field(spr_id, "transform").as_int().unwrap_or(0);
                        let img = heap
                            .get_field(spr_id, "image")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|id| context.images.get(&id).cloned());
                        let (cx, cy, cw, ch) = if let Some(st) = context.sprites.get(&spr_id) {
                            (
                                st.col_x,
                                st.col_y,
                                st.col_w.unwrap_or(fw),
                                st.col_h.unwrap_or(fh),
                            )
                        } else {
                            (0, 0, fw, fh)
                        };
                        let (tx, ty, tw, th) = match transform {
                            0 /* TRANS_NONE */ => (cx, cy, cw, ch),
                            1 /* TRANS_MIRROR_ROT180 */ => (cx, fh - cy - ch, cw, ch),
                            2 /* TRANS_MIRROR */ => (fw - cx - cw, cy, cw, ch),
                            3 /* TRANS_ROT180 */ => (fw - cx - cw, fh - cy - ch, cw, ch),
                            4 /* TRANS_MIRROR_ROT270 */ => (cy, cx, ch, cw),
                            5 /* TRANS_ROT90 */ => (fh - cy - ch, cx, ch, cw),
                            6 /* TRANS_ROT270 */ => (cy, fw - cx - cw, ch, cw),
                            7 /* TRANS_MIRROR_ROT90 */ => (fh - cy - ch, fw - cx - cw, ch, cw),
                            _ => (cx, cy, cw, ch),
                        };
                        (sx + tx, sy + ty, tw, th, sx, sy, fw, fh, img)
                    };

                    let sample_sprite_alpha = |spr_id: ObjectId,
                                               screen_x: i32,
                                               screen_y: i32,
                                               sx: i32,
                                               sy: i32,
                                               fw: i32,
                                               fh: i32,
                                               img: &Option<Image>,
                                               heap: &Heap|
                     -> u8 {
                        let img = match img {
                            Some(im) => im,
                            None => return 255,
                        };
                        let frame = heap.get_field(spr_id, "frame").as_int().unwrap_or(0);
                        let transform = heap.get_field(spr_id, "transform").as_int().unwrap_or(0);
                        let (bw, bh) = if matches!(transform, 4..=7) {
                            (fh, fw)
                        } else {
                            (fw, fh)
                        };
                        let lx = screen_x - sx;
                        let ly = screen_y - sy;
                        if lx < 0 || lx >= bw || ly < 0 || ly >= bh {
                            return 0;
                        }
                        let (ux, uy) = match transform {
                            0 => (lx, ly),
                            1 => (lx, fh - 1 - ly),
                            2 => (fw - 1 - lx, ly),
                            3 => (fw - 1 - lx, fh - 1 - ly),
                            4 => (ly, lx),
                            5 => (ly, fh - 1 - lx),
                            6 => (fw - 1 - ly, lx),
                            7 => (fw - 1 - ly, fh - 1 - lx),
                            _ => (lx, ly),
                        };
                        let cols = (img.width / fw).max(1);
                        let src_x = (frame % cols) * fw + ux;
                        let src_y = (frame / cols) * fh + uy;
                        if src_x >= 0 && src_x < img.width && src_y >= 0 && src_y < img.height {
                            ((img.pixels[(src_y * img.width + src_x) as usize] >> 24) & 0xFF) as u8
                        } else {
                            0
                        }
                    };

                    let (x1, y1, w1, h1, sx1, sy1, fw1, fh1, img1) =
                        get_sprite_info(r, heap, context);
                    if w1 <= 0 || h1 <= 0 {
                        return Some(Ok(Some(JavaValue::Int(0))));
                    }

                    let target_obj = match args.first().and_then(|v| v.as_object().ok()).flatten() {
                        Some(id) => id,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };

                    if descriptor == "(Ljavax/microedition/lcdui/game/Sprite;Z)Z" {
                        let pixel_level =
                            args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                        let other_vis =
                            heap.get_field(target_obj, "visible").as_int().unwrap_or(1) != 0;
                        if !other_vis {
                            return Some(Ok(Some(JavaValue::Int(0))));
                        }
                        let (x2, y2, w2, h2, sx2, sy2, fw2, fh2, img2) =
                            get_sprite_info(target_obj, heap, context);
                        if w2 <= 0 || h2 <= 0 {
                            return Some(Ok(Some(JavaValue::Int(0))));
                        }
                        let ix1 = x1.max(x2);
                        let iy1 = y1.max(y2);
                        let ix2 = (x1 + w1).min(x2 + w2);
                        let iy2 = (y1 + h1).min(y2 + h2);
                        if ix2 <= ix1 || iy2 <= iy1 {
                            return Some(Ok(Some(JavaValue::Int(0))));
                        }
                        if !pixel_level {
                            return Some(Ok(Some(JavaValue::Int(1))));
                        }
                        for py in iy1..iy2 {
                            for px in ix1..ix2 {
                                if sample_sprite_alpha(r, px, py, sx1, sy1, fw1, fh1, &img1, heap)
                                    > 0
                                    && sample_sprite_alpha(
                                        target_obj, px, py, sx2, sy2, fw2, fh2, &img2, heap,
                                    ) > 0
                                {
                                    return Some(Ok(Some(JavaValue::Int(1))));
                                }
                            }
                        }
                        return Some(Ok(Some(JavaValue::Int(0))));
                    } else if descriptor == "(Ljavax/microedition/lcdui/game/TiledLayer;Z)Z" {
                        let pixel_level =
                            args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                        let tl_vis =
                            heap.get_field(target_obj, "visible").as_int().unwrap_or(1) != 0;
                        if !tl_vis {
                            return Some(Ok(Some(JavaValue::Int(0))));
                        }
                        let tl = match context.tiled_layers.get(&target_obj) {
                            Some(t) => t,
                            None => return Some(Ok(Some(JavaValue::Int(0)))),
                        };
                        let tl_x = heap.get_field(target_obj, "x").as_int().unwrap_or(0);
                        let tl_y = heap.get_field(target_obj, "y").as_int().unwrap_or(0);
                        let tl_w = tl.columns * tl.tile_width;
                        let tl_h = tl.rows * tl.tile_height;
                        let ix1 = x1.max(tl_x);
                        let iy1 = y1.max(tl_y);
                        let ix2 = (x1 + w1).min(tl_x + tl_w);
                        let iy2 = (y1 + h1).min(tl_y + tl_h);
                        if ix2 <= ix1 || iy2 <= iy1 {
                            return Some(Ok(Some(JavaValue::Int(0))));
                        }
                        let tl_img = tl.image_id.and_then(|id| context.images.get(&id));
                        let tiles_per_row = tl_img
                            .map(|im| (im.width / tl.tile_width).max(1))
                            .unwrap_or(1);

                        let min_col = ((ix1 - tl_x) / tl.tile_width).max(0);
                        let max_col = ((ix2 - 1 - tl_x) / tl.tile_width).min(tl.columns - 1);
                        let min_row = ((iy1 - tl_y) / tl.tile_height).max(0);
                        let max_row = ((iy2 - 1 - tl_y) / tl.tile_height).min(tl.rows - 1);

                        for row in min_row..=max_row {
                            for col in min_col..=max_col {
                                let cell_val = tl.cells[(row * tl.columns + col) as usize];
                                let static_idx = if cell_val < 0 {
                                    let slot = (-cell_val - 1) as usize;
                                    tl.animated_tiles.get(slot).copied().unwrap_or(0)
                                } else {
                                    cell_val
                                };
                                if static_idx <= 0 {
                                    continue;
                                }
                                if !pixel_level {
                                    return Some(Ok(Some(JavaValue::Int(1))));
                                }
                                let cell_x1 = (tl_x + col * tl.tile_width).max(ix1);
                                let cell_y1 = (tl_y + row * tl.tile_height).max(iy1);
                                let cell_x2 = (tl_x + (col + 1) * tl.tile_width).min(ix2);
                                let cell_y2 = (tl_y + (row + 1) * tl.tile_height).min(iy2);
                                let tile_src_x =
                                    ((static_idx - 1) % tiles_per_row) * tl.tile_width;
                                let tile_src_y =
                                    ((static_idx - 1) / tiles_per_row) * tl.tile_height;
                                for py in cell_y1..cell_y2 {
                                    for px in cell_x1..cell_x2 {
                                        if sample_sprite_alpha(
                                            r, px, py, sx1, sy1, fw1, fh1, &img1, heap,
                                        ) == 0
                                        {
                                            continue;
                                        }
                                        let tl_alpha = if let Some(im) = tl_img {
                                            let tx =
                                                tile_src_x + (px - (tl_x + col * tl.tile_width));
                                            let ty =
                                                tile_src_y + (py - (tl_y + row * tl.tile_height));
                                            if tx >= 0
                                                && tx < im.width
                                                && ty >= 0
                                                && ty < im.height
                                            {
                                                ((im.pixels[(ty * im.width + tx) as usize] >> 24)
                                                    & 0xFF)
                                                    as u8
                                            } else {
                                                0
                                            }
                                        } else {
                                            255
                                        };
                                        if tl_alpha > 0 {
                                            return Some(Ok(Some(JavaValue::Int(1))));
                                        }
                                    }
                                }
                            }
                        }
                        return Some(Ok(Some(JavaValue::Int(0))));
                    } else if descriptor == "(Ljavax/microedition/lcdui/Image;IIZ)Z" {
                        let img_x = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                        let img_y = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                        let pixel_level =
                            args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                        let other_img = match context.images.get(&target_obj) {
                            Some(im) => im,
                            None => return Some(Ok(Some(JavaValue::Int(0)))),
                        };
                        let ix1 = x1.max(img_x);
                        let iy1 = y1.max(img_y);
                        let ix2 = (x1 + w1).min(img_x + other_img.width);
                        let iy2 = (y1 + h1).min(img_y + other_img.height);
                        if ix2 <= ix1 || iy2 <= iy1 {
                            return Some(Ok(Some(JavaValue::Int(0))));
                        }
                        if !pixel_level {
                            return Some(Ok(Some(JavaValue::Int(1))));
                        }
                        for py in iy1..iy2 {
                            for px in ix1..ix2 {
                                if sample_sprite_alpha(r, px, py, sx1, sy1, fw1, fh1, &img1, heap)
                                    == 0
                                {
                                    continue;
                                }
                                let ox = px - img_x;
                                let oy = py - img_y;
                                if ox >= 0
                                    && ox < other_img.width
                                    && oy >= 0
                                    && oy < other_img.height
                                {
                                    let a = (other_img.pixels[(oy * other_img.width + ox) as usize]
                                        >> 24)
                                        & 0xFF;
                                    if a > 0 {
                                        return Some(Ok(Some(JavaValue::Int(1))));
                                    }
                                }
                            }
                        }
                        return Some(Ok(Some(JavaValue::Int(0))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                _ => {}
            }
        }

        // 21c. javax/microedition/lcdui/game/LayerManager
        if cls == "javax/microedition/lcdui/game/LayerManager"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/LayerManager")
        {
            let lm_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    context.layer_managers.entry(lm_id).or_default();
                    return Some(Ok(None));
                }
                "append" => {
                    if let Some(layer_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let lm = context.layer_managers.entry(lm_id).or_default();
                        lm.layers.retain(|&id| id != layer_id);
                        lm.layers.push(layer_id);
                    }
                    return Some(Ok(None));
                }
                "insert" => {
                    let layer_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let idx = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(lid) = layer_id {
                        let lm = context.layer_managers.entry(lm_id).or_default();
                        lm.layers.retain(|&id| id != lid);
                        let pos = (idx as usize).min(lm.layers.len());
                        lm.layers.insert(pos, lid);
                    }
                    return Some(Ok(None));
                }
                "getLayerAt" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let lm = context.layer_managers.entry(lm_id).or_default();
                    if idx >= 0 && (idx as usize) < lm.layers.len() {
                        return Some(Ok(Some(JavaValue::Object(Some(lm.layers[idx as usize])))));
                    }
                    let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                    return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                }
                "getSize" => {
                    let lm = context.layer_managers.entry(lm_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(lm.layers.len() as i32))));
                }
                "remove" => {
                    if let Some(layer_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let lm = context.layer_managers.entry(lm_id).or_default();
                        lm.layers.retain(|&id| id != layer_id);
                    }
                    return Some(Ok(None));
                }
                "setViewWindow" => {
                    let vx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let vy = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let vw = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let vh = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let lm = context.layer_managers.entry(lm_id).or_default();
                    lm.view_x = vx;
                    lm.view_y = vy;
                    lm.view_w = vw;
                    lm.view_h = vh;
                    return Some(Ok(None));
                }
                "paint" => {
                    let g_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let px = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let py = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(gid) = g_id {
                        let lm_state = context.layer_managers.entry(lm_id).or_default().clone();
                        let layers_to_paint: Vec<ObjectId> =
                            lm_state.layers.into_iter().rev().collect();

                        for layer_id in layers_to_paint {
                            let visible =
                                heap.get_field(layer_id, "visible").as_int().unwrap_or(1) != 0;
                            if !visible {
                                continue;
                            }
                            let lx = heap.get_field(layer_id, "x").as_int().unwrap_or(0);
                            let ly = heap.get_field(layer_id, "y").as_int().unwrap_or(0);
                            let draw_x = px + (lx - lm_state.view_x);
                            let draw_y = py + (ly - lm_state.view_y);

                            // Check if this layer is a TiledLayer
                            if let Some(tl) = context.tiled_layers.get(&layer_id).cloned() {
                                if let Some(iid) = tl.image_id {
                                    if let Some(img) = context.images.get(&iid).cloned() {
                                        let tiles_per_row = (img.width / tl.tile_width).max(1);
                                        if let Some(gc) = context.graphics_contexts.get_mut(&gid) {
                                            let target = gc.target;
                                            let orig_clip_x = gc.graphics.clip_x;
                                            let orig_clip_y = gc.graphics.clip_y;
                                            let orig_clip_w = gc.graphics.clip_w;
                                            let orig_clip_h = gc.graphics.clip_h;

                                            if lm_state.view_w > 0 && lm_state.view_h > 0 {
                                                gc.graphics.clip_rect(
                                                    px,
                                                    py,
                                                    lm_state.view_w,
                                                    lm_state.view_h,
                                                );
                                            }

                                            let g_clone = gc.graphics.clone();
                                            with_graphics_target_mut(context, target, |buf| {
                                                for r in 0..tl.rows {
                                                    for c in 0..tl.columns {
                                                        let cell_val =
                                                            tl.cells[(r * tl.columns + c) as usize];
                                                        let static_idx = if cell_val < 0 {
                                                            let anim_slot =
                                                                (-cell_val - 1) as usize;
                                                            tl.animated_tiles
                                                                .get(anim_slot)
                                                                .copied()
                                                                .unwrap_or(0)
                                                        } else {
                                                            cell_val
                                                        };
                                                        if static_idx <= 0 {
                                                            continue;
                                                        }
                                                        let src_col =
                                                            (static_idx - 1) % tiles_per_row;
                                                        let src_row =
                                                            (static_idx - 1) / tiles_per_row;
                                                        let src_x = src_col * tl.tile_width;
                                                        let src_y = src_row * tl.tile_height;
                                                        let dest_x = draw_x + c * tl.tile_width;
                                                        let dest_y = draw_y + r * tl.tile_height;

                                                        g_clone.draw_region(
                                                            buf,
                                                            &img,
                                                            src_x,
                                                            src_y,
                                                            tl.tile_width,
                                                            tl.tile_height,
                                                            0,
                                                            dest_x,
                                                            dest_y,
                                                            0,
                                                        );
                                                    }
                                                }
                                            });

                                            if let Some(gc_rest) =
                                                context.graphics_contexts.get_mut(&gid)
                                            {
                                                gc_rest.graphics.clip_x = orig_clip_x;
                                                gc_rest.graphics.clip_y = orig_clip_y;
                                                gc_rest.graphics.clip_w = orig_clip_w;
                                                gc_rest.graphics.clip_h = orig_clip_h;
                                            }
                                        }
                                    }
                                }
                                continue;
                            }

                            let img_id =
                                heap.get_field(layer_id, "image").as_object().ok().flatten();
                            if let Some(iid) = img_id {
                                let fw = heap
                                    .get_field(layer_id, "frameWidth")
                                    .as_int()
                                    .ok()
                                    .unwrap_or(16)
                                    .max(1);
                                let fh = heap
                                    .get_field(layer_id, "frameHeight")
                                    .as_int()
                                    .ok()
                                    .unwrap_or(16)
                                    .max(1);
                                let frame =
                                    heap.get_field(layer_id, "frame").as_int().unwrap_or(0);
                                let transform = heap
                                    .get_field(layer_id, "transform")
                                    .as_int()
                                    .unwrap_or(0);

                                if let Some(img) = context.images.get(&iid).cloned() {
                                    let cols = (img.width / fw).max(1);
                                    let col = frame % cols;
                                    let row = frame / cols;
                                    let src_x = col * fw;
                                    let src_y = row * fh;

                                    if let Some(gc) = context.graphics_contexts.get_mut(&gid) {
                                        let target = gc.target;
                                        let orig_clip_x = gc.graphics.clip_x;
                                        let orig_clip_y = gc.graphics.clip_y;
                                        let orig_clip_w = gc.graphics.clip_w;
                                        let orig_clip_h = gc.graphics.clip_h;

                                        if lm_state.view_w > 0 && lm_state.view_h > 0 {
                                            gc.graphics.clip_rect(
                                                px,
                                                py,
                                                lm_state.view_w,
                                                lm_state.view_h,
                                            );
                                        }

                                        let g_clone = gc.graphics.clone();
                                        with_graphics_target_mut(context, target, |buf| {
                                            g_clone.draw_region(
                                                buf, &img, src_x, src_y, fw, fh, transform,
                                                draw_x, draw_y, 0,
                                            );
                                        });

                                        if let Some(gc_rest) =
                                            context.graphics_contexts.get_mut(&gid)
                                        {
                                            gc_rest.graphics.clip_x = orig_clip_x;
                                            gc_rest.graphics.clip_y = orig_clip_y;
                                            gc_rest.graphics.clip_w = orig_clip_w;
                                            gc_rest.graphics.clip_h = orig_clip_h;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        // 21d. javax/microedition/lcdui/game/TiledLayer
        if cls == "javax/microedition/lcdui/game/TiledLayer"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/TiledLayer")
        {
            let tl_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let cols = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let rows = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let img_id = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let tw = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let th = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let Some(img_obj_id) = img_id else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                    };
                    if cols <= 0 || rows <= 0 || tw <= 0 || th <= 0 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                    }

                    if let Some(img) = context.images.get(&img_obj_id) {
                        if img.width % tw != 0 || img.height % th != 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                        }
                    }

                    heap.set_field(tl_id, "columns", JavaValue::Int(cols));
                    heap.set_field(tl_id, "rows", JavaValue::Int(rows));
                    heap.set_field(tl_id, "tileWidth", JavaValue::Int(tw));
                    heap.set_field(tl_id, "tileHeight", JavaValue::Int(th));
                    heap.set_field(tl_id, "width", JavaValue::Int(cols * tw));
                    heap.set_field(tl_id, "height", JavaValue::Int(rows * th));
                    heap.set_field(tl_id, "x", JavaValue::Int(0));
                    heap.set_field(tl_id, "y", JavaValue::Int(0));
                    heap.set_field(tl_id, "visible", JavaValue::Int(1));
                    heap.set_field(tl_id, "image", JavaValue::Object(img_id));

                    context.tiled_layers.insert(
                        tl_id,
                        TiledLayerState {
                            columns: cols,
                            rows,
                            tile_width: tw,
                            tile_height: th,
                            image_id: img_id,
                            cells: vec![0; (cols * rows) as usize],
                            animated_tiles: Vec::new(),
                        },
                    );
                    return Some(Ok(None));
                }
                "setCell" => {
                    let col = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let row = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let tile_idx = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let (cols, rows, num_static, anim_count) = {
                        let tl = match context.tiled_layers.get(&tl_id) {
                            Some(t) => t,
                            None => return Some(Ok(None)),
                        };
                        let img_w = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.width)
                            .unwrap_or(16);
                        let img_h = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.height)
                            .unwrap_or(16);
                        let n_stat = (img_w / tl.tile_width) * (img_h / tl.tile_height);
                        (tl.columns, tl.rows, n_stat, tl.animated_tiles.len())
                    };

                    if col < 0 || col >= cols || row < 0 || row >= rows {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                    }

                    if tile_idx < 0 {
                        let anim_idx = (-tile_idx - 1) as usize;
                        if anim_idx >= anim_count {
                            let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                            return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                        }
                    } else if tile_idx > num_static {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                    }

                    if let Some(tl) = context.tiled_layers.get_mut(&tl_id) {
                        tl.cells[(row * cols + col) as usize] = tile_idx;
                        if let Some(wb) = context.whitebox.as_mut() {
                            wb.record_canvas_event(
                                crate::bridge::whitebox::CanvasObsKind::TiledCell,
                                tl_id.0,
                                col,
                                row,
                                tile_idx,
                            );
                        }
                    }
                    return Some(Ok(None));
                }
                "getCell" => {
                    let col = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let row = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(tl) = context.tiled_layers.get(&tl_id) {
                        if col < 0 || col >= tl.columns || row < 0 || row >= tl.rows {
                            let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                            return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                        }
                        let val = tl.cells[(row * tl.columns + col) as usize];
                        return Some(Ok(Some(JavaValue::Int(val))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "fillCells" => {
                    let col = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let row = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let num_cols = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let num_rows = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let tile_idx = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let (cols, rows, num_static, anim_count) = {
                        let tl = match context.tiled_layers.get(&tl_id) {
                            Some(t) => t,
                            None => return Some(Ok(None)),
                        };
                        let img_w = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.width)
                            .unwrap_or(16);
                        let img_h = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.height)
                            .unwrap_or(16);
                        let n_stat = (img_w / tl.tile_width) * (img_h / tl.tile_height);
                        (tl.columns, tl.rows, n_stat, tl.animated_tiles.len())
                    };

                    if num_cols < 0
                        || num_rows < 0
                        || col < 0
                        || col + num_cols > cols
                        || row < 0
                        || row + num_rows > rows
                    {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                    }

                    if tile_idx < 0 {
                        let anim_idx = (-tile_idx - 1) as usize;
                        if anim_idx >= anim_count {
                            let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                            return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                        }
                    } else if tile_idx > num_static {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                    }

                    if let Some(tl) = context.tiled_layers.get_mut(&tl_id) {
                        for r in row..row + num_rows {
                            for c in col..col + num_cols {
                                tl.cells[(r * cols + c) as usize] = tile_idx;
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "createAnimatedTile" => {
                    let static_idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let num_static = {
                        let tl = match context.tiled_layers.get(&tl_id) {
                            Some(t) => t,
                            None => return Some(Ok(Some(JavaValue::Int(-1)))),
                        };
                        let img_w = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.width)
                            .unwrap_or(16);
                        let img_h = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.height)
                            .unwrap_or(16);
                        (img_w / tl.tile_width) * (img_h / tl.tile_height)
                    };

                    if static_idx < 0 || static_idx > num_static {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                    }

                    if let Some(tl) = context.tiled_layers.get_mut(&tl_id) {
                        tl.animated_tiles.push(static_idx);
                        let anim_id = -(tl.animated_tiles.len() as i32);
                        return Some(Ok(Some(JavaValue::Int(anim_id))));
                    }
                    return Some(Ok(Some(JavaValue::Int(-1))));
                }
                "setAnimatedTile" => {
                    let anim_idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let static_idx = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let (num_static, anim_count) = {
                        let tl = match context.tiled_layers.get(&tl_id) {
                            Some(t) => t,
                            None => return Some(Ok(None)),
                        };
                        let img_w = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.width)
                            .unwrap_or(16);
                        let img_h = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|i| i.height)
                            .unwrap_or(16);
                        (
                            (img_w / tl.tile_width) * (img_h / tl.tile_height),
                            tl.animated_tiles.len(),
                        )
                    };

                    if anim_idx >= 0 {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                    }
                    let slot = (-anim_idx - 1) as usize;
                    if slot >= anim_count || static_idx < 0 || static_idx > num_static {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                    }

                    if let Some(tl) = context.tiled_layers.get_mut(&tl_id) {
                        tl.animated_tiles[slot] = static_idx;
                    }
                    return Some(Ok(None));
                }
                "getAnimatedTile" => {
                    let anim_idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if anim_idx >= 0 {
                        let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                        return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                    }
                    let slot = (-anim_idx - 1) as usize;
                    if let Some(tl) = context.tiled_layers.get(&tl_id) {
                        if slot >= tl.animated_tiles.len() {
                            let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                            return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                        }
                        return Some(Ok(Some(JavaValue::Int(tl.animated_tiles[slot]))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "setStaticTileSet" => {
                    let img_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let tw = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let th = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let Some(img_obj_id) = img_id else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                    };
                    if tw <= 0 || th <= 0 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                    }
                    let new_num_static = if let Some(img) = context.images.get(&img_obj_id) {
                        if img.width % tw != 0 || img.height % th != 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                        }
                        (img.width / tw) * (img.height / th)
                    } else {
                        1
                    };

                    if let Some(tl) = context.tiled_layers.get_mut(&tl_id) {
                        let old_num_static = tl
                            .image_id
                            .and_then(|id| context.images.get(&id))
                            .map(|im| (im.width / tl.tile_width.max(1)) * (im.height / tl.tile_height.max(1)))
                            .unwrap_or(0);
                        tl.image_id = img_id;
                        tl.tile_width = tw;
                        tl.tile_height = th;
                        if new_num_static < old_num_static {
                            tl.cells.fill(0);
                            tl.animated_tiles.clear();
                        }
                        heap.set_field(tl_id, "tileWidth", JavaValue::Int(tw));
                        heap.set_field(tl_id, "tileHeight", JavaValue::Int(th));
                        heap.set_field(tl_id, "width", JavaValue::Int(tl.columns * tw));
                        heap.set_field(tl_id, "height", JavaValue::Int(tl.rows * th));
                        heap.set_field(tl_id, "image", JavaValue::Object(img_id));
                    }
                    return Some(Ok(None));
                }
                "getColumns" => {
                    let cols = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.columns)
                        .unwrap_or_else(|| heap.get_field(tl_id, "columns").as_int().unwrap_or(0));
                    return Some(Ok(Some(JavaValue::Int(cols))));
                }
                "getRows" => {
                    let rows = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.rows)
                        .unwrap_or_else(|| heap.get_field(tl_id, "rows").as_int().unwrap_or(0));
                    return Some(Ok(Some(JavaValue::Int(rows))));
                }
                "getCellWidth" => {
                    let tw = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.tile_width)
                        .unwrap_or_else(|| heap.get_field(tl_id, "tileWidth").as_int().unwrap_or(16));
                    return Some(Ok(Some(JavaValue::Int(tw))));
                }
                "getCellHeight" => {
                    let th = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.tile_height)
                        .unwrap_or_else(|| heap.get_field(tl_id, "tileHeight").as_int().unwrap_or(16));
                    return Some(Ok(Some(JavaValue::Int(th))));
                }
                "getWidth" => {
                    let w = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.columns * tl.tile_width)
                        .unwrap_or_else(|| heap.get_field(tl_id, "width").as_int().unwrap_or(16));
                    return Some(Ok(Some(JavaValue::Int(w))));
                }
                "getHeight" => {
                    let h = context
                        .tiled_layers
                        .get(&tl_id)
                        .map(|tl| tl.rows * tl.tile_height)
                        .unwrap_or_else(|| heap.get_field(tl_id, "height").as_int().unwrap_or(16));
                    return Some(Ok(Some(JavaValue::Int(h))));
                }
                "getX" => {
                    let x = heap.get_field(tl_id, "x").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(x))));
                }
                "getY" => {
                    let y = heap.get_field(tl_id, "y").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(y))));
                }
                "setPosition" => {
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(tl_id, "x", JavaValue::Int(x));
                    heap.set_field(tl_id, "y", JavaValue::Int(y));
                    if let Some(wb) = context.whitebox.as_mut() {
                        wb.record_canvas_event(
                            crate::bridge::whitebox::CanvasObsKind::LayerPosition,
                            tl_id.0,
                            x,
                            y,
                            0,
                        );
                    }
                    return Some(Ok(None));
                }
                "move" => {
                    let dx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dy = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let x = heap.get_field(tl_id, "x").as_int().unwrap_or(0);
                    let y = heap.get_field(tl_id, "y").as_int().unwrap_or(0);
                    let nx = x + dx;
                    let ny = y + dy;
                    heap.set_field(tl_id, "x", JavaValue::Int(nx));
                    heap.set_field(tl_id, "y", JavaValue::Int(ny));
                    if let Some(wb) = context.whitebox.as_mut() {
                        wb.record_canvas_event(
                            crate::bridge::whitebox::CanvasObsKind::LayerPosition,
                            tl_id.0,
                            nx,
                            ny,
                            0,
                        );
                    }
                    return Some(Ok(None));
                }
                "setVisible" => {
                    let v = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    heap.set_field(tl_id, "visible", JavaValue::Int(v));
                    return Some(Ok(None));
                }
                "isVisible" => {
                    let v = heap.get_field(tl_id, "visible").as_int().unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "paint" => {
                    let g_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let (Some(gid), Some(tl)) =
                        (g_id, context.tiled_layers.get(&tl_id).cloned())
                    {
                        let visible = heap.get_field(tl_id, "visible").as_int().unwrap_or(1) != 0;
                        if !visible {
                            return Some(Ok(None));
                        }
                        let lx = heap.get_field(tl_id, "x").as_int().unwrap_or(0);
                        let ly = heap.get_field(tl_id, "y").as_int().unwrap_or(0);

                        if let Some(iid) = tl.image_id {
                            if let Some(img) = context.images.get(&iid).cloned() {
                                let tiles_per_row = (img.width / tl.tile_width).max(1);
                                if let Some(gc) = context.graphics_contexts.get(&gid) {
                                    let target = gc.target;
                                    let g_clone = gc.graphics.clone();

                                    with_graphics_target_mut(context, target, |target_pixels| {
                                        for r in 0..tl.rows {
                                            for c in 0..tl.columns {
                                                let cell_val =
                                                    tl.cells[(r * tl.columns + c) as usize];
                                                let static_idx = if cell_val < 0 {
                                                    let anim_slot =
                                                        (-cell_val - 1) as usize;
                                                    tl.animated_tiles
                                                        .get(anim_slot)
                                                        .copied()
                                                        .unwrap_or(0)
                                                } else {
                                                    cell_val
                                                };
                                                if static_idx <= 0 {
                                                    continue;
                                                }
                                                let src_col =
                                                    (static_idx - 1) % tiles_per_row;
                                                let src_row =
                                                    (static_idx - 1) / tiles_per_row;
                                                let src_x = src_col * tl.tile_width;
                                                let src_y = src_row * tl.tile_height;
                                                let dest_x = lx + c * tl.tile_width;
                                                let dest_y = ly + r * tl.tile_height;

                                                g_clone.draw_region(
                                                    target_pixels,
                                                    &img,
                                                    src_x,
                                                    src_y,
                                                    tl.tile_width,
                                                    tl.tile_height,
                                                    0,
                                                    dest_x,
                                                    dest_y,
                                                    0,
                                                );
                                            }
                                        }
                                    });
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        // 22. Graphics
        if cls == "javax/microedition/lcdui/Graphics" {
            let g_id = receiver.unwrap_or(ObjectId(0));
            context.get_or_create_graphics(g_id, GraphicsTarget::Display);
            let target = context
                .graphics_contexts
                .get(&g_id)
                .map(|gc| gc.target)
                .unwrap_or(GraphicsTarget::Display);

            match method_name {
                "setColor" => {
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        if args.len() == 1 {
                            let rgb = args[0].as_int().unwrap_or(0);
                            gc.graphics.set_color_rgb(rgb);
                        } else if args.len() >= 3 {
                            let r = args[0].as_int().unwrap_or(0) as u8;
                            let g = args[1].as_int().unwrap_or(0) as u8;
                            let b = args[2].as_int().unwrap_or(0) as u8;
                            gc.graphics.current_color = make_rgba(r, g, b, 255);
                        }
                    }
                    return Some(Ok(None));
                }
                "getColor" => {
                    if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let (r, g, b, _) = unpack_rgba(gc.graphics.current_color);
                        let rgb = ((r as i32) << 16) | ((g as i32) << 8) | (b as i32);
                        return Some(Ok(Some(JavaValue::Int(rgb))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "getRedComponent" => {
                    let r = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| unpack_rgba(gc.graphics.current_color).0 as i32)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(r))));
                }
                "getGreenComponent" => {
                    let g = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| unpack_rgba(gc.graphics.current_color).1 as i32)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(g))));
                }
                "getBlueComponent" => {
                    let b = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| unpack_rgba(gc.graphics.current_color).2 as i32)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(b))));
                }
                "getDisplayColor" => {
                    let color = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(color & 0x00FF_FFFF))));
                }
                "setGrayScale" => {
                    let gray = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).clamp(0, 255) as u8;
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.current_color = make_rgba(gray, gray, gray, 255);
                    }
                    return Some(Ok(None));
                }
                "getGrayScale" => {
                    let gray = if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let (r, g, b, _) = unpack_rgba(gc.graphics.current_color);
                        (0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32)).round() as i32
                    } else {
                        0
                    };
                    return Some(Ok(Some(JavaValue::Int(gray.clamp(0, 255)))));
                }
                "setStrokeStyle" => {
                    let style = args.first().and_then(|v| v.as_int().ok()).unwrap_or(-1);
                    if style != 0 && style != 1 {
                        let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                        return Some(Err(format!(
                            "EXC:java/lang/IllegalArgumentException:{}",
                            exc.0
                        )));
                    }
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.stroke_style = style;
                    }
                    return Some(Ok(None));
                }
                "getStrokeStyle" => {
                    let style = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.stroke_style)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(style))));
                }
                "translate" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.translate(x, y);
                    }
                    return Some(Ok(None));
                }
                "getTranslateX" => {
                    let tx = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.trans_x)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(tx))));
                }
                "getTranslateY" => {
                    let ty = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.trans_y)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(ty))));
                }
                "setClip" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.set_clip(x, y, w, h);
                    }
                    return Some(Ok(None));
                }
                "clipRect" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                        gc.graphics.clip_rect(x, y, w, h);
                    }
                    return Some(Ok(None));
                }
                "getClipX" => {
                    let cx = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clip_x - gc.graphics.trans_x)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(cx))));
                }
                "getClipY" => {
                    let cy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clip_y - gc.graphics.trans_y)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(cy))));
                }
                "getClipWidth" => {
                    let cw = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clip_w)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(cw))));
                }
                "getClipHeight" => {
                    let ch = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clip_h)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(ch))));
                }
                "fillRect" => {
                    context.fill_rect_count = context.fill_rect_count.wrapping_add(1);
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let w = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let h = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let g_copy = gc.graphics.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.fill_rect(buf, x, y, w, h);
                        });
                    }
                    return Some(Ok(None));
                }
                "drawRect" => {
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let w = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let h = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let g_copy = gc.graphics.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.draw_rect(buf, x, y, w, h);
                        });
                    }
                    return Some(Ok(None));
                }
                "drawLine" => {
                    let x1 = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y1 = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let x2 = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y2 = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(gc) = context.graphics_contexts.get(&g_id) {
                        let g_copy = gc.graphics.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.draw_line(buf, x1, y1, x2, y2);
                        });
                    }
                    return Some(Ok(None));
                }
                "drawImage" => {
                    context.draw_image_count = context.draw_image_count.wrapping_add(1);
                    let img_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let x = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let anchor = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(src_id) = img_id {
                        let src_img = if let Some(img) = context.images.get(&src_id) {
                            img.clone()
                        } else {
                            Image::new_immutable(1, 1, vec![0])
                        };
                        if let Some(gc) = context.graphics_contexts.get(&g_id) {
                            let g_copy = gc.graphics.clone();
                            let tx = g_copy.trans_x;
                            let ty = g_copy.trans_y;
                            with_graphics_target_mut(context, target, |buf| {
                                g_copy.draw_image(buf, &src_img, x, y, anchor);
                            });
                            if matches!(
                                target,
                                GraphicsTarget::Display | GraphicsTarget::GameCanvas(_)
                            ) {
                                if let Some(wb) = context.whitebox.as_mut() {
                                    wb.record_canvas_event(
                                        crate::bridge::whitebox::CanvasObsKind::DrawImage,
                                        src_id.0,
                                        x + tx,
                                        y + ty,
                                        anchor,
                                    );
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "drawRegion" => {
                    context.draw_region_count = context.draw_region_count.wrapping_add(1);
                    let img_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let src_x = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let src_y = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let w = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let h = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let transform = args.get(5).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dst_x = args.get(6).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let dst_y = args.get(7).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let anchor = args.get(8).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(src_id) = img_id {
                        let src_img = if let Some(img) = context.images.get(&src_id) {
                            img.clone()
                        } else {
                            Image::new_immutable(1, 1, vec![0])
                        };
                        if let Some(gc) = context.graphics_contexts.get(&g_id) {
                            let g_copy = gc.graphics.clone();
                            let tx = g_copy.trans_x;
                            let ty = g_copy.trans_y;
                            with_graphics_target_mut(context, target, |buf| {
                                g_copy.draw_region(
                                    buf, &src_img, src_x, src_y, w, h, transform, dst_x, dst_y,
                                    anchor,
                                );
                            });
                            if matches!(
                                target,
                                GraphicsTarget::Display | GraphicsTarget::GameCanvas(_)
                            ) {
                                if let Some(wb) = context.whitebox.as_mut() {
                                    wb.record_canvas_event(
                                        crate::bridge::whitebox::CanvasObsKind::DrawRegion,
                                        src_id.0,
                                        dst_x + tx,
                                        dst_y + ty,
                                        (src_x << 16) ^ src_y,
                                    );
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "drawRGB" => {
                    let rgb_arr_id = args[0].as_object().ok().flatten();
                    let offset = args[1].as_int().unwrap_or(0);
                    let scanlength = args[2].as_int().unwrap_or(0);
                    let x = args[3].as_int().unwrap_or(0);
                    let y = args[4].as_int().unwrap_or(0);
                    let width = args[5].as_int().unwrap_or(0);
                    let height = args[6].as_int().unwrap_or(0);
                    let process_alpha = args[7].as_int().unwrap_or(0) != 0;

                    if let Some(aid) = rgb_arr_id {
                        if let Some(ObjectData::Array(ArrayData::Int(data))) =
                            heap.get(aid).cloned()
                        {
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                g_copy.draw_rgb_signed(
                                    buf,
                                    &data,
                                    offset,
                                    scanlength,
                                    x,
                                    y,
                                    width,
                                    height,
                                    process_alpha,
                                );
                            });
                        }
                    }
                    return Some(Ok(None));
                }
                "copyArea" => {
                    let sx = args[0].as_int().unwrap_or(0);
                    let sy = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    let dx = args[4].as_int().unwrap_or(0);
                    let dy = args[5].as_int().unwrap_or(0);
                    let anchor = args[6].as_int().unwrap_or(0);

                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        g_copy.copy_area(buf, sx, sy, w, h, dx, dy, anchor);
                    });
                    return Some(Ok(None));
                }
                "drawString" => {
                    context.draw_string_count = context.draw_string_count.wrapping_add(1);
                    let str_id = args[0].as_object().ok().flatten();
                    let x = args[1].as_int().unwrap_or(0);
                    let y = args[2].as_int().unwrap_or(0);
                    let anchor = args[3].as_int().unwrap_or(0);

                    if let Some(sid) = str_id {
                        if let Some(s) = heap.get_string_utf8(sid) {
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                g_copy.draw_string(buf, &s, x, y, anchor);
                            });
                            if let Some(wb) = context.whitebox.as_mut() {
                                wb.record_text(
                                    s,
                                    x + g_copy.trans_x,
                                    y + g_copy.trans_y,
                                    anchor,
                                    graphics_target_name(target),
                                );
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "drawSubstring" => {
                    context.draw_string_count = context.draw_string_count.wrapping_add(1);
                    let str_id = args[0].as_object().ok().flatten();
                    let offset = args[1].as_int().unwrap_or(0) as usize;
                    let len = args[2].as_int().unwrap_or(0) as usize;
                    let x = args[3].as_int().unwrap_or(0);
                    let y = args[4].as_int().unwrap_or(0);
                    let anchor = args[5].as_int().unwrap_or(0);

                    if let Some(sid) = str_id {
                        if let Some(s) = heap.get_string_utf8(sid) {
                            let sub: String = s.chars().skip(offset).take(len).collect();
                            let g_copy = context
                                .graphics_contexts
                                .get(&g_id)
                                .map(|gc| gc.graphics.clone())
                                .unwrap_or_else(|| context.graphics.clone());
                            with_graphics_target_mut(context, target, |buf| {
                                g_copy.draw_string(buf, &sub, x, y, anchor);
                            });
                            if let Some(wb) = context.whitebox.as_mut() {
                                wb.record_text(
                                    sub,
                                    x + g_copy.trans_x,
                                    y + g_copy.trans_y,
                                    anchor,
                                    graphics_target_name(target),
                                );
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "drawChar" => {
                    context.draw_string_count = context.draw_string_count.wrapping_add(1);
                    let ch = args[0].as_int().unwrap_or(0) as u32;
                    let x = args[1].as_int().unwrap_or(0);
                    let y = args[2].as_int().unwrap_or(0);
                    let anchor = args[3].as_int().unwrap_or(0);

                    if let Some(c) = char::from_u32(ch) {
                        let g_copy = context
                            .graphics_contexts
                            .get(&g_id)
                            .map(|gc| gc.graphics.clone())
                            .unwrap_or_else(|| context.graphics.clone());
                        let s = c.to_string();
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.draw_string(buf, &s, x, y, anchor);
                        });
                        if let Some(wb) = context.whitebox.as_mut() {
                            wb.record_text(
                                s,
                                x + g_copy.trans_x,
                                y + g_copy.trans_y,
                                anchor,
                                graphics_target_name(target),
                            );
                        }
                    }
                    return Some(Ok(None));
                }
                "drawChars" => {
                    context.draw_string_count = context.draw_string_count.wrapping_add(1);
                    let data_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let offset = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let x = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(4).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let anchor = args.get(5).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    if let Some(did) = data_id {
                        if let Some(ObjectData::Array(ArrayData::Char(chars))) = heap.get(did) {
                            if offset < chars.len() {
                                let slice_len = len.min(chars.len() - offset);
                                let s = String::from_utf16_lossy(&chars[offset..offset + slice_len]);
                                let g_copy = context
                                    .graphics_contexts
                                    .get(&g_id)
                                    .map(|gc| gc.graphics.clone())
                                    .unwrap_or_else(|| context.graphics.clone());
                                with_graphics_target_mut(context, target, |buf| {
                                    g_copy.draw_string(buf, &s, x, y, anchor);
                                });
                                if let Some(wb) = context.whitebox.as_mut() {
                                    wb.record_text(
                                        s,
                                        x + g_copy.trans_x,
                                        y + g_copy.trans_y,
                                        anchor,
                                        graphics_target_name(target),
                                    );
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "getFont" => {
                    let font_spec = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.font)
                        .unwrap_or_default();
                    let font_id = heap.alloc_instance("javax/microedition/lcdui/Font");
                    heap.set_field(font_id, "face", JavaValue::Int(font_spec.face));
                    heap.set_field(font_id, "style", JavaValue::Int(font_spec.style));
                    heap.set_field(font_id, "size", JavaValue::Int(font_spec.size));
                    return Some(Ok(Some(JavaValue::Object(Some(font_id)))));
                }
                "setFont" => {
                    if let Some(font_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let face = heap.get_field(font_id, "face").as_int().unwrap_or(0);
                        let style = heap.get_field(font_id, "style").as_int().unwrap_or(0);
                        let size = heap.get_field(font_id, "size").as_int().unwrap_or(0);
                        if let Some(gc) = context.graphics_contexts.get_mut(&g_id) {
                            gc.graphics.font = FontSpec::new(face, style, size);
                        }
                    }
                    return Some(Ok(None));
                }
                "fillRoundRect" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    let arc_w = args[4].as_int().unwrap_or(0);
                    let arc_h = args[5].as_int().unwrap_or(0);
                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        g_copy.fill_round_rect(buf, x, y, w, h, arc_w, arc_h);
                    });
                    return Some(Ok(None));
                }
                "drawRoundRect" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    let arc_w = args[4].as_int().unwrap_or(0);
                    let arc_h = args[5].as_int().unwrap_or(0);
                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        g_copy.draw_round_rect(buf, x, y, w, h, arc_w, arc_h);
                    });
                    return Some(Ok(None));
                }
                "fillTriangle" => {
                    let x1 = args[0].as_int().unwrap_or(0);
                    let y1 = args[1].as_int().unwrap_or(0);
                    let x2 = args[2].as_int().unwrap_or(0);
                    let y2 = args[3].as_int().unwrap_or(0);
                    let x3 = args[4].as_int().unwrap_or(0);
                    let y3 = args[5].as_int().unwrap_or(0);

                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        g_copy.fill_triangle(buf, x1, y1, x2, y2, x3, y3);
                    });
                    return Some(Ok(None));
                }
                "drawTriangle" => {
                    let x1 = args[0].as_int().unwrap_or(0);
                    let y1 = args[1].as_int().unwrap_or(0);
                    let x2 = args[2].as_int().unwrap_or(0);
                    let y2 = args[3].as_int().unwrap_or(0);
                    let x3 = args[4].as_int().unwrap_or(0);
                    let y3 = args[5].as_int().unwrap_or(0);

                    let g_copy = context
                        .graphics_contexts
                        .get(&g_id)
                        .map(|gc| gc.graphics.clone())
                        .unwrap_or_else(|| context.graphics.clone());
                    with_graphics_target_mut(context, target, |buf| {
                        g_copy.draw_triangle(buf, x1, y1, x2, y2, x3, y3);
                    });
                    return Some(Ok(None));
                }
                "fillArc" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    let start_angle = args[4].as_int().unwrap_or(0);
                    let arc_angle = args[5].as_int().unwrap_or(0);
                    if w > 0 && h > 0 {
                        let g_copy = context
                            .graphics_contexts
                            .get(&g_id)
                            .map(|gc| gc.graphics.clone())
                            .unwrap_or_else(|| context.graphics.clone());
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.fill_arc(buf, x, y, w, h, start_angle, arc_angle);
                        });
                    }
                    return Some(Ok(None));
                }
                "drawArc" => {
                    let x = args[0].as_int().unwrap_or(0);
                    let y = args[1].as_int().unwrap_or(0);
                    let w = args[2].as_int().unwrap_or(0);
                    let h = args[3].as_int().unwrap_or(0);
                    let start_angle = args[4].as_int().unwrap_or(0);
                    let arc_angle = args[5].as_int().unwrap_or(0);
                    if w > 0 && h > 0 {
                        let g_copy = context
                            .graphics_contexts
                            .get(&g_id)
                            .map(|gc| gc.graphics.clone())
                            .unwrap_or_else(|| context.graphics.clone());
                        with_graphics_target_mut(context, target, |buf| {
                            g_copy.draw_arc(buf, x, y, w, h, start_angle, arc_angle);
                        });
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }


        None
    }
}
