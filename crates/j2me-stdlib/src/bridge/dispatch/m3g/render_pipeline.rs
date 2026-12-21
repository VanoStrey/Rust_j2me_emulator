//! JSR-184 M3G Graphics3D render pipeline (zero-alloc Z-buffer & vertex scratch rendering).

#[allow(unused_imports)]
use crate::bridge::context::{GraphicsTarget, VmContext};
#[allow(unused_imports)]
use crate::bridge::native_bridge::{with_graphics_target_mut, with_graphics_target_ref, NativeBridge};
#[allow(unused_imports)]
use crate::midp::lcdui::image::{make_rgba, unpack_rgba, Image};
#[allow(unused_imports)]
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
#[allow(unused_imports)]
use j2me_core::heap::value::JavaValue;
#[allow(unused_imports)]
use j2me_core::vm::class_loader::ClassLoader;

impl NativeBridge {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dispatch_m3g_graphics3d(
        cls: &str,
        method_name: &str,
        _descriptor: &str,
        _receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        _class_loader: &mut ClassLoader,
        context: &mut VmContext,
    ) -> Option<Result<Option<JavaValue>, String>> {
        if cls == "javax/microedition/m3g/Graphics3D" {
            match method_name {
                "getInstance" => {
                    let inst = heap.alloc_instance("javax/microedition/m3g/Graphics3D");
                    return Some(Ok(Some(JavaValue::Object(Some(inst)))));
                }
                "bindTarget" | "releaseTarget" | "render" | "setViewport" | "setCamera" | "clear" => {
                    // Fall through to full Graphics3D implementation below
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Graphics3D" {
            match method_name {
                "getInstance" => {
                    let inst = heap.alloc_instance("javax/microedition/m3g/Graphics3D");
                    return Some(Ok(Some(JavaValue::Object(Some(inst)))));
                }
                "getProperties" => {
                    let ht = heap.alloc_instance("java/util/Hashtable");
                    let bool_props = [
                        ("supportAntialiasing", 1),
                        ("supportTrueColor", 1),
                        ("supportDithering", 1),
                        ("supportMipmapping", 0),
                        ("supportPerspectiveCorrection", 1),
                        ("supportLocalCameraLighting", 0),
                    ];
                    let int_props = [
                        ("maxLights", 8),
                        ("maxViewportWidth", 1024),
                        ("maxViewportHeight", 1024),
                        ("maxViewportDimension", 1024),
                        ("maxTextureDimension", 1024),
                        ("numTextureUnits", 2),
                        ("maxSpriteCropDimension", 1024),
                        ("maxTransformsPerVertex", 4),
                    ];
                    let mut keys = Vec::with_capacity(bool_props.len() + int_props.len());
                    let mut vals = Vec::with_capacity(bool_props.len() + int_props.len());
                    for &(k, v) in &bool_props {
                        let k_id = heap.alloc_string(k);
                        let b_id = heap.alloc_instance("java/lang/Boolean");
                        heap.set_field(b_id, "value", JavaValue::Int(v));
                        keys.push(Some(k_id));
                        vals.push(Some(b_id));
                    }
                    for &(k, v) in &int_props {
                        let k_id = heap.alloc_string(k);
                        let i_id = heap.alloc_instance("java/lang/Integer");
                        heap.set_field(i_id, "value", JavaValue::Int(v));
                        keys.push(Some(k_id));
                        vals.push(Some(i_id));
                    }
                    let keys_id = heap.alloc_array(ArrayData::Reference(keys));
                    let vals_id = heap.alloc_array(ArrayData::Reference(vals));
                    heap.set_field(ht, "keys", JavaValue::Object(Some(keys_id)));
                    heap.set_field(ht, "vals", JavaValue::Object(Some(vals_id)));
                    return Some(Ok(Some(JavaValue::Object(Some(ht)))));
                }
                "resetLights" | "setLight" => return Some(Ok(None)),
                "addLight" => return Some(Ok(Some(JavaValue::Int(0)))),
                "getHints" => return Some(Ok(Some(JavaValue::Int(0)))),
                "isDepthBufferEnabled" => return Some(Ok(Some(JavaValue::Int(1)))),
                "setDepthRange" => return Some(Ok(None)),
                "getViewportWidth" => {
                    return Some(Ok(Some(JavaValue::Int(context.screen_width as i32))));
                }
                "getViewportHeight" => {
                    return Some(Ok(Some(JavaValue::Int(context.screen_height as i32))));
                }
                "bindTarget" => {
                    let target_obj = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let mut bound = GraphicsTarget::Display;
                    if let Some(tid) = target_obj {
                        if let Some(gc) = context.graphics_contexts.get(&tid) {
                            bound = gc.target;
                        } else if context.images.contains_key(&tid) {
                            bound = GraphicsTarget::Image(tid);
                        } else if context.game_canvas_buffers.contains_key(&tid) {
                            bound = GraphicsTarget::GameCanvas(tid);
                        }
                    }
                    let (tw, th) = match bound {
                        GraphicsTarget::Image(iid) => context
                            .images
                            .get(&iid)
                            .map(|im| (im.width, im.height))
                            .unwrap_or((context.screen_width as i32, context.screen_height as i32)),
                        _ => (context.screen_width as i32, context.screen_height as i32),
                    };
                    context.renderer_3d.resize(tw, th);
                    context.renderer_3d.clear_depth();
                    context.m3g_bound_target = Some(bound);
                    return Some(Ok(None));
                }
                "releaseTarget" => {
                    context.m3g_bound_target = None;
                    return Some(Ok(None));
                }
                "setViewport" => {
                    let x = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let y = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let w = args
                        .get(2)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(context.screen_width as i32);
                    let h = args
                        .get(3)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(context.screen_height as i32);
                    context.renderer_3d.set_viewport(x, y, w, h);
                    return Some(Ok(None));
                }
                "setCamera" => {
                    if let Some(cam_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(&proj) = context.m3g_camera_projections.get(&cam_id) {
                            context.renderer_3d.camera_proj = proj;
                        }
                    }
                    if let Some(tr_id) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(&(mut view)) = context.m3g_transforms.get(&tr_id) {
                            view.invert();
                            context.renderer_3d.camera_view = view;
                        }
                    } else {
                        context.renderer_3d.camera_view = crate::m3d::Mat4::identity();
                    }
                    return Some(Ok(None));
                }
                "clear" => {
                    let target = context
                        .m3g_bound_target
                        .unwrap_or(GraphicsTarget::Display);
                    let bg_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    Self::m3g_apply_background(bg_opt, target, heap, context);
                    return Some(Ok(None));
                }
                "render" => {
                    let target = context
                        .m3g_bound_target
                        .unwrap_or(GraphicsTarget::Display);

                    let render_vb_ib = |vb_id: ObjectId,
                                        ib_id: ObjectId,
                                        ap_id: Option<ObjectId>,
                                        model_mat: crate::m3d::Mat4,
                                        heap: &Heap,
                                        context: &mut VmContext| {
                        let pos_id = match heap
                            .get_field(vb_id, "positions")
                            .as_object()
                            .ok()
                            .flatten()
                        {
                            Some(id) => id,
                            None => return,
                        };
                        let v_count = heap
                            .get_field(pos_id, "vertexCount")
                            .as_int()
                            .unwrap_or(0) as usize;
                        if v_count == 0 {
                            return;
                        }
                        let pos_comps = Self::m3g_opt_int(heap, pos_id, "componentCount").unwrap_or(3)
                            .max(1) as usize;
                        let pos_scale =
                            Self::m3g_opt_float(heap, vb_id, "posScale").unwrap_or(1.0);
                        let pos_bx = heap.get_field(vb_id, "posBiasX").as_float().unwrap_or(0.0);
                        let pos_by = heap.get_field(vb_id, "posBiasY").as_float().unwrap_or(0.0);
                        let pos_bz = heap.get_field(vb_id, "posBiasZ").as_float().unwrap_or(0.0);
                        let pos_data: &[f32] = heap
                            .get_field(pos_id, "data")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|did| match heap.get(did) {
                                Some(ObjectData::Array(ArrayData::Float(f))) => Some(f.as_slice()),
                                _ => None,
                            })
                            .unwrap_or(&[]);

                        let tex_id = heap
                            .get_field(vb_id, "texCoords")
                            .as_object()
                            .ok()
                            .flatten();
                        let tex_scale =
                            Self::m3g_opt_float(heap, vb_id, "texScale").unwrap_or(1.0);
                        let tex_bu = heap.get_field(vb_id, "texBiasU").as_float().unwrap_or(0.0);
                        let tex_bv = heap.get_field(vb_id, "texBiasV").as_float().unwrap_or(0.0);
                        let (tex_comps, tex_data): (usize, &[f32]) = tex_id
                            .map(|tid| {
                                let c = Self::m3g_opt_int(heap, tid, "componentCount").unwrap_or(2)
                                    .max(1) as usize;
                                let d = heap
                                    .get_field(tid, "data")
                                    .as_object()
                                    .ok()
                                    .flatten()
                                    .and_then(|did| match heap.get(did) {
                                        Some(ObjectData::Array(ArrayData::Float(f))) => {
                                            Some(f.as_slice())
                                        }
                                        _ => None,
                                    })
                                    .unwrap_or(&[]);
                                (c, d)
                            })
                            .unwrap_or((2, &[]));

                        let def_argb =
                            Self::m3g_opt_int(heap, vb_id, "defaultColor").unwrap_or(-1) as u32;
                        let da = ((def_argb >> 24) & 0xFF) as u8;
                        let dr = ((def_argb >> 16) & 0xFF) as u8;
                        let dg = ((def_argb >> 8) & 0xFF) as u8;
                        let db = (def_argb & 0xFF) as u8;
                        let def_rgba = make_rgba(dr, dg, db, if da == 0 { 255 } else { da });

                        let col_id = heap.get_field(vb_id, "colors").as_object().ok().flatten();
                        let (col_comps, col_data): (usize, &[f32]) = col_id
                            .map(|cid| {
                                let c = Self::m3g_opt_int(heap, cid, "componentCount")
                                    .unwrap_or(3)
                                    .max(3) as usize;
                                let d = heap
                                    .get_field(cid, "data")
                                    .as_object()
                                    .ok()
                                    .flatten()
                                    .and_then(|did| match heap.get(did) {
                                        Some(ObjectData::Array(ArrayData::Float(f))) => {
                                            Some(f.as_slice())
                                        }
                                        _ => None,
                                    })
                                    .unwrap_or(&[]);
                                (c, d)
                            })
                            .unwrap_or((0, &[]));

                        let t2d_opt = ap_id
                            .and_then(|aid| heap.get_field(aid, "texture0").as_object().ok().flatten());
                        let tex_imid: Option<ObjectId> = t2d_opt
                            .and_then(|t2d| heap.get_field(t2d, "image2D").as_object().ok().flatten())
                            .and_then(|i2d| heap.get_field(i2d, "image").as_object().ok().flatten());
                        let (wrap_s, wrap_t, tex_mat, tex_blending) = t2d_opt
                            .map(|t2d| {
                                let ws = Self::m3g_opt_int(heap, t2d, "wrappingS").unwrap_or(241);
                                let wt = Self::m3g_opt_int(heap, t2d, "wrappingT").unwrap_or(241);
                                let tm = context.m3g_transforms.get(&t2d).copied();
                                let tb = Self::m3g_opt_int(heap, t2d, "blending").unwrap_or(227);
                                (ws, wt, tm, tb)
                            })
                            .unwrap_or((241, 241, None, 227));

                        // Zero-allocation move of SoftwareRenderer3D & reusable scratch_vertices buffer.
                        let mut renderer = std::mem::replace(
                            &mut context.renderer_3d,
                            crate::m3d::SoftwareRenderer3D::empty_placeholder(),
                        );
                        let mut vertices = std::mem::take(&mut renderer.scratch_vertices);
                        vertices.clear();
                        vertices.reserve(v_count.saturating_sub(vertices.capacity()));
                        for i in 0..v_count {
                            let pi = i * pos_comps;
                            let px = pos_data.get(pi).copied().unwrap_or(0.0) * pos_scale + pos_bx;
                            let py =
                                pos_data.get(pi + 1).copied().unwrap_or(0.0) * pos_scale + pos_by;
                            let pz = if pos_comps >= 3 {
                                pos_data.get(pi + 2).copied().unwrap_or(0.0) * pos_scale + pos_bz
                            } else {
                                pos_bz
                            };
                            let ti = i * tex_comps;
                            let mut u =
                                tex_data.get(ti).copied().unwrap_or(0.0) * tex_scale + tex_bu;
                            let mut v = tex_data.get(ti + 1).copied().unwrap_or(0.0) * tex_scale
                                + tex_bv;
                            if let Some(tm) = tex_mat {
                                let tu = tm.transform_vec4([u, v, 0.0, 1.0]);
                                u = tu[0];
                                v = tu[1];
                            }
                            let color = if col_comps >= 3 && i * col_comps + 2 < col_data.len() {
                                let ci = i * col_comps;
                                let r = (col_data[ci] as i32 & 0xFF) as u8;
                                let g = (col_data[ci + 1] as i32 & 0xFF) as u8;
                                let b = (col_data[ci + 2] as i32 & 0xFF) as u8;
                                let a = if col_comps >= 4 && ci + 3 < col_data.len() {
                                    (col_data[ci + 3] as i32 & 0xFF) as u8
                                } else {
                                    255
                                };
                                make_rgba(r, g, b, a)
                            } else {
                                def_rgba
                            };
                            vertices.push(crate::m3d::Vertex3D {
                                pos: [px, py, pz],
                                uv: [u, v],
                                color,
                            });
                        }

                        let strip_lengths: &[i32] = heap
                            .get_field(ib_id, "stripLengths")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|sid| match heap.get(sid) {
                                Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.as_slice()),
                                _ => None,
                            })
                            .unwrap_or(&[]);
                        let explicit_indices: Option<&[i32]> = heap
                            .get_field(ib_id, "indices")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|iid| match heap.get(iid) {
                                Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.as_slice()),
                                _ => None,
                            });
                        let mut cur_idx =
                            heap.get_field(ib_id, "firstIndex").as_int().unwrap_or(0).max(0)
                                as usize;

                        let (depth_test, depth_write, blending, alpha_threshold) = ap_id
                            .and_then(|aid| {
                                heap.get_field(aid, "compositingMode")
                                    .as_object()
                                    .ok()
                                    .flatten()
                            })
                            .map(|cm_id| {
                                let dt = Self::m3g_opt_int(heap, cm_id, "depthTest").unwrap_or(1) != 0;
                                let dw = Self::m3g_opt_int(heap, cm_id, "depthWrite").unwrap_or(1) != 0;
                                let bl = Self::m3g_opt_int(heap, cm_id, "blending").unwrap_or(68);
                                let at = Self::m3g_opt_float(heap, cm_id, "alphaThreshold").unwrap_or(0.0);
                                (dt, dw, bl, at)
                            })
                            .unwrap_or((true, true, 68, 0.0));

                        let cull_mode = ap_id
                            .and_then(|aid| {
                                heap.get_field(aid, "polygonMode")
                                    .as_object()
                                    .ok()
                                    .flatten()
                            })
                            .map(|pm_id| {
                                let c = Self::m3g_opt_int(heap, pm_id, "culling").unwrap_or(160);
                                let w = Self::m3g_opt_int(heap, pm_id, "winding").unwrap_or(168);
                                if w == 169 {
                                    match c {
                                        160 => 161,
                                        161 => 160,
                                        other => other,
                                    }
                                } else {
                                    c
                                }
                            })
                            .unwrap_or(160);

                        let mvp = renderer
                            .camera_proj
                            .mul(&renderer.camera_view)
                            .mul(&model_mat);

                        let mut rasterize_strips = |buf: &mut [u32], tex_ref: Option<&Image>| {
                            for &len in strip_lengths {
                                let len = len.max(0) as usize;
                                if len >= 3 {
                                    for j in 0..(len - 2) {
                                        let (i0, i1, i2) = if let Some(inds) = explicit_indices {
                                            let a = inds.get(cur_idx + j).copied().unwrap_or(0) as usize;
                                            let b =
                                                inds.get(cur_idx + j + 1).copied().unwrap_or(0) as usize;
                                            let c =
                                                inds.get(cur_idx + j + 2).copied().unwrap_or(0) as usize;
                                            if j % 2 == 0 { (a, b, c) } else { (b, a, c) }
                                        } else {
                                            let a = cur_idx + j;
                                            let b = cur_idx + j + 1;
                                            let c = cur_idx + j + 2;
                                            if j % 2 == 0 { (a, b, c) } else { (b, a, c) }
                                        };
                                        if i0 < vertices.len()
                                            && i1 < vertices.len()
                                            && i2 < vertices.len()
                                        {
                                            renderer.draw_triangle_ex(
                                                buf,
                                                &vertices[i0],
                                                &vertices[i1],
                                                &vertices[i2],
                                                &mvp,
                                                tex_ref,
                                                depth_test,
                                                depth_write,
                                                cull_mode,
                                                blending,
                                                alpha_threshold,
                                                wrap_s,
                                                wrap_t,
                                                tex_blending,
                                            );
                                        }
                                    }
                                }
                                cur_idx += len;
                            }
                        };

                        // Fast zero-clone texture path for Display framebuffer (99% of M3G renders).
                        if matches!(target, GraphicsTarget::Display) {
                            let tex_ref = tex_imid.and_then(|id| context.images.get(&id));
                            rasterize_strips(&mut context.framebuffer, tex_ref);
                            context.screen_dirty = true;
                        } else {
                            let tex_owned = tex_imid.and_then(|id| context.images.get(&id).cloned());
                            with_graphics_target_mut(context, target, |buf| {
                                rasterize_strips(buf, tex_owned.as_ref());
                            });
                        }
                        renderer.scratch_vertices = vertices;
                        context.renderer_3d = renderer;
                    };

                    if args.len() >= 3 {
                        let vb_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                        let ib_opt = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                        let ap_opt = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                        let tr_mat = args
                            .get(3)
                            .and_then(|v| v.as_object().ok())
                            .flatten()
                            .and_then(|tid| context.m3g_transforms.get(&tid).copied())
                            .unwrap_or_default();
                        if let (Some(vb_id), Some(ib_id)) = (vb_opt, ib_opt) {
                            render_vb_ib(vb_id, ib_id, ap_opt, tr_mat, heap, context);
                        }
                    } else if let Some(root_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let is_world = matches!(
                            heap.get(root_id),
                            Some(ObjectData::Instance(inst))
                                if inst.class_name == "javax/microedition/m3g/World"
                        );
                        if is_world && args.len() == 1 {
                            let bg_opt =
                                heap.get_field(root_id, "background").as_object().ok().flatten();
                            Self::m3g_apply_background(bg_opt, target, heap, context);
                            if let Some(cam_id) =
                                heap.get_field(root_id, "activeCamera").as_object().ok().flatten()
                            {
                                if let Some(&proj) = context.m3g_camera_projections.get(&cam_id) {
                                    context.renderer_3d.camera_proj = proj;
                                }
                                let mut cam_world = Self::m3g_find_world_transform(root_id, cam_id, context)
                                    .unwrap_or_else(|| {
                                        context.m3g_transforms.get(&cam_id).copied().unwrap_or_default()
                                    });
                                cam_world.invert();
                                context.renderer_3d.camera_view = cam_world;
                            }
                        }

                        let base_tr = args
                            .get(1)
                            .and_then(|v| v.as_object().ok())
                            .flatten()
                            .and_then(|tid| context.m3g_transforms.get(&tid).copied())
                            .unwrap_or_default();
                        let mut stack = vec![(root_id, base_tr)];
                        let mut visited = std::collections::HashSet::new();
                        while let Some((node_id, parent_tr)) = stack.pop() {
                            if !visited.insert(node_id) {
                                continue;
                            }
                            if Self::m3g_opt_int(heap, node_id, "renderingEnable").unwrap_or(1) == 0
                            {
                                continue;
                            }
                            let node_tr = context
                                .m3g_transforms
                                .get(&node_id)
                                .copied()
                                .unwrap_or_default();
                            let world_tr = parent_tr.mul(&node_tr);
                            if let Some(children) = context.m3g_children.get(&node_id).cloned() {
                                for c in children.into_iter().rev() {
                                    stack.push((c, world_tr));
                                }
                            }
                            let is_sprite = matches!(
                                heap.get(node_id),
                                Some(ObjectData::Instance(inst))
                                    if inst.class_name == "javax/microedition/m3g/Sprite3D"
                            );
                            if is_sprite {
                                let sp_img = heap
                                    .get_field(node_id, "image")
                                    .as_object()
                                    .ok()
                                    .flatten()
                                    .and_then(|i2d| {
                                        heap.get_field(i2d, "image").as_object().ok().flatten()
                                    })
                                    .and_then(|imid| context.images.get(&imid).cloned());
                                if let Some(img) = sp_img {
                                    let ap_opt = heap
                                        .get_field(node_id, "appearance")
                                        .as_object()
                                        .ok()
                                        .flatten();
                                    let (dt, dw, bl, at) = ap_opt
                                        .and_then(|aid| {
                                            heap.get_field(aid, "compositingMode")
                                                .as_object()
                                                .ok()
                                                .flatten()
                                        })
                                        .map(|cm_id| {
                                            (
                                                Self::m3g_opt_int(heap, cm_id, "depthTest")
                                                    .unwrap_or(1)
                                                    != 0,
                                                Self::m3g_opt_int(heap, cm_id, "depthWrite")
                                                    .unwrap_or(1)
                                                    != 0,
                                                Self::m3g_opt_int(heap, cm_id, "blending")
                                                    .unwrap_or(64),
                                                Self::m3g_opt_float(heap, cm_id, "alphaThreshold")
                                                    .unwrap_or(0.0),
                                            )
                                        })
                                        .unwrap_or((true, true, 64, 0.0));
                                    let scaled =
                                        Self::m3g_opt_int(heap, node_id, "scaled").unwrap_or(0) != 0;
                                    let cx = Self::m3g_opt_int(heap, node_id, "cropX").unwrap_or(0);
                                    let cy = Self::m3g_opt_int(heap, node_id, "cropY").unwrap_or(0);
                                    let cw =
                                        Self::m3g_opt_int(heap, node_id, "cropWidth").unwrap_or(0);
                                    let ch =
                                        Self::m3g_opt_int(heap, node_id, "cropHeight").unwrap_or(0);
                                    let mut renderer = std::mem::replace(
                                        &mut context.renderer_3d,
                                        crate::m3d::SoftwareRenderer3D::empty_placeholder(),
                                    );
                                    with_graphics_target_mut(context, target, |buf| {
                                        renderer.draw_sprite3d(
                                            buf, &img, &world_tr, scaled, cx, cy, cw, ch, dt, dw,
                                            bl, at,
                                        );
                                    });
                                    context.renderer_3d = renderer;
                                }
                                continue;
                            }
                            let vb_opt = heap
                                .get_field(node_id, "vertexBuffer")
                                .as_object()
                                .ok()
                                .flatten();
                            let ib_opt = heap
                                .get_field(node_id, "indexBuffer")
                                .as_object()
                                .ok()
                                .flatten();
                            let ap_opt = heap
                                .get_field(node_id, "appearance")
                                .as_object()
                                .ok()
                                .flatten();
                            if let (Some(vb_id), Some(ib_id)) = (vb_opt, ib_opt) {
                                let submeshes: Option<Vec<(ObjectId, Option<ObjectId>)>> =
                                    if let Some(ObjectData::Array(ArrayData::Reference(ib_arr))) =
                                        heap.get(ib_id)
                                    {
                                        let ap_arr = ap_opt.and_then(|aid| match heap.get(aid) {
                                            Some(ObjectData::Array(ArrayData::Reference(v))) => {
                                                Some(v.as_slice())
                                            }
                                            _ => None,
                                        });
                                        Some(
                                            ib_arr
                                                .iter()
                                                .enumerate()
                                                .filter_map(|(i, sub_ib_opt)| {
                                                    sub_ib_opt.map(|sub_ib| {
                                                        let sub_ap = ap_arr
                                                            .and_then(|v| {
                                                                v.get(i).copied().flatten()
                                                            })
                                                            .or_else(|| {
                                                                if ap_arr.is_none() {
                                                                    ap_opt
                                                                } else {
                                                                    None
                                                                }
                                                            });
                                                        (sub_ib, sub_ap)
                                                    })
                                                })
                                                .collect(),
                                        )
                                    } else {
                                        None
                                    };
                                if let Some(pairs) = submeshes {
                                    for (sub_ib, sub_ap) in pairs {
                                        render_vb_ib(
                                            vb_id,
                                            sub_ib,
                                            sub_ap,
                                            world_tr,
                                            heap,
                                            context,
                                        );
                                    }
                                } else {
                                    render_vb_ib(vb_id, ib_id, ap_opt, world_tr, heap, context);
                                }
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
