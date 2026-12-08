//! MascotCapsule Micro3D v3 classes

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
    pub(in crate::bridge) fn dispatch_mascot(
        cls: &String,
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
        // MascotCapsule Micro3D v3 (com/mascotcapsule/micro3d/v3/*)
        if cls == "com/mascotcapsule/micro3d/v3/Util3D" {
            match method_name {
                "sin" => {
                    let a = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(crate::m3d::MascotUtil3D::sin(a)))));
                }
                "cos" => {
                    let a = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(crate::m3d::MascotUtil3D::cos(a)))));
                }
                "sqrt" => {
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(crate::m3d::MascotUtil3D::sqrt(x)))));
                }
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/Vector3D" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if args.len() >= 3 {
                        let x = args[0].as_int().unwrap_or(0);
                        let y = args[1].as_int().unwrap_or(0);
                        let z = args[2].as_int().unwrap_or(0);
                        heap.set_field(r, "x", JavaValue::Int(x));
                        heap.set_field(r, "y", JavaValue::Int(y));
                        heap.set_field(r, "z", JavaValue::Int(z));
                    } else if let Some(other_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let x = heap.get_field(other_id, "x").as_int().unwrap_or(0);
                        let y = heap.get_field(other_id, "y").as_int().unwrap_or(0);
                        let z = heap.get_field(other_id, "z").as_int().unwrap_or(0);
                        heap.set_field(r, "x", JavaValue::Int(x));
                        heap.set_field(r, "y", JavaValue::Int(y));
                        heap.set_field(r, "z", JavaValue::Int(z));
                    }
                    return Some(Ok(None));
                }
                "getX" => return Some(Ok(Some(heap.get_field(r, "x")))),
                "getY" => return Some(Ok(Some(heap.get_field(r, "y")))),
                "getZ" => return Some(Ok(Some(heap.get_field(r, "z")))),
                "setX" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "x", *v);
                    }
                    return Some(Ok(None));
                }
                "setY" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "y", *v);
                    }
                    return Some(Ok(None));
                }
                "setZ" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "z", *v);
                    }
                    return Some(Ok(None));
                }
                "set" => {
                    if args.len() >= 3 {
                        heap.set_field(r, "x", args[0]);
                        heap.set_field(r, "y", args[1]);
                        heap.set_field(r, "z", args[2]);
                    } else if let Some(other_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let x = heap.get_field(other_id, "x");
                        let y = heap.get_field(other_id, "y");
                        let z = heap.get_field(other_id, "z");
                        heap.set_field(r, "x", x);
                        heap.set_field(r, "y", y);
                        heap.set_field(r, "z", z);
                    }
                    return Some(Ok(None));
                }
                "unit" => {
                    let x = heap.get_field(r, "x").as_int().unwrap_or(0) as f64;
                    let y = heap.get_field(r, "y").as_int().unwrap_or(0) as f64;
                    let z = heap.get_field(r, "z").as_int().unwrap_or(0) as f64;
                    let len = (x * x + y * y + z * z).sqrt();
                    if len > 1e-6 {
                        heap.set_field(r, "x", JavaValue::Int(((x * 4096.0) / len).round() as i32));
                        heap.set_field(r, "y", JavaValue::Int(((y * 4096.0) / len).round() as i32));
                        heap.set_field(r, "z", JavaValue::Int(((z * 4096.0) / len).round() as i32));
                    }
                    return Some(Ok(None));
                }
                "innerProduct" => {
                    if args.len() == 2 {
                        let a = args[0].as_object().ok().flatten().unwrap_or(r);
                        let b = args[1].as_object().ok().flatten().unwrap_or(r);
                        let ax = heap.get_field(a, "x").as_int().unwrap_or(0) as i64;
                        let ay = heap.get_field(a, "y").as_int().unwrap_or(0) as i64;
                        let az = heap.get_field(a, "z").as_int().unwrap_or(0) as i64;
                        let bx = heap.get_field(b, "x").as_int().unwrap_or(0) as i64;
                        let by = heap.get_field(b, "y").as_int().unwrap_or(0) as i64;
                        let bz = heap.get_field(b, "z").as_int().unwrap_or(0) as i64;
                        return Some(Ok(Some(JavaValue::Int((ax * bx + ay * by + az * bz) as i32))));
                    } else if let Some(b) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let ax = heap.get_field(r, "x").as_int().unwrap_or(0) as i64;
                        let ay = heap.get_field(r, "y").as_int().unwrap_or(0) as i64;
                        let az = heap.get_field(r, "z").as_int().unwrap_or(0) as i64;
                        let bx = heap.get_field(b, "x").as_int().unwrap_or(0) as i64;
                        let by = heap.get_field(b, "y").as_int().unwrap_or(0) as i64;
                        let bz = heap.get_field(b, "z").as_int().unwrap_or(0) as i64;
                        return Some(Ok(Some(JavaValue::Int((ax * bx + ay * by + az * bz) as i32))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "outerProduct" => {
                    let (a, b) = if args.len() >= 2 {
                        (
                            args[0].as_object().ok().flatten().unwrap_or(r),
                            args[1].as_object().ok().flatten().unwrap_or(r),
                        )
                    } else {
                        (
                            r,
                            args.first()
                                .and_then(|v| v.as_object().ok())
                                .flatten()
                                .unwrap_or(r),
                        )
                    };
                    let ax = heap.get_field(a, "x").as_int().unwrap_or(0) as i64;
                    let ay = heap.get_field(a, "y").as_int().unwrap_or(0) as i64;
                    let az = heap.get_field(a, "z").as_int().unwrap_or(0) as i64;
                    let bx = heap.get_field(b, "x").as_int().unwrap_or(0) as i64;
                    let by = heap.get_field(b, "y").as_int().unwrap_or(0) as i64;
                    let bz = heap.get_field(b, "z").as_int().unwrap_or(0) as i64;
                    heap.set_field(r, "x", JavaValue::Int((ay * bz - az * by) as i32));
                    heap.set_field(r, "y", JavaValue::Int((az * bx - ax * bz) as i32));
                    heap.set_field(r, "z", JavaValue::Int((ax * by - ay * bx) as i32));
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/AffineTrans" {
            let r = receiver.unwrap_or(ObjectId(0));
            let init_identity = |id: ObjectId, heap: &mut Heap| {
                heap.set_field(id, "m00", JavaValue::Int(4096));
                heap.set_field(id, "m01", JavaValue::Int(0));
                heap.set_field(id, "m02", JavaValue::Int(0));
                heap.set_field(id, "m03", JavaValue::Int(0));
                heap.set_field(id, "m10", JavaValue::Int(0));
                heap.set_field(id, "m11", JavaValue::Int(4096));
                heap.set_field(id, "m12", JavaValue::Int(0));
                heap.set_field(id, "m13", JavaValue::Int(0));
                heap.set_field(id, "m20", JavaValue::Int(0));
                heap.set_field(id, "m21", JavaValue::Int(0));
                heap.set_field(id, "m22", JavaValue::Int(4096));
                heap.set_field(id, "m23", JavaValue::Int(0));
            };
            match method_name {
                "<init>" | "setIdentity" => {
                    init_identity(r, heap);
                    return Some(Ok(None));
                }
                "transform" | "transPoint" => {
                    if let Some(v_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let vx = heap.get_field(v_id, "x").as_int().unwrap_or(0) as i64;
                        let vy = heap.get_field(v_id, "y").as_int().unwrap_or(0) as i64;
                        let vz = heap.get_field(v_id, "z").as_int().unwrap_or(0) as i64;
                        let m00 = heap.get_field(r, "m00").as_int().unwrap_or(4096) as i64;
                        let m01 = heap.get_field(r, "m01").as_int().unwrap_or(0) as i64;
                        let m02 = heap.get_field(r, "m02").as_int().unwrap_or(0) as i64;
                        let m03 = heap.get_field(r, "m03").as_int().unwrap_or(0) as i64;
                        let m10 = heap.get_field(r, "m10").as_int().unwrap_or(0) as i64;
                        let m11 = heap.get_field(r, "m11").as_int().unwrap_or(4096) as i64;
                        let m12 = heap.get_field(r, "m12").as_int().unwrap_or(0) as i64;
                        let m13 = heap.get_field(r, "m13").as_int().unwrap_or(0) as i64;
                        let m20 = heap.get_field(r, "m20").as_int().unwrap_or(0) as i64;
                        let m21 = heap.get_field(r, "m21").as_int().unwrap_or(0) as i64;
                        let m22 = heap.get_field(r, "m22").as_int().unwrap_or(4096) as i64;
                        let m23 = heap.get_field(r, "m23").as_int().unwrap_or(0) as i64;
                        let ox = ((m00 * vx + m01 * vy + m02 * vz + 2048) >> 12) + m03;
                        let oy = ((m10 * vx + m11 * vy + m12 * vz + 2048) >> 12) + m13;
                        let oz = ((m20 * vx + m21 * vy + m22 * vz + 2048) >> 12) + m23;
                        let out_id = args
                            .get(1)
                            .and_then(|v| v.as_object().ok())
                            .flatten()
                            .unwrap_or_else(|| {
                                heap.alloc_instance("com/mascotcapsule/micro3d/v3/Vector3D")
                            });
                        heap.set_field(out_id, "x", JavaValue::Int(ox as i32));
                        heap.set_field(out_id, "y", JavaValue::Int(oy as i32));
                        heap.set_field(out_id, "z", JavaValue::Int(oz as i32));
                        return Some(Ok(Some(JavaValue::Object(Some(out_id)))));
                    }
                    let out_id = heap.alloc_instance("com/mascotcapsule/micro3d/v3/Vector3D");
                    return Some(Ok(Some(JavaValue::Object(Some(out_id)))));
                }
                "rotationX" | "setRotationX" => {
                    let a = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = crate::m3d::MascotUtil3D::sin(a);
                    let c = crate::m3d::MascotUtil3D::cos(a);
                    init_identity(r, heap);
                    heap.set_field(r, "m11", JavaValue::Int(c));
                    heap.set_field(r, "m12", JavaValue::Int(-s));
                    heap.set_field(r, "m21", JavaValue::Int(s));
                    heap.set_field(r, "m22", JavaValue::Int(c));
                    return Some(Ok(None));
                }
                "rotationY" | "setRotationY" => {
                    let a = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = crate::m3d::MascotUtil3D::sin(a);
                    let c = crate::m3d::MascotUtil3D::cos(a);
                    init_identity(r, heap);
                    heap.set_field(r, "m00", JavaValue::Int(c));
                    heap.set_field(r, "m02", JavaValue::Int(s));
                    heap.set_field(r, "m20", JavaValue::Int(-s));
                    heap.set_field(r, "m22", JavaValue::Int(c));
                    return Some(Ok(None));
                }
                "rotationZ" | "setRotationZ" => {
                    let a = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s = crate::m3d::MascotUtil3D::sin(a);
                    let c = crate::m3d::MascotUtil3D::cos(a);
                    init_identity(r, heap);
                    heap.set_field(r, "m00", JavaValue::Int(c));
                    heap.set_field(r, "m01", JavaValue::Int(-s));
                    heap.set_field(r, "m10", JavaValue::Int(s));
                    heap.set_field(r, "m11", JavaValue::Int(c));
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        // 29. MascotCapsule Micro3D v3 dedicated classes
        if cls == "com/mascotcapsule/micro3d/v3/Graphics3D" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "bound", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "bind" => {
                    if let Some(g_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let target = context
                            .graphics_contexts
                            .get(&g_id)
                            .map(|gc| gc.target)
                            .unwrap_or(GraphicsTarget::Display);
                        context.m3g_bound_target = Some(target);
                    } else {
                        context.m3g_bound_target = Some(GraphicsTarget::Display);
                    }
                    heap.set_field(r, "bound", JavaValue::Int(1));
                    return Some(Ok(None));
                }
                "release" => {
                    context.m3g_bound_target = None;
                    heap.set_field(r, "bound", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "renderPrimitives" => {
                    // renderPrimitives(Texture, x, y, FigureLayout, Effect3D, command, numPrimitives, vertices[], normals[], texCoords[], colors[])
                    let command = args.get(5).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let num_prims = args
                        .get(6)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(command & 0xFF)
                        .clamp(0, 2048) as usize;
                    let prim_type = (command >> 24) & 0x0F; // 4=TRIANGLES, 5=QUADS
                    let verts = args
                        .get(7)
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| match heap.get(id) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                            _ => None,
                        });
                    let colors = args
                        .get(10)
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| match heap.get(id) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                            _ => None,
                        });

                    if let Some(v_arr) = verts {
                        let scale = 1.0f32 / 256.0;
                        let mvp = crate::m3d::Mat4::identity();
                        let make_v = |idx: usize, col: u32| -> crate::m3d::Vertex3D {
                            let x = v_arr.get(idx * 3).copied().unwrap_or(0) as f32 * scale;
                            let y = v_arr.get(idx * 3 + 1).copied().unwrap_or(0) as f32 * scale;
                            let z = (v_arr.get(idx * 3 + 2).copied().unwrap_or(0) as f32 * scale)
                                .clamp(-0.99, 0.99);
                            crate::m3d::Vertex3D {
                                pos: [x, y, z],
                                uv: [0.0, 0.0],
                                color: col,
                            }
                        };
                        let prim_color = |p: usize| -> u32 {
                            let rgb = colors
                                .as_ref()
                                .and_then(|c| c.get(p).or_else(|| c.first()))
                                .copied()
                                .unwrap_or(0x00FF_FFFF) as u32;
                            let r_c = ((rgb >> 16) & 0xFF) as u8;
                            let g_c = ((rgb >> 8) & 0xFF) as u8;
                            let b_c = (rgb & 0xFF) as u8;
                            make_rgba(r_c, g_c, b_c, 255)
                        };

                        if prim_type == 5 {
                            // PRIMITVE_QUADS: 4 vertices per quad -> 2 triangles
                            for p in 0..num_prims {
                                let base = p * 4;
                                if (base + 3) * 3 + 2 >= v_arr.len() {
                                    break;
                                }
                                let col = prim_color(p);
                                let v0 = make_v(base, col);
                                let v1 = make_v(base + 1, col);
                                let v2 = make_v(base + 2, col);
                                let v3 = make_v(base + 3, col);
                                context.renderer_3d.draw_triangle(
                                    &mut context.framebuffer,
                                    &v0,
                                    &v1,
                                    &v2,
                                    &mvp,
                                    None,
                                    false,
                                    false,
                                    162,
                                    false,
                                );
                                context.renderer_3d.draw_triangle(
                                    &mut context.framebuffer,
                                    &v0,
                                    &v2,
                                    &v3,
                                    &mvp,
                                    None,
                                    false,
                                    false,
                                    162,
                                    false,
                                );
                            }
                        } else {
                            // PRIMITVE_TRIANGLES (default): 3 vertices per triangle
                            for p in 0..num_prims {
                                let base = p * 3;
                                if (base + 2) * 3 + 2 >= v_arr.len() {
                                    break;
                                }
                                let col = prim_color(p);
                                let v0 = make_v(base, col);
                                let v1 = make_v(base + 1, col);
                                let v2 = make_v(base + 2, col);
                                context.renderer_3d.draw_triangle(
                                    &mut context.framebuffer,
                                    &v0,
                                    &v1,
                                    &v2,
                                    &mvp,
                                    None,
                                    false,
                                    false,
                                    162,
                                    false,
                                );
                            }
                        }
                    }
                    context.screen_dirty = true;
                    return Some(Ok(None));
                }
                "renderFigure" | "drawFigure" | "drawCommandList" => {
                    context.screen_dirty = true;
                    return Some(Ok(None));
                }
                "flush" => {
                    context.screen_dirty = true;
                    return Some(Ok(None));
                }
                "dispose" => {
                    context.m3g_bound_target = None;
                    heap.set_field(r, "bound", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/Figure" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "pattern", JavaValue::Int(0));
                    heap.set_field(r, "numPattern", JavaValue::Int(1));
                    return Some(Ok(None));
                }
                "setPosture" => {
                    if let Some(act) = args.first() {
                        heap.set_field(r, "actionTable", *act);
                    }
                    if let Some(v) = args.get(1) {
                        heap.set_field(r, "action", *v);
                    }
                    if let Some(v) = args.get(2) {
                        heap.set_field(r, "frame", *v);
                    }
                    return Some(Ok(None));
                }
                "setTexture" => {
                    if let Some(tex) = args.first() {
                        heap.set_field(r, "texture", *tex);
                    }
                    return Some(Ok(None));
                }
                "getNumPattern" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "numPattern").as_int().unwrap_or(1),
                    ))));
                }
                "setPattern" => {
                    let p = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(r, "pattern", JavaValue::Int(p));
                    return Some(Ok(None));
                }
                "getNumTextures" => {
                    return Some(Ok(Some(JavaValue::Int(1))));
                }
                "selectTexture" | "dispose" => return Some(Ok(None)),
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/ActionTable" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mut num_actions = 1i32;
                    let mut frame_counts: Vec<i32> = vec![65536];
                    if let Some(arg0) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let raw: Option<Vec<u8>> = match heap.get(arg0) {
                            Some(ObjectData::Array(ArrayData::Byte(b))) => {
                                Some(b.iter().map(|&x| x as u8).collect())
                            }
                            Some(ObjectData::String(path)) => context
                                .jar
                                .as_ref()
                                .and_then(|j| j.get_entry(path.trim_start_matches('/')))
                                .map(|b| b.to_vec()),
                            _ => None,
                        };
                        if let Some(bytes) = raw {
                            if bytes.len() >= 6 && &bytes[0..2] == b"MT" {
                                let na = u16::from_le_bytes([bytes[4], bytes[5]]) as i32;
                                if na > 0 && na <= 512 {
                                    num_actions = na;
                                    let mut fc = Vec::with_capacity(na as usize);
                                    for i in 0..(na as usize) {
                                        let off = 6 + i * 2;
                                        let frames = if off + 1 < bytes.len() {
                                            u16::from_le_bytes([bytes[off], bytes[off + 1]]) as i32
                                        } else {
                                            16
                                        };
                                        fc.push(frames.max(1) * 65536);
                                    }
                                    frame_counts = fc;
                                }
                            }
                        }
                    }
                    let fc_arr = heap.alloc_array(ArrayData::Int(frame_counts));
                    heap.set_field(r, "numActions", JavaValue::Int(num_actions));
                    heap.set_field(r, "frameCounts", JavaValue::Object(Some(fc_arr)));
                    return Some(Ok(None));
                }
                "getNumActions" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "numActions").as_int().unwrap_or(1),
                    ))));
                }
                "getNumFrames" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let frames = heap
                        .get_field(r, "frameCounts")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|aid| match heap.get(aid) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => v.get(idx).copied(),
                            _ => None,
                        })
                        .unwrap_or(65536);
                    return Some(Ok(Some(JavaValue::Int(frames))));
                }
                "dispose" => return Some(Ok(None)),
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/FigureLayout" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "scaleX", JavaValue::Int(512));
                    heap.set_field(r, "scaleY", JavaValue::Int(512));
                    heap.set_field(r, "centerX", JavaValue::Int((context.screen_width / 2) as i32));
                    heap.set_field(r, "centerY", JavaValue::Int((context.screen_height / 2) as i32));
                    return Some(Ok(None));
                }
                "setAffineTrans" => {
                    if let Some(at) = args.first() {
                        heap.set_field(r, "affineTrans", *at);
                    }
                    return Some(Ok(None));
                }
                "getAffineTrans" => {
                    return Some(Ok(Some(heap.get_field(r, "affineTrans"))));
                }
                "setScale" => {
                    heap.set_field(r, "scaleX", args.first().copied().unwrap_or(JavaValue::Int(512)));
                    heap.set_field(r, "scaleY", args.get(1).copied().unwrap_or(JavaValue::Int(512)));
                    return Some(Ok(None));
                }
                "getScaleX" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "scaleX").as_int().unwrap_or(512),
                    ))));
                }
                "getScaleY" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "scaleY").as_int().unwrap_or(512),
                    ))));
                }
                "setParallelSize" | "setPerspective" => {
                    return Some(Ok(None));
                }
                "setCenter" => {
                    heap.set_field(r, "centerX", args.first().copied().unwrap_or(JavaValue::Int(0)));
                    heap.set_field(r, "centerY", args.get(1).copied().unwrap_or(JavaValue::Int(0)));
                    return Some(Ok(None));
                }
                "getCenterX" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "centerX").as_int().unwrap_or(0),
                    ))));
                }
                "getCenterY" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "centerY").as_int().unwrap_or(0),
                    ))));
                }
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/Effect3D" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "shading", JavaValue::Int(0));
                    heap.set_field(r, "semiTransparent", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "setLight" => {
                    if let Some(l) = args.first() {
                        heap.set_field(r, "light", *l);
                    }
                    return Some(Ok(None));
                }
                "getLight" => return Some(Ok(Some(heap.get_field(r, "light")))),
                "setShadingType" => {
                    heap.set_field(r, "shading", args.first().copied().unwrap_or(JavaValue::Int(0)));
                    return Some(Ok(None));
                }
                "getShadingType" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "shading").as_int().unwrap_or(0),
                    ))));
                }
                "setSphereTexture" => {
                    if let Some(t) = args.first() {
                        heap.set_field(r, "sphereTexture", *t);
                    }
                    return Some(Ok(None));
                }
                "getSphereTexture" => return Some(Ok(Some(heap.get_field(r, "sphereTexture")))),
                "setSemiTransparentEnabled" | "setTransparency" => {
                    heap.set_field(
                        r,
                        "semiTransparent",
                        args.first().copied().unwrap_or(JavaValue::Int(0)),
                    );
                    return Some(Ok(None));
                }
                "isSemiTransparentEnabled" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "semiTransparent").as_int().unwrap_or(0),
                    ))));
                }
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/Texture" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "data", *v);
                    }
                    return Some(Ok(None));
                }
                "dispose" => return Some(Ok(None)),
                _ => {}
            }
        }

        if cls == "com/mascotcapsule/micro3d/v3/Light" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "dirIntensity", JavaValue::Int(4096));
                    heap.set_field(r, "ambIntensity", JavaValue::Int(1024));
                    return Some(Ok(None));
                }
                "setParallelLightDirection" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "direction", *v);
                    }
                    return Some(Ok(None));
                }
                "getParallelLightDirection" => return Some(Ok(Some(heap.get_field(r, "direction")))),
                "setParallelLightIntensity" => {
                    heap.set_field(
                        r,
                        "dirIntensity",
                        args.first().copied().unwrap_or(JavaValue::Int(4096)),
                    );
                    return Some(Ok(None));
                }
                "getParallelLightIntensity" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "dirIntensity").as_int().unwrap_or(4096),
                    ))));
                }
                "setAmbientIntensity" => {
                    heap.set_field(
                        r,
                        "ambIntensity",
                        args.first().copied().unwrap_or(JavaValue::Int(1024)),
                    );
                    return Some(Ok(None));
                }
                "getAmbientIntensity" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "ambIntensity").as_int().unwrap_or(1024),
                    ))));
                }
                _ => {}
            }
        }


        None
    }
}
