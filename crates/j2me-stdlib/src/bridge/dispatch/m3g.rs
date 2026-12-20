//! JSR-184 Mobile 3D Graphics (M3G 1.1) classes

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
    /// Collects direct M3G Object3D child/field references (including `skeleton` and
    /// `Appearance[]`/`IndexBuffer[]` arrays) for `Object3D.find` and `Object3D.getReferences`.
    fn collect_m3g_direct_refs(heap: &Heap, context: &VmContext, obj_id: ObjectId) -> Vec<ObjectId> {
        let mut refs: Vec<ObjectId> = Vec::new();
        if let Some(children) = context.m3g_children.get(&obj_id) {
            for &c in children {
                if !refs.contains(&c) {
                    refs.push(c);
                }
            }
        }
        for fname in [
            "activeCamera",
            "background",
            "skeleton",
            "appearance",
            "material",
            "vertexBuffer",
            "indexBuffer",
            "texture0",
            "texture1",
            "texture2",
            "texture3",
            "image",
            "image2D",
            "fog",
            "compositingMode",
            "polygonMode",
            "positions",
            "normals",
            "colors",
            "texCoords",
        ] {
            if let Some(oid) = heap.get_field(obj_id, fname).as_object().ok().flatten() {
                if let Some(ObjectData::Array(ArrayData::Reference(elems))) = heap.get(oid) {
                    for elem in elems.iter().flatten().copied() {
                        if !refs.contains(&elem) {
                            refs.push(elem);
                        }
                    }
                } else if !refs.contains(&oid) {
                    refs.push(oid);
                }
            }
        }
        refs
    }

    #[inline]
    fn m3g_opt_int(heap: &Heap, id: ObjectId, key: &str) -> Option<i32> {
        match heap.get(id) {
            Some(ObjectData::Instance(inst)) => inst.fields.get(key).and_then(|v| v.as_int().ok()),
            _ => None,
        }
    }

    #[inline]
    fn m3g_opt_float(heap: &Heap, id: ObjectId, key: &str) -> Option<f32> {
        match heap.get(id) {
            Some(ObjectData::Instance(inst)) => {
                inst.fields.get(key).and_then(|v| v.as_float().ok())
            }
            _ => None,
        }
    }

    /// Applies JSR-184 `Background` clear (depth clear, solid color clear, and optional `Image2D` blit).
    fn m3g_apply_background(
        bg_opt: Option<ObjectId>,
        target: GraphicsTarget,
        heap: &Heap,
        context: &mut VmContext,
    ) {
        let mut clear_depth = true;
        let mut clear_color_rgba: Option<u32> = None;
        let mut bg_img_info: Option<(Image, i32, i32, i32, i32, i32, i32)> = None;

        if let Some(bg_obj) = bg_opt {
            let color_enabled = Self::m3g_opt_int(heap, bg_obj, "colorClearEnable").unwrap_or(1) != 0;
            clear_depth = Self::m3g_opt_int(heap, bg_obj, "depthClearEnable").unwrap_or(1) != 0;
            if color_enabled {
                let argb = Self::m3g_opt_int(heap, bg_obj, "color").unwrap_or(0) as u32;
                let a = ((argb >> 24) & 0xFF) as u8;
                let r = ((argb >> 16) & 0xFF) as u8;
                let g = ((argb >> 8) & 0xFF) as u8;
                let b = (argb & 0xFF) as u8;
                clear_color_rgba = Some(make_rgba(r, g, b, if a == 0 { 255 } else { a }));
                if let Some(img2d_id) = heap.get_field(bg_obj, "image").as_object().ok().flatten() {
                    if let Some(lcdui_id) =
                        heap.get_field(img2d_id, "image").as_object().ok().flatten()
                    {
                        if let Some(img) = context.images.get(&lcdui_id).cloned() {
                            let cx = Self::m3g_opt_int(heap, bg_obj, "cropX").unwrap_or(0);
                            let cy = Self::m3g_opt_int(heap, bg_obj, "cropY").unwrap_or(0);
                            let cw = Self::m3g_opt_int(heap, bg_obj, "cropWidth").unwrap_or(0);
                            let ch = Self::m3g_opt_int(heap, bg_obj, "cropHeight").unwrap_or(0);
                            let mx = Self::m3g_opt_int(heap, bg_obj, "imageModeX").unwrap_or(32);
                            let my = Self::m3g_opt_int(heap, bg_obj, "imageModeY").unwrap_or(32);
                            bg_img_info = Some((img, cx, cy, cw, ch, mx, my));
                        }
                    }
                }
            }
        } else {
            clear_color_rgba = Some(make_rgba(0, 0, 0, 255));
        }
        if clear_depth {
            context.renderer_3d.clear_depth();
        }
        if clear_color_rgba.is_some() || bg_img_info.is_some() {
            let renderer_clone = context.renderer_3d.clone();
            with_graphics_target_mut(context, target, |buf| {
                if let Some(rgba) = clear_color_rgba {
                    renderer_clone.clear_color(buf, rgba);
                }
                if let Some((ref img, cx, cy, cw, ch, mx, my)) = bg_img_info {
                    renderer_clone.blit_background_image(buf, img, cx, cy, cw, ch, mx, my);
                }
            });
        }
    }

    /// Finds the accumulated model transform from `root` down to `target` in `m3g_children`.
    fn m3g_find_world_transform(
        root: ObjectId,
        target: ObjectId,
        context: &VmContext,
    ) -> Option<crate::m3d::Mat4> {
        let mut stack = vec![(root, crate::m3d::Mat4::identity())];
        let mut visited = std::collections::HashSet::new();
        while let Some((node_id, parent_tr)) = stack.pop() {
            if !visited.insert(node_id) {
                continue;
            }
            let local = context
                .m3g_transforms
                .get(&node_id)
                .copied()
                .unwrap_or_default();
            let world_tr = parent_tr.mul(&local);
            if node_id == target {
                return Some(world_tr);
            }
            if let Some(children) = context.m3g_children.get(&node_id) {
                for &c in children {
                    stack.push((c, world_tr));
                }
            }
        }
        None
    }

    /// Evaluates M3G `Object3D.animate(int worldTime)` recursively across `root` and its children.
    fn m3g_animate_object(
        root: ObjectId,
        world_time: i32,
        heap: &mut Heap,
        context: &mut VmContext,
    ) -> i32 {
        let mut stack = vec![root];
        let mut visited = std::collections::HashSet::new();
        while let Some(node_id) = stack.pop() {
            if !visited.insert(node_id) {
                continue;
            }
            if let Some(children) = context.m3g_children.get(&node_id) {
                for &c in children {
                    stack.push(c);
                }
            }
            let tracks: Vec<ObjectId> = heap
                .get_field(node_id, "animationTracks")
                .as_object()
                .ok()
                .flatten()
                .and_then(|aid| match heap.get(aid) {
                    Some(ObjectData::Array(ArrayData::Reference(v))) => {
                        Some(v.iter().flatten().copied().collect())
                    }
                    _ => None,
                })
                .unwrap_or_default();
            if tracks.is_empty() {
                continue;
            }

            let mut anim_tx: Option<[f32; 3]> = None;
            let mut anim_scale: Option<[f32; 3]> = None;
            let mut anim_quat: Option<[f32; 4]> = None;

            for tr_id in tracks {
                let prop = Self::m3g_opt_int(heap, tr_id, "property").unwrap_or(0);
                let ks_id = match heap.get_field(tr_id, "keyframeSequence").as_object().ok().flatten() {
                    Some(id) => id,
                    None => continue,
                };
                let (seq_time, active) = if let Some(ac_id) =
                    heap.get_field(tr_id, "controller").as_object().ok().flatten()
                {
                    let start = Self::m3g_opt_int(heap, ac_id, "activeStart").unwrap_or(0);
                    let end = Self::m3g_opt_int(heap, ac_id, "activeEnd").unwrap_or(0);
                    let weight = Self::m3g_opt_float(heap, ac_id, "weight").unwrap_or(1.0);
                    if weight <= 0.0 || (start != end && (world_time < start || world_time >= end)) {
                        (0.0f32, false)
                    } else {
                        let speed = Self::m3g_opt_float(heap, ac_id, "speed").unwrap_or(1.0);
                        let ref_seq = Self::m3g_opt_float(heap, ac_id, "refSeqTime").unwrap_or(0.0);
                        let ref_world = Self::m3g_opt_int(heap, ac_id, "refWorldTime").unwrap_or(0);
                        (ref_seq + speed * (world_time - ref_world) as f32, true)
                    }
                } else {
                    (world_time as f32, true)
                };
                if !active {
                    continue;
                }

                let comp_count = Self::m3g_opt_int(heap, ks_id, "componentCount").unwrap_or(0) as usize;
                let duration = Self::m3g_opt_int(heap, ks_id, "duration").unwrap_or(0);
                let repeat_mode = Self::m3g_opt_int(heap, ks_id, "repeatMode").unwrap_or(192); // 192=CONSTANT, 193=LOOP
                let times: Vec<i32> = heap
                    .get_field(ks_id, "times")
                    .as_object()
                    .ok()
                    .flatten()
                    .and_then(|tid| match heap.get(tid) {
                        Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let values: Vec<f32> = heap
                    .get_field(ks_id, "values")
                    .as_object()
                    .ok()
                    .flatten()
                    .and_then(|vid| match heap.get(vid) {
                        Some(ObjectData::Array(ArrayData::Float(v))) => Some(v.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();

                let kcount = times.len();
                if kcount == 0 || comp_count == 0 || values.len() < kcount * comp_count {
                    continue;
                }
                let t_eval = if repeat_mode == 193 && duration > 0 {
                    seq_time.rem_euclid(duration as f32)
                } else {
                    seq_time
                };

                // Find bracketing keyframes
                let (k0, k1, alpha) = if t_eval <= times[0] as f32 || kcount == 1 {
                    (0usize, 0usize, 0.0f32)
                } else if t_eval >= times[kcount - 1] as f32 {
                    (kcount - 1, kcount - 1, 0.0f32)
                } else {
                    let mut idx = 0usize;
                    while idx + 1 < kcount && (times[idx + 1] as f32) < t_eval {
                        idx += 1;
                    }
                    let t0 = times[idx] as f32;
                    let t1 = times[idx + 1] as f32;
                    let span = (t1 - t0).max(1e-5);
                    (idx, idx + 1, ((t_eval - t0) / span).clamp(0.0, 1.0))
                };

                let mut sampled = [0.0f32; 4];
                let n = comp_count.min(4);
                for (ci, dst) in sampled.iter_mut().take(n).enumerate() {
                    let v0 = values[k0 * comp_count + ci];
                    let v1 = values[k1 * comp_count + ci];
                    *dst = v0 + (v1 - v0) * alpha;
                }

                match prop {
                    274 => anim_tx = Some([sampled[0], sampled[1], sampled[2]]), // TRANSLATION
                    270 => {
                        // SCALE (1 or 3 components)
                        anim_scale = Some(if n >= 3 {
                            [sampled[0], sampled[1], sampled[2]]
                        } else {
                            [sampled[0], sampled[0], sampled[0]]
                        });
                    }
                    268 => {
                        // ORIENTATION (quaternion x, y, z, w)
                        anim_quat = Some([sampled[0], sampled[1], sampled[2], sampled[3]]);
                    }
                    275 => {
                        // VISIBILITY
                        heap.set_field(
                            node_id,
                            "renderingEnable",
                            JavaValue::Int(if sampled[0] >= 0.5 { 1 } else { 0 }),
                        );
                    }
                    256 => {
                        // ALPHA
                        heap.set_field(
                            node_id,
                            "alphaFactor",
                            JavaValue::Float(sampled[0].clamp(0.0, 1.0)),
                        );
                    }
                    _ => {}
                }
            }

            if anim_tx.is_some() || anim_scale.is_some() || anim_quat.is_some() {
                let mut m = crate::m3d::Mat4::identity();
                if let Some([tx, ty, tz]) = anim_tx {
                    m.post_translate(tx, ty, tz);
                }
                if let Some([qx, qy, qz, qw]) = anim_quat {
                    m.post_rotate_quat(qx, qy, qz, qw);
                }
                if let Some([sx, sy, sz]) = anim_scale {
                    m.post_scale(sx, sy, sz);
                }
                context.m3g_transforms.insert(node_id, m);
            }
        }
        0
    }

    #[allow(clippy::too_many_arguments, clippy::ptr_arg, clippy::needless_borrow, clippy::collapsible_match, unused_variables)]
    pub(in crate::bridge) fn dispatch_m3g(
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
        // 27. M3G (JSR 184) & Mascot Capsule Micro3D Engine Stubs
        if cls == "javax/microedition/m3g/Background" {
            let r = match receiver {
                Some(r) => r,
                None => {
                    let exc = heap.alloc_instance("java/lang/NullPointerException");
                    return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                }
            };
            match method_name {
                "<init>" => {
                    heap.set_field(r, "colorClearEnable", JavaValue::Int(1));
                    heap.set_field(r, "depthClearEnable", JavaValue::Int(1));
                    heap.set_field(r, "color", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "setColorClearEnable" => {
                    let enable = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    heap.set_field(
                        r,
                        "colorClearEnable",
                        JavaValue::Int(if enable != 0 { 1 } else { 0 }),
                    );
                    return Some(Ok(None));
                }
                "isColorClearEnable" => {
                    let val = Self::m3g_opt_int(heap, r, "colorClearEnable").unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(val))));
                }
                "setDepthClearEnable" => {
                    let enable = args.first().and_then(|v| v.as_int().ok()).unwrap_or(1);
                    heap.set_field(
                        r,
                        "depthClearEnable",
                        JavaValue::Int(if enable != 0 { 1 } else { 0 }),
                    );
                    return Some(Ok(None));
                }
                "isDepthClearEnable" => {
                    let val = Self::m3g_opt_int(heap, r, "depthClearEnable").unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(val))));
                }
                "setColor" => {
                    let col = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(r, "color", JavaValue::Int(col));
                    return Some(Ok(None));
                }
                "getColor" => {
                    let col = heap.get_field(r, "color").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(col))));
                }
                "setCrop" => {
                    heap.set_field(
                        r,
                        "cropX",
                        JavaValue::Int(args.first().and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropY",
                        JavaValue::Int(args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropWidth",
                        JavaValue::Int(args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropHeight",
                        JavaValue::Int(args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    return Some(Ok(None));
                }
                "getCropX" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropX").as_int().unwrap_or(0),
                    ))));
                }
                "getCropY" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropY").as_int().unwrap_or(0),
                    ))));
                }
                "getCropWidth" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropWidth").as_int().unwrap_or(0),
                    ))));
                }
                "getCropHeight" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropHeight").as_int().unwrap_or(0),
                    ))));
                }
                "setImageMode" => {
                    heap.set_field(
                        r,
                        "imageModeX",
                        JavaValue::Int(args.first().and_then(|v| v.as_int().ok()).unwrap_or(32)),
                    );
                    heap.set_field(
                        r,
                        "imageModeY",
                        JavaValue::Int(args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(32)),
                    );
                    return Some(Ok(None));
                }
                "getImageModeX" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "imageModeX").unwrap_or(32),
                    ))));
                }
                "getImageModeY" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "imageModeY").unwrap_or(32),
                    ))));
                }
                "setImage" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "image", *v);
                    }
                    return Some(Ok(None));
                }
                "getImage" => return Some(Ok(Some(heap.get_field(r, "image")))),
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Sprite3D"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Sprite3D")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "scaled", *v);
                    }
                    if let Some(v) = args.get(1) {
                        heap.set_field(r, "image", *v);
                    }
                    if let Some(v) = args.get(2) {
                        heap.set_field(r, "appearance", *v);
                    }
                    return Some(Ok(None));
                }
                "setImage" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "image", *v);
                    }
                    return Some(Ok(None));
                }
                "getImage" => return Some(Ok(Some(heap.get_field(r, "image")))),
                "setAppearance" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "appearance", *v);
                    }
                    return Some(Ok(None));
                }
                "getAppearance" => return Some(Ok(Some(heap.get_field(r, "appearance")))),
                "setCrop" => {
                    heap.set_field(
                        r,
                        "cropX",
                        JavaValue::Int(args.first().and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropY",
                        JavaValue::Int(args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropWidth",
                        JavaValue::Int(args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    heap.set_field(
                        r,
                        "cropHeight",
                        JavaValue::Int(args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0)),
                    );
                    return Some(Ok(None));
                }
                "getCropX" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropX").as_int().unwrap_or(0),
                    ))));
                }
                "getCropY" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropY").as_int().unwrap_or(0),
                    ))));
                }
                "getCropWidth" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropWidth").as_int().unwrap_or(0),
                    ))));
                }
                "getCropHeight" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "cropHeight").as_int().unwrap_or(0),
                    ))));
                }
                "isScaled" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "scaled").as_int().unwrap_or(0),
                    ))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/RayIntersection" {
            match method_name {
                "<init>" | "getRay" => return Some(Ok(None)),
                "getIntersected" => return Some(Ok(Some(JavaValue::NULL))),
                "getDistance" | "getTextureS" | "getTextureT" | "getNormalX" | "getNormalY"
                | "getNormalZ" => return Some(Ok(Some(JavaValue::Float(0.0)))),
                "getSubmeshIndex" => return Some(Ok(Some(JavaValue::Int(0)))),
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/KeyframeSequence"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/KeyframeSequence")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" | "setKeyframe" | "setValidRange" => return Some(Ok(None)),
                "setDuration" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "duration", *v);
                    }
                    return Some(Ok(None));
                }
                "getDuration" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "duration").unwrap_or(1000),
                    ))));
                }
                "setRepeatMode" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "repeatMode", *v);
                    }
                    return Some(Ok(None));
                }
                "getRepeatMode" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "repeatMode").unwrap_or(192),
                    ))));
                }
                "getKeyframeCount" => return Some(Ok(Some(JavaValue::Int(1)))),
                "getComponentCount" => return Some(Ok(Some(JavaValue::Int(3)))),
                "getInterpolationType" => return Some(Ok(Some(JavaValue::Int(176)))),
                _ => {}
            }
        }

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

        if cls == "javax/microedition/m3g/Loader" && method_name == "load" {
            // JSR-184: parse M3G sections (header + zlib/raw object table) so find(userID)
            // returns exact typed objects (Light, Camera, Mesh, World, etc.).
            let mut m3g_bytes: Option<Vec<u8>> = None;
            if let Some(arg0) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                if let Some(path) = heap.get_string_utf8(arg0) {
                    if let Some(ref jar) = context.jar {
                        let norm = Self::normalize_jar_resource_path(path.trim_start_matches('/'));
                        if let Some(data) = jar.get_entry(&norm) {
                            m3g_bytes = Some(data.to_vec());
                        }
                    }
                } else if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(arg0) {
                    let off = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    if off < b.len() {
                        m3g_bytes = Some(b[off..].iter().map(|&x| x as u8).collect());
                    }
                }
            }

            let mut worlds: Vec<ObjectId> = Vec::new();
            let mut renderable_nodes: Vec<ObjectId> = Vec::new();
            let mut aux_nodes: Vec<ObjectId> = Vec::new();
            let mut all_objs: Vec<ObjectId> = Vec::new();
            let mut all_stream_objs: Vec<Option<ObjectId>> = Vec::new();
            let mut parsed_records: Vec<(u8, Option<ObjectId>, Vec<u8>)> = Vec::new();
            let mut root_candidates: Vec<ObjectId> = Vec::new();
            let mut last_image2d: Option<ObjectId> = None;
            let mut last_texture: Option<ObjectId> = None;
            let mut last_polygon_mode: Option<ObjectId> = None;
            let mut last_compositing_mode: Option<ObjectId> = None;
            let mut last_appearance: Option<ObjectId> = None;

            fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
                data.get(off..off + 2)
                    .and_then(|s| s.try_into().ok())
                    .map(u16::from_le_bytes)
            }

            fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
                data.get(off..off + 4)
                    .and_then(|s| s.try_into().ok())
                    .map(u32::from_le_bytes)
            }

            fn read_f32_le(data: &[u8], off: usize) -> Option<f32> {
                data.get(off..off + 4)
                    .and_then(|s| s.try_into().ok())
                    .map(f32::from_le_bytes)
            }

            fn m3g_parse_transformable(data: &[u8]) -> Option<crate::m3d::Mat4> {
                let mut off = m3g_object3d_body_offset(data)?;
                let mut mat = crate::m3d::Mat4::identity();
                let has_comp = *data.get(off)?;
                off += 1;
                if has_comp != 0 {
                    let tx = read_f32_le(data, off)?;
                    let ty = read_f32_le(data, off + 4)?;
                    let tz = read_f32_le(data, off + 8)?;
                    let sx = read_f32_le(data, off + 12)?;
                    let sy = read_f32_le(data, off + 16)?;
                    let sz = read_f32_le(data, off + 20)?;
                    let ang = read_f32_le(data, off + 24)?;
                    let ax = read_f32_le(data, off + 28)?;
                    let ay = read_f32_le(data, off + 32)?;
                    let az = read_f32_le(data, off + 36)?;
                    off = off.checked_add(40)?;
                    if tx != 0.0 || ty != 0.0 || tz != 0.0 {
                        mat.post_translate(tx, ty, tz);
                    }
                    if ang != 0.0 {
                        mat.post_rotate(ang, ax, ay, az);
                    }
                    if sx != 1.0 || sy != 1.0 || sz != 1.0 {
                        mat.post_scale(sx, sy, sz);
                    }
                }
                let has_gen = *data.get(off)?;
                off += 1;
                if has_gen != 0 {
                    let mut gm = [0.0f32; 16];
                    for (i, dst) in gm.iter_mut().enumerate() {
                        *dst = read_f32_le(data, off + i * 4)?;
                    }
                    mat = mat.mul(&crate::m3d::Mat4 { m: gm });
                }
                Some(mat)
            }

            fn m3g_object3d_body_offset(data: &[u8]) -> Option<usize> {
                if data.len() < 12 {
                    return None;
                }
                let mut off = 4usize; // userID
                let anim_count = read_u32_le(data, off)? as usize;
                off = off.checked_add(4)?.checked_add(anim_count.checked_mul(4)?)?;
                let param_count = read_u32_le(data, off)? as usize;
                off = off.checked_add(4)?;
                for _ in 0..param_count {
                    off = off.checked_add(4)?; // parameterID
                    let plen = read_u32_le(data, off)? as usize;
                    off = off.checked_add(4)?.checked_add(plen)?;
                }
                (off <= data.len()).then_some(off)
            }

            fn m3g_transformable_body_offset(data: &[u8]) -> Option<usize> {
                let mut off = m3g_object3d_body_offset(data)?;
                let has_comp = *data.get(off)?;
                off += 1;
                if has_comp != 0 {
                    off = off.checked_add(40)?; // 3+3+1+3 floats
                }
                let has_gen = *data.get(off)?;
                off += 1;
                if has_gen != 0 {
                    off = off.checked_add(64)?; // 16 floats
                }
                (off <= data.len()).then_some(off)
            }

            fn m3g_node_body_offset(data: &[u8]) -> Option<(usize, Option<u32>, Option<u32>)> {
                let mut off = m3g_transformable_body_offset(data)?;
                // enableRendering(1) + enablePicking(1) + alphaFactor(1) + scope(4)
                off = off.checked_add(7)?;
                let has_align = *data.get(off)?;
                off += 1;
                let (mut z_ref, mut y_ref) = (None, None);
                if has_align != 0 {
                    // zTarget(1), yTarget(1), zReference(4), yReference(4)
                    z_ref = read_u32_le(data, off + 2);
                    y_ref = read_u32_le(data, off + 6);
                    off = off.checked_add(10)?;
                }
                (off <= data.len()).then_some((off, z_ref, y_ref))
            }

            fn resolve_m3g_ref(
                idx: u32,
                stream_objs: &[Option<ObjectId>],
                referenced: &mut [bool],
            ) -> Option<ObjectId> {
                let i = (idx as usize).checked_sub(1)?;
                if i < referenced.len() {
                    referenced[i] = true;
                }
                stream_objs.get(i).copied().flatten()
            }
            if let Some(bytes) = m3g_bytes {
                if bytes.len() >= 12 && &bytes[..12] == b"\xabJSR184\xbb\r\n\x1a\n" {
                    let mut pos = 12usize;
                    while pos + 9 <= bytes.len() {
                        let comp = bytes[pos];
                        let total_len = u32::from_le_bytes([
                            bytes[pos + 1],
                            bytes[pos + 2],
                            bytes[pos + 3],
                            bytes[pos + 4],
                        ]) as usize;
                        let uncomp_len = u32::from_le_bytes([
                            bytes[pos + 5],
                            bytes[pos + 6],
                            bytes[pos + 7],
                            bytes[pos + 8],
                        ]) as usize;
                        if total_len < 13 || pos + total_len > bytes.len() || uncomp_len > 16_777_216
                        {
                            break;
                        }
                        let raw_payload = &bytes[pos + 9..pos + total_len - 4];
                        let decoded: Vec<u8> = if comp == 1 {
                            miniz_oxide::inflate::decompress_to_vec_zlib(raw_payload)
                                .unwrap_or_default()
                        } else if comp == 0 {
                            raw_payload.to_vec()
                        } else {
                            Vec::new()
                        };
                        let mut p = 0usize;
                        while p + 5 <= decoded.len() {
                            let otype = decoded[p];
                            let olen = u32::from_le_bytes([
                                decoded[p + 1],
                                decoded[p + 2],
                                decoded[p + 3],
                                decoded[p + 4],
                            ]) as usize;
                            if p + 5 + olen > decoded.len() {
                                break;
                            }
                            let obj_data = &decoded[p + 5..p + 5 + olen];
                            let uid = if otype != 0 && obj_data.len() >= 4 {
                                i32::from_le_bytes([
                                    obj_data[0],
                                    obj_data[1],
                                    obj_data[2],
                                    obj_data[3],
                                ])
                            } else {
                                0
                            };
                            let cls_name = match otype {
                                1 => Some("javax/microedition/m3g/AnimationController"),
                                2 => Some("javax/microedition/m3g/AnimationTrack"),
                                3 => Some("javax/microedition/m3g/Appearance"),
                                4 => Some("javax/microedition/m3g/Background"),
                                5 => Some("javax/microedition/m3g/Camera"),
                                6 => Some("javax/microedition/m3g/CompositingMode"),
                                7 => Some("javax/microedition/m3g/Fog"),
                                8 => Some("javax/microedition/m3g/PolygonMode"),
                                9 => Some("javax/microedition/m3g/Group"),
                                10 => Some("javax/microedition/m3g/Image2D"),
                                11 => Some("javax/microedition/m3g/TriangleStripArray"),
                                12 => Some("javax/microedition/m3g/Light"),
                                13 => Some("javax/microedition/m3g/Material"),
                                14 => Some("javax/microedition/m3g/Mesh"),
                                15 => Some("javax/microedition/m3g/MorphingMesh"),
                                16 => Some("javax/microedition/m3g/SkinnedMesh"),
                                17 => Some("javax/microedition/m3g/Texture2D"),
                                18 => Some("javax/microedition/m3g/Sprite3D"),
                                19 => Some("javax/microedition/m3g/KeyframeSequence"),
                                20 => Some("javax/microedition/m3g/VertexArray"),
                                21 => Some("javax/microedition/m3g/VertexBuffer"),
                                22 => Some("javax/microedition/m3g/World"),
                                _ => None,
                            };
                            if let Some(cn) = cls_name {
                                let oid = heap.alloc_instance(cn);
                                all_stream_objs.push(Some(oid));
                                parsed_records.push((otype, Some(oid), obj_data.to_vec()));
                                heap.set_field(oid, "userID", JavaValue::Int(uid));
                                if otype == 10 {
                                    // Image2D: Object3D -> format(u8), isMutable(u8), width(u32), height(u32)
                                    let (fmt, w, h) = m3g_object3d_body_offset(obj_data)
                                        .and_then(|off| obj_data.get(off..off + 10))
                                        .map(|b| {
                                            let f = b[0] as i32;
                                            let width = u32::from_le_bytes([b[2], b[3], b[4], b[5]]) as i32;
                                            let height = u32::from_le_bytes([b[6], b[7], b[8], b[9]]) as i32;
                                            (
                                                if (96..=100).contains(&f) { f } else { 99 },
                                                width.max(1),
                                                height.max(1),
                                            )
                                        })
                                        .unwrap_or((99, 64, 64));
                                    heap.set_field(oid, "format", JavaValue::Int(fmt));
                                    heap.set_field(oid, "width", JavaValue::Int(w));
                                    heap.set_field(oid, "height", JavaValue::Int(h));
                                    last_image2d = Some(oid);
                                } else if otype == 17 {
                                    // Texture2D: Transformable -> image(ObjectIndex u32)
                                    let referenced_img = m3g_transformable_body_offset(obj_data)
                                        .and_then(|off| obj_data.get(off..off + 4))
                                        .and_then(|b| {
                                            let idx = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
                                            idx.checked_sub(1)
                                                .and_then(|i| all_stream_objs.get(i).copied().flatten())
                                                .filter(|id| {
                                                    matches!(
                                                        heap.get(*id),
                                                        Some(ObjectData::Instance(inst))
                                                            if inst.class_name == "javax/microedition/m3g/Image2D"
                                                    )
                                                })
                                        })
                                        .or(last_image2d)
                                        .unwrap_or_else(|| {
                                            let fallback = heap.alloc_instance("javax/microedition/m3g/Image2D");
                                            heap.set_field(fallback, "format", JavaValue::Int(99));
                                            heap.set_field(fallback, "width", JavaValue::Int(64));
                                            heap.set_field(fallback, "height", JavaValue::Int(64));
                                            last_image2d = Some(fallback);
                                            all_objs.push(fallback);
                                            fallback
                                        });
                                    heap.set_field(
                                        oid,
                                        "image2D",
                                        JavaValue::Object(Some(referenced_img)),
                                    );
                                    last_texture = Some(oid);
                                } else if otype == 6 {
                                    last_compositing_mode = Some(oid);
                                } else if otype == 8 {
                                    last_polygon_mode = Some(oid);
                                } else if otype == 3 || matches!(otype, 14..=16) {
                                    let populate_appearance = |ap_id: ObjectId,
                                                               heap: &mut Heap,
                                                               all_objs: &mut Vec<ObjectId>,
                                                               last_pm: &mut Option<ObjectId>,
                                                               last_cm: &mut Option<ObjectId>,
                                                               last_tex: Option<ObjectId>| {
                                        let mat = heap.alloc_instance("javax/microedition/m3g/Material");
                                        heap.set_field(ap_id, "material", JavaValue::Object(Some(mat)));
                                        let pm = (*last_pm).unwrap_or_else(|| {
                                            let p_id = heap.alloc_instance("javax/microedition/m3g/PolygonMode");
                                            *last_pm = Some(p_id);
                                            all_objs.push(p_id);
                                            p_id
                                        });
                                        heap.set_field(ap_id, "polygonMode", JavaValue::Object(Some(pm)));
                                        let cm = (*last_cm).unwrap_or_else(|| {
                                            let c_id = heap.alloc_instance("javax/microedition/m3g/CompositingMode");
                                            *last_cm = Some(c_id);
                                            all_objs.push(c_id);
                                            c_id
                                        });
                                        heap.set_field(ap_id, "compositingMode", JavaValue::Object(Some(cm)));
                                        if let Some(tex) = last_tex {
                                            heap.set_field(ap_id, "texture0", JavaValue::Object(Some(tex)));
                                        }
                                    };
                                    if otype == 3 {
                                        populate_appearance(
                                            oid,
                                            heap,
                                            &mut all_objs,
                                            &mut last_polygon_mode,
                                            &mut last_compositing_mode,
                                            last_texture,
                                        );
                                        last_appearance = Some(oid);
                                    } else {
                                        let ap = if let Some(prev_ap) = last_appearance {
                                            prev_ap
                                        } else {
                                            let new_ap =
                                                heap.alloc_instance("javax/microedition/m3g/Appearance");
                                            populate_appearance(
                                                new_ap,
                                                heap,
                                                &mut all_objs,
                                                &mut last_polygon_mode,
                                                &mut last_compositing_mode,
                                                last_texture,
                                            );
                                            new_ap
                                        };
                                        heap.set_field(oid, "appearance", JavaValue::Object(Some(ap)));
                                        let vb = heap.alloc_instance("javax/microedition/m3g/VertexBuffer");
                                        heap.set_field(oid, "vertexBuffer", JavaValue::Object(Some(vb)));
                                    }
                                }
                                if otype == 22 {
                                    worlds.push(oid);
                                } else {
                                    if matches!(otype, 9 | 14 | 15 | 16 | 18) {
                                        renderable_nodes.push(oid);
                                        root_candidates.push(oid);
                                    } else if matches!(otype, 5 | 12) {
                                        aux_nodes.push(oid);
                                        root_candidates.push(oid);
                                    } else if otype == 10 {
                                        root_candidates.push(oid);
                                    }
                                    all_objs.push(oid);
                                }
                            } else {
                                all_stream_objs.push(None);
                                parsed_records.push((otype, None, obj_data.to_vec()));
                            }
                            p += 5 + olen;
                        }
                        pos += total_len;
                    }
                } else {
                    if let Ok(img) = crate::midp::lcdui::image::Image::from_bytes(&bytes) {
                        let has_alpha = img.pixels.iter().any(|&p| (p >> 24) != 0xFF);
                        let fmt = if has_alpha { 100 } else { 99 }; // Image2D.RGBA / RGB
                        let w = img.width;
                        let h = img.height;
                        let lcdui_img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
                        context.images.insert(lcdui_img_id, img);
                        let img2d_id = heap.alloc_instance("javax/microedition/m3g/Image2D");
                        heap.set_field(img2d_id, "format", JavaValue::Int(fmt));
                        heap.set_field(img2d_id, "width", JavaValue::Int(w));
                        heap.set_field(img2d_id, "height", JavaValue::Int(h));
                        heap.set_field(img2d_id, "image", JavaValue::Object(Some(lcdui_img_id)));
                        let arr_id = heap.alloc_array_typed(
                            ArrayData::Reference(vec![Some(img2d_id)]),
                            "[Ljavax/microedition/m3g/Object3D;".to_string(),
                        );
                        return Some(Ok(Some(JavaValue::Object(Some(arr_id)))));
                    }
                }
            }

            // Pass 2: link exact JSR-184 ObjectIndex references and collect unreferenced root objects
            let mut referenced = vec![false; all_stream_objs.len()];
            let mut any_group_children_wired = false;
            for (otype, oid_opt, data) in &parsed_records {
                let Some(oid) = *oid_opt else { continue };
                if let Some(anim_cnt) = read_u32_le(data, 4) {
                    let cnt = (anim_cnt as usize).min(256);
                    if cnt > 0 {
                        let mut track_ids = Vec::with_capacity(cnt);
                        for k in 0..cnt {
                            if let Some(idx) = read_u32_le(data, 8 + k * 4) {
                                if let Some(tid) = resolve_m3g_ref(idx, &all_stream_objs, &mut referenced) {
                                    track_ids.push(Some(tid));
                                }
                            }
                        }
                        if !track_ids.is_empty() {
                            let tr_arr = heap.alloc_array_typed(
                                ArrayData::Reference(track_ids),
                                "[Ljavax/microedition/m3g/AnimationTrack;".to_string(),
                            );
                            heap.set_field(oid, "animationTracks", JavaValue::Object(Some(tr_arr)));
                        }
                    }
                }
                if matches!(*otype, 5 | 9 | 12 | 14 | 15 | 16 | 17 | 18 | 22) {
                    if let Some(mat) = m3g_parse_transformable(data) {
                        context.m3g_transforms.insert(oid, mat);
                    }
                }
                match *otype {
                    1 => {
                        // AnimationController: speed(4), weight(4), activeStart(4), activeEnd(4), refSeqTime(4), refWorldTime(4)
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if off + 24 <= data.len() {
                                if let Some(sp) = read_f32_le(data, off) {
                                    heap.set_field(oid, "speed", JavaValue::Float(sp));
                                }
                                if let Some(w) = read_f32_le(data, off + 4) {
                                    heap.set_field(oid, "weight", JavaValue::Float(w));
                                }
                                if let Some(st) = read_u32_le(data, off + 8) {
                                    heap.set_field(oid, "activeStart", JavaValue::Int(st as i32));
                                }
                                if let Some(en) = read_u32_le(data, off + 12) {
                                    heap.set_field(oid, "activeEnd", JavaValue::Int(en as i32));
                                }
                                if let Some(rs) = read_f32_le(data, off + 16) {
                                    heap.set_field(oid, "refSeqTime", JavaValue::Float(rs));
                                }
                                if let Some(rw) = read_u32_le(data, off + 20) {
                                    heap.set_field(oid, "refWorldTime", JavaValue::Int(rw as i32));
                                }
                            }
                        }
                    }
                    5 => {
                        // Camera: Node -> projectionType(1), [generic 16f | fovy(4), aspect(4), near(4), far(4)]
                        if let Some((off, z_ref, y_ref)) = m3g_node_body_offset(data) {
                            if let Some(zr) = z_ref {
                                let _ = resolve_m3g_ref(zr, &all_stream_objs, &mut referenced);
                            }
                            if let Some(yr) = y_ref {
                                let _ = resolve_m3g_ref(yr, &all_stream_objs, &mut referenced);
                            }
                            if let Some(&ptype) = data.get(off) {
                                let po = off + 1;
                                if ptype == 48 && po + 64 <= data.len() {
                                    let mut gm = [0.0f32; 16];
                                    for (i, dst) in gm.iter_mut().enumerate() {
                                        *dst = read_f32_le(data, po + i * 4).unwrap_or(0.0);
                                    }
                                    context
                                        .m3g_camera_projections
                                        .insert(oid, crate::m3d::Mat4 { m: gm });
                                } else if (ptype == 49 || ptype == 50) && po + 16 <= data.len() {
                                    let p0 = read_f32_le(data, po).unwrap_or(60.0);
                                    let aspect = read_f32_le(data, po + 4).unwrap_or(1.0);
                                    let near = read_f32_le(data, po + 8).unwrap_or(0.1);
                                    let far = read_f32_le(data, po + 12).unwrap_or(1000.0);
                                    let mat = if ptype == 49 {
                                        crate::m3d::Mat4::parallel(p0, aspect, near, far)
                                    } else {
                                        crate::m3d::Mat4::perspective(p0, aspect, near, far)
                                    };
                                    context.m3g_camera_projections.insert(oid, mat);
                                }
                            }
                        }
                    }
                    19 => {
                        // KeyframeSequence: interp(1), repeat(1), enc(1), dur(4), validFirst(4), validLast(4), compCount(4), kfCount(4)
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if off + 23 <= data.len() {
                                let interp = i32::from(data[off]);
                                let repeat = i32::from(data[off + 1]);
                                let enc = data[off + 2];
                                let dur = read_u32_le(data, off + 3).unwrap_or(0) as i32;
                                let vfirst = read_u32_le(data, off + 7).unwrap_or(0) as i32;
                                let vlast = read_u32_le(data, off + 11).unwrap_or(0) as i32;
                                let ccnt = read_u32_le(data, off + 15).unwrap_or(0).min(16) as usize;
                                let kcnt = read_u32_le(data, off + 19).unwrap_or(0).min(8192) as usize;
                                heap.set_field(oid, "interpolation", JavaValue::Int(interp));
                                heap.set_field(oid, "repeatMode", JavaValue::Int(repeat));
                                heap.set_field(oid, "duration", JavaValue::Int(dur));
                                heap.set_field(oid, "validRangeFirst", JavaValue::Int(vfirst));
                                heap.set_field(oid, "validRangeLast", JavaValue::Int(vlast));
                                heap.set_field(oid, "componentCount", JavaValue::Int(ccnt as i32));
                                heap.set_field(oid, "keyframeCount", JavaValue::Int(kcnt as i32));
                                let mut ko = off + 23;
                                let mut times = Vec::with_capacity(kcnt);
                                let mut values = Vec::with_capacity(kcnt.saturating_mul(ccnt));
                                if enc == 0 {
                                    for _ in 0..kcnt {
                                        times.push(read_u32_le(data, ko).unwrap_or(0) as i32);
                                        ko += 4;
                                        for _ in 0..ccnt {
                                            values.push(read_f32_le(data, ko).unwrap_or(0.0));
                                            ko += 4;
                                        }
                                    }
                                } else if enc == 1 || enc == 2 {
                                    let mut bias = vec![0.0f32; ccnt];
                                    let mut scale = vec![1.0f32; ccnt];
                                    for b in &mut bias {
                                        *b = read_f32_le(data, ko).unwrap_or(0.0);
                                        ko += 4;
                                    }
                                    for s in &mut scale {
                                        *s = read_f32_le(data, ko).unwrap_or(1.0);
                                        ko += 4;
                                    }
                                    let inv_max = if enc == 1 { 1.0 / 255.0 } else { 1.0 / 65535.0 };
                                    for _ in 0..kcnt {
                                        times.push(read_u32_le(data, ko).unwrap_or(0) as i32);
                                        ko += 4;
                                        for ci in 0..ccnt {
                                            let q = if enc == 1 {
                                                let v = data.get(ko).copied().unwrap_or(0) as f32;
                                                ko += 1;
                                                v
                                            } else {
                                                let v = read_u16_le(data, ko).unwrap_or(0) as f32;
                                                ko += 2;
                                                v
                                            };
                                            values.push(q * inv_max * scale[ci] + bias[ci]);
                                        }
                                    }
                                }
                                let t_arr = heap.alloc_array(ArrayData::Int(times));
                                let v_arr = heap.alloc_array(ArrayData::Float(values));
                                heap.set_field(oid, "times", JavaValue::Object(Some(t_arr)));
                                heap.set_field(oid, "values", JavaValue::Object(Some(v_arr)));
                            }
                        }
                    }
                    6 => {
                        // CompositingMode: depthTest(1), depthWrite(1), colorWrite(1), alphaWrite(1),
                        // blending(1), alphaThreshold(1), depthOffsetFactor(4), depthOffsetUnits(4)
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if off + 14 <= data.len() {
                                heap.set_field(oid, "depthTest", JavaValue::Int(i32::from(data[off] != 0)));
                                heap.set_field(oid, "depthWrite", JavaValue::Int(i32::from(data[off + 1] != 0)));
                                heap.set_field(oid, "colorWrite", JavaValue::Int(i32::from(data[off + 2] != 0)));
                                heap.set_field(oid, "alphaWrite", JavaValue::Int(i32::from(data[off + 3] != 0)));
                                heap.set_field(oid, "blending", JavaValue::Int(i32::from(data[off + 4])));
                                heap.set_field(oid, "alphaThreshold", JavaValue::Float(f32::from(data[off + 5]) / 255.0));
                                if let Some(f) = read_f32_le(data, off + 6) {
                                    heap.set_field(oid, "depthOffsetFactor", JavaValue::Float(f));
                                }
                                if let Some(u) = read_f32_le(data, off + 10) {
                                    heap.set_field(oid, "depthOffsetUnits", JavaValue::Float(u));
                                }
                            }
                        }
                    }
                    8 => {
                        // PolygonMode: culling(1), shading(1), winding(1), twoSided(1), localCam(1), perspCorr(1)
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if off + 6 <= data.len() {
                                heap.set_field(oid, "culling", JavaValue::Int(i32::from(data[off])));
                                heap.set_field(oid, "shading", JavaValue::Int(i32::from(data[off + 1])));
                                heap.set_field(oid, "winding", JavaValue::Int(i32::from(data[off + 2])));
                                heap.set_field(oid, "twoSidedLighting", JavaValue::Int(i32::from(data[off + 3] != 0)));
                                heap.set_field(oid, "localCameraLighting", JavaValue::Int(i32::from(data[off + 4] != 0)));
                                heap.set_field(oid, "perspectiveCorrection", JavaValue::Int(i32::from(data[off + 5] != 0)));
                            }
                        }
                    }
                    10 => {
                        // Image2D: format(1), isMutable(1), width(4), height(4), [paletteLen(4), palette, pixelsLen(4), pixels]
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if off + 10 <= data.len() {
                                let fmt = data[off];
                                let is_mutable = data[off + 1] != 0;
                                let w = read_u32_le(data, off + 2).unwrap_or(0) as usize;
                                let h = read_u32_le(data, off + 6).unwrap_or(0) as usize;
                                if !is_mutable && w > 0 && h > 0 && w <= 2048 && h <= 2048 {
                                    let mut io = off + 10;
                                    if let Some(pal_len) = read_u32_le(data, io).map(|v| v as usize) {
                                        io += 4;
                                        if let Some(palette) = data.get(io..io.saturating_add(pal_len)) {
                                            io += pal_len;
                                            if let Some(pix_len) = read_u32_le(data, io).map(|v| v as usize) {
                                                io += 4;
                                                if let Some(pix_bytes) = data.get(io..io.saturating_add(pix_len)) {
                                                    let bpp: usize = match fmt {
                                                        96 | 97 => 1, // ALPHA / LUMINANCE
                                                        98 => 2,      // LUMINANCE_ALPHA
                                                        99 => 3,      // RGB
                                                        100 => 4,     // RGBA
                                                        _ => 3,
                                                    };
                                                    let npix = w.saturating_mul(h);
                                                    let mut rgba = vec![0xFFFF_FFFFu32; npix];
                                                    let decode_sample = |src: &[u8], idx: usize| -> u32 {
                                                        match fmt {
                                                            96 => {
                                                                let a = src.get(idx).copied().unwrap_or(255);
                                                                make_rgba(255, 255, 255, a)
                                                            }
                                                            97 => {
                                                                let l = src.get(idx).copied().unwrap_or(255);
                                                                make_rgba(l, l, l, 255)
                                                            }
                                                            98 => {
                                                                let l = src.get(idx).copied().unwrap_or(255);
                                                                let a = src.get(idx + 1).copied().unwrap_or(255);
                                                                make_rgba(l, l, l, a)
                                                            }
                                                            99 => {
                                                                let r = src.get(idx).copied().unwrap_or(255);
                                                                let g = src.get(idx + 1).copied().unwrap_or(255);
                                                                let b = src.get(idx + 2).copied().unwrap_or(255);
                                                                make_rgba(r, g, b, 255)
                                                            }
                                                            100 => {
                                                                let r = src.get(idx).copied().unwrap_or(255);
                                                                let g = src.get(idx + 1).copied().unwrap_or(255);
                                                                let b = src.get(idx + 2).copied().unwrap_or(255);
                                                                let a = src.get(idx + 3).copied().unwrap_or(255);
                                                                make_rgba(r, g, b, a)
                                                            }
                                                            _ => 0xFFFF_FFFF,
                                                        }
                                                    };
                                                    if !palette.is_empty() {
                                                        for (i, dst) in rgba.iter_mut().enumerate() {
                                                            let pi = pix_bytes.get(i).copied().unwrap_or(0) as usize;
                                                            *dst = decode_sample(palette, pi * bpp);
                                                        }
                                                    } else {
                                                        for (i, dst) in rgba.iter_mut().enumerate() {
                                                            *dst = decode_sample(pix_bytes, i * bpp);
                                                        }
                                                    }
                                                    let img = Image::new_immutable(w as i32, h as i32, rgba);
                                                    let lcdui_img = heap.alloc_instance("javax/microedition/lcdui/Image");
                                                    context.images.insert(lcdui_img, img);
                                                    heap.set_field(oid, "image", JavaValue::Object(Some(lcdui_img)));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    11 => {
                        // TriangleStripArray: encoding(1), startIndex or indices[], stripLengths[]
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if let Some(&enc) = data.get(off) {
                                let mut io = off + 1;
                                let mut parsed_ok = true;
                                match enc {
                                    0 => {
                                        if let Some(si) = read_u32_le(data, io) {
                                            heap.set_field(oid, "firstIndex", JavaValue::Int(si as i32));
                                            io += 4;
                                        } else {
                                            parsed_ok = false;
                                        }
                                    }
                                    1 => {
                                        if let Some(&si) = data.get(io) {
                                            heap.set_field(oid, "firstIndex", JavaValue::Int(i32::from(si)));
                                            io += 1;
                                        } else {
                                            parsed_ok = false;
                                        }
                                    }
                                    2 => {
                                        if let Some(si) = read_u16_le(data, io) {
                                            heap.set_field(oid, "firstIndex", JavaValue::Int(i32::from(si)));
                                            io += 2;
                                        } else {
                                            parsed_ok = false;
                                        }
                                    }
                                    128..=130 => {
                                        if let Some(cnt) = read_u32_le(data, io).map(|v| (v as usize).min(262_144)) {
                                            io += 4;
                                            let mut inds = Vec::with_capacity(cnt);
                                            for _ in 0..cnt {
                                                let idx_val = match enc {
                                                    128 => {
                                                        let v = read_u32_le(data, io).map(|x| x as i32);
                                                        io += 4;
                                                        v
                                                    }
                                                    129 => {
                                                        let v = data.get(io).copied().map(i32::from);
                                                        io += 1;
                                                        v
                                                    }
                                                    _ => {
                                                        let v = read_u16_le(data, io).map(i32::from);
                                                        io += 2;
                                                        v
                                                    }
                                                };
                                                if let Some(v) = idx_val {
                                                    inds.push(v);
                                                } else {
                                                    parsed_ok = false;
                                                    break;
                                                }
                                            }
                                            if parsed_ok {
                                                let arr = heap.alloc_array(ArrayData::Int(inds));
                                                heap.set_field(oid, "indices", JavaValue::Object(Some(arr)));
                                            }
                                        } else {
                                            parsed_ok = false;
                                        }
                                    }
                                    _ => parsed_ok = false,
                                }
                                if parsed_ok {
                                    if let Some(scnt) = read_u32_le(data, io).map(|v| (v as usize).min(65_536)) {
                                        io += 4;
                                        let mut strips = Vec::with_capacity(scnt);
                                        for si in 0..scnt {
                                            if let Some(sl) = read_u32_le(data, io + si * 4) {
                                                strips.push(sl as i32);
                                            }
                                        }
                                        let arr = heap.alloc_array(ArrayData::Int(strips));
                                        heap.set_field(oid, "stripLengths", JavaValue::Object(Some(arr)));
                                    }
                                }
                            }
                        }
                    }
                    13 => {
                        // Material: ambientRGB(3), diffuseRGBA(4), emissiveRGB(3), specularRGB(3), shininess(4), vertexColorTracking(1)
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if off + 18 <= data.len() {
                                let amb = ((data[off] as i32) << 16)
                                    | ((data[off + 1] as i32) << 8)
                                    | (data[off + 2] as i32);
                                let diff = ((data[off + 6] as u32) << 24)
                                    | ((data[off + 3] as u32) << 16)
                                    | ((data[off + 4] as u32) << 8)
                                    | (data[off + 5] as u32);
                                let emi = ((data[off + 7] as i32) << 16)
                                    | ((data[off + 8] as i32) << 8)
                                    | (data[off + 9] as i32);
                                let spec = ((data[off + 10] as i32) << 16)
                                    | ((data[off + 11] as i32) << 8)
                                    | (data[off + 12] as i32);
                                heap.set_field(oid, "color_1024", JavaValue::Int(amb));
                                heap.set_field(oid, "color_2048", JavaValue::Int(diff as i32));
                                heap.set_field(oid, "color_4096", JavaValue::Int(emi));
                                heap.set_field(oid, "color_8192", JavaValue::Int(spec));
                                if let Some(shin) = read_f32_le(data, off + 13) {
                                    heap.set_field(oid, "shininess", JavaValue::Float(shin));
                                }
                                heap.set_field(
                                    oid,
                                    "vertexColorTracking",
                                    JavaValue::Int(i32::from(data[off + 17] != 0)),
                                );
                            }
                        }
                    }
                    20 => {
                        // VertexArray: componentSize(1), componentCount(1), encoding(1), vertexCount(2), vertices[...]
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if off + 5 <= data.len() {
                                let comp_size = data[off] as usize;
                                let comp_count = (data[off + 1] as usize).clamp(1, 4);
                                let encoding = data[off + 2];
                                let vcount = read_u16_le(data, off + 3).unwrap_or(0) as usize;
                                let mut vo = off + 5;
                                let mut out = Vec::with_capacity(vcount.saturating_mul(comp_count));
                                let mut prev = [0i32; 4];
                                for vi in 0..vcount {
                                    for prev_c in prev.iter_mut().take(comp_count) {
                                        let raw_opt: Option<i32> = if comp_size == 1 {
                                            let v = data.get(vo).map(|&b| (b as i8) as i32);
                                            vo += 1;
                                            v
                                        } else if comp_size == 2 {
                                            let v = read_u16_le(data, vo).map(|s| (s as i16) as i32);
                                            vo += 2;
                                            v
                                        } else {
                                            None
                                        };
                                        let val = if let Some(raw) = raw_opt {
                                            if encoding == 1 && vi > 0 {
                                                *prev_c = prev_c.wrapping_add(raw);
                                                *prev_c
                                            } else {
                                                *prev_c = raw;
                                                raw
                                            }
                                        } else {
                                            0
                                        };
                                        out.push(val as f32);
                                    }
                                }
                                heap.set_field(oid, "vertexCount", JavaValue::Int(vcount as i32));
                                heap.set_field(oid, "componentCount", JavaValue::Int(comp_count as i32));
                                heap.set_field(oid, "componentSize", JavaValue::Int(comp_size as i32));
                                let arr = heap.alloc_array(ArrayData::Float(out));
                                heap.set_field(oid, "data", JavaValue::Object(Some(arr)));
                            }
                        }
                    }
                    2 => {
                        // AnimationTrack: keyframeSequence(4), animationController(4), propertyID(4)
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if let Some(ks) = read_u32_le(data, off)
                                .and_then(|i| resolve_m3g_ref(i, &all_stream_objs, &mut referenced))
                            {
                                heap.set_field(oid, "keyframeSequence", JavaValue::Object(Some(ks)));
                                heap.set_field(oid, "sequence", JavaValue::Object(Some(ks)));
                            }
                            if let Some(ac) = read_u32_le(data, off + 4)
                                .and_then(|i| resolve_m3g_ref(i, &all_stream_objs, &mut referenced))
                            {
                                heap.set_field(oid, "controller", JavaValue::Object(Some(ac)));
                            }
                            if let Some(prop) = read_u32_le(data, off + 8) {
                                heap.set_field(oid, "property", JavaValue::Int(prop as i32));
                            }
                        }
                    }
                    3 => {
                        // Appearance: layer(1), cm(4), fog(4), pm(4), mat(4), texCount(4), textures...
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if off + 21 <= data.len() {
                                if let Some(cm) = read_u32_le(data, off + 1).and_then(|i| {
                                    resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                }) {
                                    heap.set_field(oid, "compositingMode", JavaValue::Object(Some(cm)));
                                }
                                if let Some(fg) = read_u32_le(data, off + 5).and_then(|i| {
                                    resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                }) {
                                    heap.set_field(oid, "fog", JavaValue::Object(Some(fg)));
                                }
                                if let Some(pm) = read_u32_le(data, off + 9).and_then(|i| {
                                    resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                }) {
                                    heap.set_field(oid, "polygonMode", JavaValue::Object(Some(pm)));
                                }
                                if let Some(mat) = read_u32_le(data, off + 13).and_then(|i| {
                                    resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                }) {
                                    heap.set_field(oid, "material", JavaValue::Object(Some(mat)));
                                }
                                let tcount = read_u32_le(data, off + 17).unwrap_or(0).min(16) as usize;
                                for ti in 0..tcount {
                                    if let Some(tx) = read_u32_le(data, off + 21 + ti * 4).and_then(|i| {
                                        resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                    }) {
                                        heap.set_field(oid, &format!("texture{ti}"), JavaValue::Object(Some(tx)));
                                    }
                                }
                            }
                        }
                    }
                    4 => {
                        // Background: colorRGBA(4), image(4), modeX(1), modeY(1), cropX(4), cropY(4), cropW(4), cropH(4), depthClear(1), colorClear(1)
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if off + 4 <= data.len() {
                                let r = data[off] as u32;
                                let g = data[off + 1] as u32;
                                let b = data[off + 2] as u32;
                                let a = data[off + 3] as u32;
                                let argb = (a << 24) | (r << 16) | (g << 8) | b;
                                heap.set_field(oid, "color", JavaValue::Int(argb as i32));
                            }
                            if let Some(img) = read_u32_le(data, off + 4)
                                .and_then(|i| resolve_m3g_ref(i, &all_stream_objs, &mut referenced))
                            {
                                heap.set_field(oid, "image", JavaValue::Object(Some(img)));
                            }
                            if off + 28 <= data.len() {
                                heap.set_field(oid, "imageModeX", JavaValue::Int(i32::from(data[off + 8])));
                                heap.set_field(oid, "imageModeY", JavaValue::Int(i32::from(data[off + 9])));
                                if let Some(cx) = read_u32_le(data, off + 10) {
                                    heap.set_field(oid, "cropX", JavaValue::Int(cx as i32));
                                }
                                if let Some(cy) = read_u32_le(data, off + 14) {
                                    heap.set_field(oid, "cropY", JavaValue::Int(cy as i32));
                                }
                                if let Some(cw) = read_u32_le(data, off + 18) {
                                    heap.set_field(oid, "cropWidth", JavaValue::Int(cw as i32));
                                }
                                if let Some(ch) = read_u32_le(data, off + 22) {
                                    heap.set_field(oid, "cropHeight", JavaValue::Int(ch as i32));
                                }
                                heap.set_field(oid, "depthClearEnable", JavaValue::Int(i32::from(data[off + 26] != 0)));
                                heap.set_field(oid, "colorClearEnable", JavaValue::Int(i32::from(data[off + 27] != 0)));
                            }
                        }
                    }
                    9 | 22 => {
                        // Group / World: childrenCount(4), children[...]; World: activeCamera(4), background(4)
                        if let Some((off, z_ref, y_ref)) = m3g_node_body_offset(data) {
                            if let Some(zr) = z_ref {
                                let _ = resolve_m3g_ref(zr, &all_stream_objs, &mut referenced);
                            }
                            if let Some(yr) = y_ref {
                                let _ = resolve_m3g_ref(yr, &all_stream_objs, &mut referenced);
                            }
                            if let Some(ccount) = read_u32_le(data, off) {
                                let cnt = (ccount as usize).min(4096);
                                let children = context.m3g_children.entry(oid).or_default();
                                for ci in 0..cnt {
                                    if let Some(ch) = read_u32_le(data, off + 4 + ci * 4).and_then(|i| {
                                        resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                    }) {
                                        if ch != oid && !children.contains(&ch) {
                                            children.push(ch);
                                            any_group_children_wired = true;
                                        }
                                    }
                                }
                                if *otype == 22 {
                                    let w_off = off + 4 + cnt * 4;
                                    if let Some(cam) = read_u32_le(data, w_off).and_then(|i| {
                                        resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                    }) {
                                        heap.set_field(oid, "activeCamera", JavaValue::Object(Some(cam)));
                                    }
                                    if let Some(bg) = read_u32_le(data, w_off + 4).and_then(|i| {
                                        resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                    }) {
                                        heap.set_field(oid, "background", JavaValue::Object(Some(bg)));
                                    }
                                }
                            }
                        }
                    }
                    14..=16 => {
                        // Mesh / MorphingMesh / SkinnedMesh
                        if let Some((off, z_ref, y_ref)) = m3g_node_body_offset(data) {
                            if let Some(zr) = z_ref {
                                let _ = resolve_m3g_ref(zr, &all_stream_objs, &mut referenced);
                            }
                            if let Some(yr) = y_ref {
                                let _ = resolve_m3g_ref(yr, &all_stream_objs, &mut referenced);
                            }
                            if let Some(vb) = read_u32_le(data, off).and_then(|i| {
                                resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                            }) {
                                heap.set_field(oid, "vertexBuffer", JavaValue::Object(Some(vb)));
                            }
                            if let Some(scount) = read_u32_le(data, off + 4) {
                                let cnt = (scount as usize).min(256);
                                if cnt > 0 && off + 8 + cnt * 8 <= data.len() {
                                    let mut ibs = Vec::with_capacity(cnt);
                                    let mut aps = Vec::with_capacity(cnt);
                                    for si in 0..cnt {
                                        let ib = read_u32_le(data, off + 8 + si * 8).and_then(|i| {
                                            resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                        });
                                        let ap = read_u32_le(data, off + 12 + si * 8).and_then(|i| {
                                            resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                        });
                                        ibs.push(ib);
                                        aps.push(ap);
                                    }
                                    let ib_arr = heap.alloc_array_typed(
                                        ArrayData::Reference(ibs),
                                        "[Ljavax/microedition/m3g/IndexBuffer;".to_string(),
                                    );
                                    let ap_arr = heap.alloc_array_typed(
                                        ArrayData::Reference(aps),
                                        "[Ljavax/microedition/m3g/Appearance;".to_string(),
                                    );
                                    heap.set_field(oid, "indexBuffer", JavaValue::Object(Some(ib_arr)));
                                    heap.set_field(oid, "appearance", JavaValue::Object(Some(ap_arr)));
                                }
                                let after_sub = off + 8 + cnt * 8;
                                if *otype == 16 {
                                    if let Some(skel) = read_u32_le(data, after_sub).and_then(|i| {
                                        resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                                    }) {
                                        heap.set_field(oid, "skeleton", JavaValue::Object(Some(skel)));
                                    }
                                } else if *otype == 15 {
                                    if let Some(mc) = read_u32_le(data, after_sub) {
                                        let mcnt = (mc as usize).min(64);
                                        for mi in 0..mcnt {
                                            if let Some(idx) = read_u32_le(data, after_sub + 4 + mi * 8) {
                                                let _ = resolve_m3g_ref(idx, &all_stream_objs, &mut referenced);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    17 => {
                        // Texture2D: image(4), blendColorRGB(3), blending(1), wrapS(1), wrapT(1), levelFilter(1), imageFilter(1)
                        if let Some(off) = m3g_transformable_body_offset(data) {
                            if let Some(img) = read_u32_le(data, off).and_then(|i| {
                                resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                            }) {
                                heap.set_field(oid, "image2D", JavaValue::Object(Some(img)));
                            }
                            if off + 12 <= data.len() {
                                let bc = ((data[off + 4] as i32) << 16)
                                    | ((data[off + 5] as i32) << 8)
                                    | (data[off + 6] as i32);
                                heap.set_field(oid, "blendColor", JavaValue::Int(bc));
                                heap.set_field(oid, "blending", JavaValue::Int(i32::from(data[off + 7])));
                                heap.set_field(oid, "wrappingS", JavaValue::Int(i32::from(data[off + 8])));
                                heap.set_field(oid, "wrappingT", JavaValue::Int(i32::from(data[off + 9])));
                            }
                        }
                    }
                    18 => {
                        // Sprite3D: image(4), appearance(4), isScaled(1), cropX(4), cropY(4), cropW(4), cropH(4)
                        if let Some((off, z_ref, y_ref)) = m3g_node_body_offset(data) {
                            if let Some(zr) = z_ref {
                                let _ = resolve_m3g_ref(zr, &all_stream_objs, &mut referenced);
                            }
                            if let Some(yr) = y_ref {
                                let _ = resolve_m3g_ref(yr, &all_stream_objs, &mut referenced);
                            }
                            if let Some(img) = read_u32_le(data, off).and_then(|i| {
                                resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                            }) {
                                heap.set_field(oid, "image", JavaValue::Object(Some(img)));
                            }
                            if let Some(ap) = read_u32_le(data, off + 4).and_then(|i| {
                                resolve_m3g_ref(i, &all_stream_objs, &mut referenced)
                            }) {
                                heap.set_field(oid, "appearance", JavaValue::Object(Some(ap)));
                            }
                            if off + 25 <= data.len() {
                                heap.set_field(oid, "scaled", JavaValue::Int(i32::from(data[off + 8] != 0)));
                                if let Some(cx) = read_u32_le(data, off + 9) {
                                    heap.set_field(oid, "cropX", JavaValue::Int(cx as i32));
                                }
                                if let Some(cy) = read_u32_le(data, off + 13) {
                                    heap.set_field(oid, "cropY", JavaValue::Int(cy as i32));
                                }
                                if let Some(cw) = read_u32_le(data, off + 17) {
                                    heap.set_field(oid, "cropWidth", JavaValue::Int(cw as i32));
                                }
                                if let Some(ch) = read_u32_le(data, off + 21) {
                                    heap.set_field(oid, "cropHeight", JavaValue::Int(ch as i32));
                                }
                            }
                        }
                    }
                    21 => {
                        // VertexBuffer
                        if let Some(off) = m3g_object3d_body_offset(data) {
                            if off + 4 <= data.len() {
                                let r = data[off] as u32;
                                let g = data[off + 1] as u32;
                                let b = data[off + 2] as u32;
                                let a = data[off + 3] as u32;
                                let argb = (a << 24) | (r << 16) | (g << 8) | b;
                                heap.set_field(oid, "defaultColor", JavaValue::Int(argb as i32));
                            }
                            let mut vo = off + 4;
                            if let Some(pos_idx) = read_u32_le(data, vo) {
                                vo += 4;
                                if let Some(va) = resolve_m3g_ref(pos_idx, &all_stream_objs, &mut referenced) {
                                    heap.set_field(oid, "positions", JavaValue::Object(Some(va)));
                                    if let (Some(bx), Some(by), Some(bz), Some(sc)) = (
                                        read_f32_le(data, vo),
                                        read_f32_le(data, vo + 4),
                                        read_f32_le(data, vo + 8),
                                        read_f32_le(data, vo + 12),
                                    ) {
                                        heap.set_field(oid, "posBiasX", JavaValue::Float(bx));
                                        heap.set_field(oid, "posBiasY", JavaValue::Float(by));
                                        heap.set_field(oid, "posBiasZ", JavaValue::Float(bz));
                                        heap.set_field(oid, "posScale", JavaValue::Float(sc));
                                    }
                                    vo += 16; // positionBias[3] + positionScale
                                }
                                if let Some(n_idx) = read_u32_le(data, vo) {
                                    vo += 4;
                                    if let Some(na) = resolve_m3g_ref(n_idx, &all_stream_objs, &mut referenced) {
                                        heap.set_field(oid, "normals", JavaValue::Object(Some(na)));
                                    }
                                    if let Some(c_idx) = read_u32_le(data, vo) {
                                        vo += 4;
                                        if let Some(ca) = resolve_m3g_ref(c_idx, &all_stream_objs, &mut referenced) {
                                            heap.set_field(oid, "colors", JavaValue::Object(Some(ca)));
                                        }
                                        if let Some(tc_cnt) = read_u32_le(data, vo) {
                                            vo += 4;
                                            let tcnt = (tc_cnt as usize).min(8);
                                            for ti in 0..tcnt {
                                                if let Some(tc_idx) = read_u32_le(data, vo) {
                                                    vo += 4;
                                                    if let Some(ta) = resolve_m3g_ref(tc_idx, &all_stream_objs, &mut referenced) {
                                                        if ti == 0 {
                                                            heap.set_field(oid, "texCoords", JavaValue::Object(Some(ta)));
                                                            if let (Some(bu), Some(bv), Some(sc)) = (
                                                                read_f32_le(data, vo),
                                                                read_f32_le(data, vo + 4),
                                                                read_f32_le(data, vo + 12),
                                                            ) {
                                                                heap.set_field(oid, "texBiasU", JavaValue::Float(bu));
                                                                heap.set_field(oid, "texBiasV", JavaValue::Float(bv));
                                                                heap.set_field(oid, "texScale", JavaValue::Float(sc));
                                                            }
                                                        }
                                                        vo += 16;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }

            let unreferenced_roots: Vec<ObjectId> = parsed_records
                .iter()
                .enumerate()
                .filter_map(|(i, (otype, oid_opt, _))| {
                    if *otype != 0 && !referenced.get(i).copied().unwrap_or(false) {
                        *oid_opt
                    } else {
                        None
                    }
                })
                .collect();
            let any_refs_parsed = referenced.iter().any(|&r| r);

            let has_real_scene_graph = parsed_records.iter().any(|(otype, _, data)| {
                matches!(*otype, 3 | 9 | 14..=16 | 22) && m3g_object3d_body_offset(data).is_some()
            });

            if any_refs_parsed && has_real_scene_graph && !unreferenced_roots.is_empty() {
                if !any_group_children_wired {
                    if let Some(&w) = worlds.first() {
                        let children = context.m3g_children.entry(w).or_default();
                        for oid in renderable_nodes.iter().chain(aux_nodes.iter()).copied() {
                            if oid != w && !children.contains(&oid) {
                                children.push(oid);
                            }
                        }
                    }
                }
                if !all_objs.is_empty() {
                    let ref_elems: Vec<Option<ObjectId>> = all_objs.into_iter().map(Some).collect();
                    let refs_arr = heap.alloc_array_typed(
                        ArrayData::Reference(ref_elems),
                        "[Ljavax/microedition/m3g/Object3D;".to_string(),
                    );
                    heap.set_field(
                        unreferenced_roots[0],
                        "__m3g_refs",
                        JavaValue::Object(Some(refs_arr)),
                    );
                }
                let root_elems: Vec<Option<ObjectId>> =
                    unreferenced_roots.into_iter().map(Some).collect();
                let arr_id = heap.alloc_array_typed(
                    ArrayData::Reference(root_elems),
                    "[Ljavax/microedition/m3g/Object3D;".to_string(),
                );
                return Some(Ok(Some(JavaValue::Object(Some(arr_id)))));
            }

            let root_obj = if let Some(&w) = worlds.first() {
                w
            } else if let Some(&cand) = root_candidates.last() {
                cand
            } else if let Some(&last) = all_objs.last() {
                last
            } else {
                heap.alloc_instance("javax/microedition/m3g/World")
            };
            // Group.getChild(int) / World.getChild(int) MUST only return Node subclasses
            // (Mesh/Group/Sprite3D/Camera/Light), never Image2D/Material/VertexArray.
            let children = context.m3g_children.entry(root_obj).or_default();
            for oid in renderable_nodes.iter().chain(aux_nodes.iter()).copied() {
                if oid != root_obj && !children.contains(&oid) {
                    children.push(oid);
                }
            }
            // Keep all loaded Object3D references reachable for Object3D.find(userID)
            if !all_objs.is_empty() {
                let ref_elems: Vec<Option<ObjectId>> = all_objs.into_iter().map(Some).collect();
                let refs_arr = heap.alloc_array_typed(
                    ArrayData::Reference(ref_elems),
                    "[Ljavax/microedition/m3g/Object3D;".to_string(),
                );
                heap.set_field(root_obj, "__m3g_refs", JavaValue::Object(Some(refs_arr)));
            }
            let arr_id = heap.alloc_array_typed(
                ArrayData::Reference(vec![Some(root_obj)]),
                "[Ljavax/microedition/m3g/Object3D;".to_string(),
            );
            return Some(Ok(Some(JavaValue::Object(Some(arr_id)))));
        }

        if cls == "javax/microedition/m3g/Group"
            || cls == "javax/microedition/m3g/World"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Group")
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/World")
        {
            let parent_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Some(Ok(None));
                    }
                }
                "addChild" => {
                    let child_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let Some(child_id) = child_opt {
                        let list = context.m3g_children.entry(parent_id).or_default();
                        if !list.contains(&child_id) {
                            list.push(child_id);
                        }
                    }
                    return Some(Ok(None));
                }
                "removeChild" => {
                    let child_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let Some(child_id) = child_opt {
                        if let Some(list) = context.m3g_children.get_mut(&parent_id) {
                            list.retain(|&c| c != child_id);
                        }
                    }
                    return Some(Ok(None));
                }
                "pick" => return Some(Ok(Some(JavaValue::Int(0)))),
                "getChildCount" => {
                    let count = context
                        .m3g_children
                        .get(&parent_id)
                        .map(|v| v.len() as i32)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(count))));
                }
                "getChild" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.m3g_children.entry(parent_id).or_default();
                    if idx >= 0 && (idx as usize) < list.len() {
                        return Some(Ok(Some(JavaValue::Object(Some(list[idx as usize])))));
                    }
                    // Fallback for scenes loaded from Loader.load or empty World/Group:
                    // Allocate a valid stub Node, register it in m3g_children up to idx so subsequent
                    // calls return the same object.
                    let target_idx = idx.max(0) as usize;
                    while list.len() <= target_idx {
                        let stub_node = heap.alloc_instance("javax/microedition/m3g/Node");
                        list.push(stub_node);
                    }
                    return Some(Ok(Some(JavaValue::Object(Some(list[target_idx])))));
                }
                "getActiveCamera" => {
                    if let Ok(Some(cam_id)) = heap.get_field(parent_id, "activeCamera").as_object() {
                        return Some(Ok(Some(JavaValue::Object(Some(cam_id)))));
                    }
                    let cam_id = heap.alloc_instance("javax/microedition/m3g/Camera");
                    heap.set_field(parent_id, "activeCamera", JavaValue::Object(Some(cam_id)));
                    return Some(Ok(Some(JavaValue::Object(Some(cam_id)))));
                }
                "setActiveCamera" => {
                    if let Some(cam) = args.first() {
                        heap.set_field(parent_id, "activeCamera", *cam);
                    }
                    return Some(Ok(None));
                }
                "getBackground" => {
                    if let Ok(Some(bg_id)) = heap.get_field(parent_id, "background").as_object() {
                        return Some(Ok(Some(JavaValue::Object(Some(bg_id)))));
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "setBackground" => {
                    if let Some(bg) = args.first() {
                        heap.set_field(parent_id, "background", *bg);
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Transform" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mat = if let Some(other_id) =
                        args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        context
                            .m3g_transforms
                            .get(&other_id)
                            .copied()
                            .unwrap_or_default()
                    } else {
                        crate::m3d::Mat4::identity()
                    };
                    context.m3g_transforms.insert(r, mat);
                    return Some(Ok(None));
                }
                "setIdentity" => {
                    context
                        .m3g_transforms
                        .insert(r, crate::m3d::Mat4::identity());
                    return Some(Ok(None));
                }
                "set" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get(arr_id) {
                            context
                                .m3g_transforms
                                .insert(r, crate::m3d::Mat4::from_slice(f));
                        } else if let Some(&other_mat) = context.m3g_transforms.get(&arr_id) {
                            context.m3g_transforms.insert(r, other_mat);
                        }
                    }
                    return Some(Ok(None));
                }
                "get" => {
                    let mat = context
                        .m3g_transforms
                        .get(&r)
                        .copied()
                        .unwrap_or_default();
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            let n = f.len().min(16);
                            f[..n].copy_from_slice(&mat.m[..n]);
                        }
                    }
                    return Some(Ok(None));
                }
                "postMultiply" => {
                    if let Some(other_id) = args.first().and_then(|v| v.as_object().ok()).flatten()
                    {
                        let rhs = context
                            .m3g_transforms
                            .get(&other_id)
                            .copied()
                            .unwrap_or_default();
                        let entry = context.m3g_transforms.entry(r).or_default();
                        *entry = entry.mul(&rhs);
                    }
                    return Some(Ok(None));
                }
                "postTranslate" => {
                    let tx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ty = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let tz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_translate(tx, ty, tz);
                    return Some(Ok(None));
                }
                "postScale" => {
                    let sx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sy = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_scale(sx, sy, sz);
                    return Some(Ok(None));
                }
                "postRotate" => {
                    let ang = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ax = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ay = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let az = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_rotate(ang, ax, ay, az);
                    return Some(Ok(None));
                }
                "postRotateQuat" => {
                    let qx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let qy = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let qz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let qw = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_rotate_quat(qx, qy, qz, qw);
                    return Some(Ok(None));
                }
                "invert" => {
                    context.m3g_transforms.entry(r).or_default().invert();
                    return Some(Ok(None));
                }
                "transpose" => {
                    context.m3g_transforms.entry(r).or_default().transpose();
                    return Some(Ok(None));
                }
                "transform" => {
                    let mat = context
                        .m3g_transforms
                        .get(&r)
                        .copied()
                        .unwrap_or_default();
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            let mut i = 0;
                            while i + 3 < f.len() {
                                let out = mat.transform_vec4([f[i], f[i + 1], f[i + 2], f[i + 3]]);
                                f[i] = out[0];
                                f[i + 1] = out[1];
                                f[i + 2] = out[2];
                                f[i + 3] = out[3];
                                i += 4;
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Camera" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    context.m3g_camera_projections.insert(
                        r,
                        crate::m3d::Mat4::perspective(
                            60.0,
                            context.screen_width as f32 / context.screen_height.max(1) as f32,
                            0.1,
                            1000.0,
                        ),
                    );
                    return Some(Ok(None));
                }
                "setPerspective" => {
                    let fovy = args.first().and_then(|v| v.as_float().ok()).unwrap_or(60.0);
                    let aspect = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let near = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.1);
                    let far = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(1000.0);
                    let mat = crate::m3d::Mat4::perspective(fovy, aspect, near, far);
                    context.m3g_camera_projections.insert(r, mat);
                    context.renderer_3d.camera_proj = mat;
                    return Some(Ok(None));
                }
                "setParallel" => {
                    let h = args.first().and_then(|v| v.as_float().ok()).unwrap_or(10.0);
                    let aspect = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let near = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.1);
                    let far = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(1000.0);
                    let mat = crate::m3d::Mat4::parallel(h, aspect, near, far);
                    context.m3g_camera_projections.insert(r, mat);
                    context.renderer_3d.camera_proj = mat;
                    return Some(Ok(None));
                }
                "setGeneric" => {
                    if let Some(t_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let mat = context
                            .m3g_transforms
                            .get(&t_id)
                            .copied()
                            .unwrap_or_default();
                        context.m3g_camera_projections.insert(r, mat);
                        context.renderer_3d.camera_proj = mat;
                    }
                    return Some(Ok(None));
                }
                "getProjection" => {
                    let mat = context
                        .m3g_camera_projections
                        .get(&r)
                        .copied()
                        .unwrap_or(context.renderer_3d.camera_proj);
                    if let Some(arg_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arg_id) {
                            if f.len() >= 4 {
                                f[0] = 60.0;
                                f[1] = 1.0;
                                f[2] = 0.1;
                                f[3] = 1000.0;
                            }
                        } else {
                            context.m3g_transforms.insert(arg_id, mat);
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(50))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/VertexArray" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let count = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0);
                    let comps = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(3).max(1);
                    let size = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(2).max(1);
                    heap.set_field(r, "vertexCount", JavaValue::Int(count));
                    heap.set_field(r, "componentCount", JavaValue::Int(comps));
                    heap.set_field(r, "componentSize", JavaValue::Int(size));
                    let total = (count * comps) as usize;
                    let data_arr = heap.alloc_array(ArrayData::Float(vec![0.0; total]));
                    heap.set_field(r, "data", JavaValue::Object(Some(data_arr)));
                    return Some(Ok(None));
                }
                "set" => {
                    let first_v = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let num_v = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let src_id = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let comps = Self::m3g_opt_int(heap, r, "componentCount").unwrap_or(3).max(1) as usize;
                    let data_id = heap.get_field(r, "data").as_object().ok().flatten();
                    if let (Some(sid), Some(did)) = (src_id, data_id) {
                        let vals: Vec<f32> = match heap.get(sid) {
                            Some(ObjectData::Array(ArrayData::Short(s))) => {
                                s.iter().take(num_v * comps).map(|&x| x as f32).collect()
                            }
                            Some(ObjectData::Array(ArrayData::Byte(b))) => {
                                b.iter().take(num_v * comps).map(|&x| x as f32).collect()
                            }
                            Some(ObjectData::Array(ArrayData::Float(f))) => {
                                f.iter().take(num_v * comps).copied().collect()
                            }
                            _ => Vec::new(),
                        };
                        if let Some(ObjectData::Array(ArrayData::Float(dst))) = heap.get_mut(did) {
                            let start = first_v * comps;
                            for (i, &v) in vals.iter().enumerate() {
                                if start + i < dst.len() {
                                    dst[start + i] = v;
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "getVertexCount" => {
                    let c = heap.get_field(r, "vertexCount").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(c))));
                }
                "getComponentCount" => {
                    let c = Self::m3g_opt_int(heap, r, "componentCount").unwrap_or(3);
                    return Some(Ok(Some(JavaValue::Int(c))));
                }
                "getComponentType" => {
                    let s = Self::m3g_opt_int(heap, r, "componentSize").unwrap_or(2);
                    return Some(Ok(Some(JavaValue::Int(s))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/VertexBuffer" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "defaultColor", JavaValue::Int(0xFFFFFFFFu32 as i32));
                    heap.set_field(r, "posScale", JavaValue::Float(1.0));
                    heap.set_field(r, "texScale", JavaValue::Float(1.0));
                    return Some(Ok(None));
                }
                "setPositions" => {
                    let arr = args.first().copied().unwrap_or(JavaValue::NULL);
                    let scale = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    heap.set_field(r, "positions", arr);
                    heap.set_field(r, "posScale", JavaValue::Float(scale));
                    if let Some(bias_id) = args.get(2).and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(b))) = heap.get(bias_id) {
                            let bx = b.first().copied().unwrap_or(0.0);
                            let by = b.get(1).copied().unwrap_or(0.0);
                            let bz = b.get(2).copied().unwrap_or(0.0);
                            heap.set_field(r, "posBiasX", JavaValue::Float(bx));
                            heap.set_field(r, "posBiasY", JavaValue::Float(by));
                            heap.set_field(r, "posBiasZ", JavaValue::Float(bz));
                        }
                    }
                    return Some(Ok(None));
                }
                "getPositions" => return Some(Ok(Some(heap.get_field(r, "positions")))),
                "setTexCoords" => {
                    let arr = args.get(1).copied().unwrap_or(JavaValue::NULL);
                    let scale = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    heap.set_field(r, "texCoords", arr);
                    heap.set_field(r, "texScale", JavaValue::Float(scale));
                    if let Some(bias_id) = args.get(3).and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(b))) = heap.get(bias_id) {
                            let bx = b.first().copied().unwrap_or(0.0);
                            let by = b.get(1).copied().unwrap_or(0.0);
                            heap.set_field(r, "texBiasU", JavaValue::Float(bx));
                            heap.set_field(r, "texBiasV", JavaValue::Float(by));
                        }
                    }
                    return Some(Ok(None));
                }
                "getTexCoords" => return Some(Ok(Some(heap.get_field(r, "texCoords")))),
                "setNormals" => {
                    if let Some(arr) = args.first() {
                        heap.set_field(r, "normals", *arr);
                    }
                    return Some(Ok(None));
                }
                "getNormals" => return Some(Ok(Some(heap.get_field(r, "normals")))),
                "setColors" => {
                    if let Some(arr) = args.first() {
                        heap.set_field(r, "colors", *arr);
                    }
                    return Some(Ok(None));
                }
                "getColors" => return Some(Ok(Some(heap.get_field(r, "colors")))),
                "setDefaultColor" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(-1);
                    heap.set_field(r, "defaultColor", JavaValue::Int(c));
                    return Some(Ok(None));
                }
                "getDefaultColor" => {
                    let c = Self::m3g_opt_int(heap, r, "defaultColor").unwrap_or(-1);
                    return Some(Ok(Some(JavaValue::Int(c))));
                }
                "getVertexCount" => {
                    let count = heap
                        .get_field(r, "positions")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|pid| heap.get_field(pid, "vertexCount").as_int().ok())
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(count))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/TriangleStripArray"
            || cls == "javax/microedition/m3g/IndexBuffer"
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(first_arg) = args.first() {
                        match first_arg {
                            JavaValue::Int(first_idx) => {
                                heap.set_field(r, "firstIndex", JavaValue::Int(*first_idx));
                            }
                            JavaValue::Object(Some(indices_id)) => {
                                heap.set_field(
                                    r,
                                    "indices",
                                    JavaValue::Object(Some(*indices_id)),
                                );
                            }
                            _ => {}
                        }
                    }
                    if let Some(strips_arg) = args.get(1) {
                        heap.set_field(r, "stripLengths", *strips_arg);
                    }
                    return Some(Ok(None));
                }
                "getIndexCount" => {
                    let count = heap
                        .get_field(r, "stripLengths")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|sid| match heap.get(sid) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => {
                                Some(v.iter().map(|&l| (l - 2).max(0) * 3).sum::<i32>())
                            }
                            _ => None,
                        })
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(count))));
                }
                "getIndices" => {
                    let out_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let strips = heap
                        .get_field(r, "stripLengths")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|sid| match heap.get(sid) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    let explicit_indices = heap
                        .get_field(r, "indices")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|iid| match heap.get(iid) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                            _ => None,
                        });
                    let first_index = heap.get_field(r, "firstIndex").as_int().unwrap_or(0);

                    let mut expanded = Vec::new();
                    let mut cursor = 0usize;
                    for strip_len in strips {
                        let sl = strip_len.max(0) as usize;
                        if sl >= 3 {
                            for i in 0..(sl - 2) {
                                let idx_at = |k: usize| -> i32 {
                                    if let Some(ref arr) = explicit_indices {
                                        arr.get(cursor + k).copied().unwrap_or(0)
                                    } else {
                                        first_index + (cursor + k) as i32
                                    }
                                };
                                if i % 2 == 0 {
                                    expanded.push(idx_at(i));
                                    expanded.push(idx_at(i + 1));
                                    expanded.push(idx_at(i + 2));
                                } else {
                                    expanded.push(idx_at(i + 1));
                                    expanded.push(idx_at(i));
                                    expanded.push(idx_at(i + 2));
                                }
                            }
                        }
                        cursor += sl;
                    }
                    if let Some(oid) = out_id {
                        if let Some(ObjectData::Array(ArrayData::Int(dst))) = heap.get_mut(oid) {
                            let n = dst.len().min(expanded.len());
                            dst[..n].copy_from_slice(&expanded[..n]);
                        }
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Image2D" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let fmt = args.first().and_then(|v| v.as_int().ok()).unwrap_or(99);
                    heap.set_field(r, "format", JavaValue::Int(fmt));
                    if args.len() == 2 {
                        if let Some(img_obj) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                            if let Some(img) = context.images.get(&img_obj) {
                                heap.set_field(r, "width", JavaValue::Int(img.width));
                                heap.set_field(r, "height", JavaValue::Int(img.height));
                            }
                            heap.set_field(r, "image", JavaValue::Object(Some(img_obj)));
                        }
                    } else if args.len() >= 3 {
                        let w = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(16).max(1);
                        let h = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(16).max(1);
                        heap.set_field(r, "width", JavaValue::Int(w));
                        heap.set_field(r, "height", JavaValue::Int(h));
                    }
                    return Some(Ok(None));
                }
                "getWidth" => {
                    let w = Self::m3g_opt_int(heap, r, "width").unwrap_or(16);
                    return Some(Ok(Some(JavaValue::Int(w))));
                }
                "getHeight" => {
                    let h = Self::m3g_opt_int(heap, r, "height").unwrap_or(16);
                    return Some(Ok(Some(JavaValue::Int(h))));
                }
                "getFormat" => {
                    let f = Self::m3g_opt_int(heap, r, "format").unwrap_or(99);
                    return Some(Ok(Some(JavaValue::Int(f))));
                }
                "set" | "setPalette" => return Some(Ok(None)),
                "isMutable" => return Some(Ok(Some(JavaValue::Int(0)))),
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Texture2D" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" | "setImage" => {
                    if let Some(img2d) = args.first() {
                        heap.set_field(r, "image2D", *img2d);
                    }
                    return Some(Ok(None));
                }
                "getImage" => return Some(Ok(Some(heap.get_field(r, "image2D")))),
                "setFiltering" => {
                    if let Some(lf) = args.first() {
                        heap.set_field(r, "levelFilter", *lf);
                    }
                    if let Some(imf) = args.get(1) {
                        heap.set_field(r, "imageFilter", *imf);
                    }
                    return Some(Ok(None));
                }
                "getLevelFilter" => {
                    let v = Self::m3g_opt_int(heap, r, "levelFilter").unwrap_or(208);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "getImageFilter" => {
                    let v = Self::m3g_opt_int(heap, r, "imageFilter").unwrap_or(210);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "setWrapping" => {
                    if let Some(ws) = args.first() {
                        heap.set_field(r, "wrappingS", *ws);
                    }
                    if let Some(wt) = args.get(1) {
                        heap.set_field(r, "wrappingT", *wt);
                    }
                    return Some(Ok(None));
                }
                "getWrappingS" => {
                    let v = Self::m3g_opt_int(heap, r, "wrappingS").unwrap_or(241);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "getWrappingT" => {
                    let v = Self::m3g_opt_int(heap, r, "wrappingT").unwrap_or(241);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "setBlending" => {
                    if let Some(b) = args.first() {
                        heap.set_field(r, "blending", *b);
                    }
                    return Some(Ok(None));
                }
                "getBlending" => {
                    let v = Self::m3g_opt_int(heap, r, "blending").unwrap_or(227);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "setBlendColor" => {
                    if let Some(c) = args.first() {
                        heap.set_field(r, "blendColor", *c);
                    }
                    return Some(Ok(None));
                }
                "getBlendColor" => {
                    let v = heap.get_field(r, "blendColor").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Appearance"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Appearance")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Some(Ok(None));
                    }
                }
                "setTexture" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(tex) = args.get(1) {
                        if idx <= 0 {
                            heap.set_field(r, "texture0", *tex);
                        } else {
                            let key = format!("texture{}", idx);
                            heap.set_field(r, &key, *tex);
                        }
                    }
                    return Some(Ok(None));
                }
                "getTexture" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if idx <= 0 {
                        return Some(Ok(Some(heap.get_field(r, "texture0"))));
                    }
                    let key = format!("texture{}", idx);
                    return Some(Ok(Some(heap.get_field(r, &key))));
                }
                "setPolygonMode" => {
                    if let Some(pm) = args.first() {
                        heap.set_field(r, "polygonMode", *pm);
                    }
                    return Some(Ok(None));
                }
                "getPolygonMode" => return Some(Ok(Some(heap.get_field(r, "polygonMode")))),
                "setCompositingMode" => {
                    if let Some(cm) = args.first() {
                        heap.set_field(r, "compositingMode", *cm);
                    }
                    return Some(Ok(None));
                }
                "getCompositingMode" => return Some(Ok(Some(heap.get_field(r, "compositingMode")))),
                "setMaterial" => {
                    if let Some(m) = args.first() {
                        heap.set_field(r, "material", *m);
                    }
                    return Some(Ok(None));
                }
                "getMaterial" => return Some(Ok(Some(heap.get_field(r, "material")))),
                "setLayer" => {
                    if let Some(l) = args.first() {
                        heap.set_field(r, "layer", *l);
                    }
                    return Some(Ok(None));
                }
                "getLayer" => {
                    let l = heap.get_field(r, "layer").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(l))));
                }
                "setFog" => {
                    if let Some(f) = args.first() {
                        heap.set_field(r, "fog", *f);
                    }
                    return Some(Ok(None));
                }
                "getFog" => return Some(Ok(Some(heap.get_field(r, "fog")))),
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/PolygonMode" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "culling", JavaValue::Int(160)); // CULL_BACK
                    heap.set_field(r, "winding", JavaValue::Int(168)); // WINDING_CCW
                    heap.set_field(r, "shading", JavaValue::Int(165)); // SHADE_SMOOTH
                    heap.set_field(r, "perspectiveCorrection", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "setCulling" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "culling", *v);
                    }
                    return Some(Ok(None));
                }
                "getCulling" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "culling").unwrap_or(160),
                    ))));
                }
                "setWinding" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "winding", *v);
                    }
                    return Some(Ok(None));
                }
                "getWinding" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "winding").unwrap_or(168),
                    ))));
                }
                "setShading" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "shading", *v);
                    }
                    return Some(Ok(None));
                }
                "getShading" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "shading").unwrap_or(165),
                    ))));
                }
                "setTwoSidedLightingEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "twoSidedLighting", *v);
                    }
                    return Some(Ok(None));
                }
                "isTwoSidedLightingEnable" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "twoSidedLighting").as_int().unwrap_or(0),
                    ))));
                }
                "setLocalCameraLightingEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "localCameraLighting", *v);
                    }
                    return Some(Ok(None));
                }
                "isLocalCameraLightingEnable" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "localCameraLighting")
                            .as_int()
                            .unwrap_or(0),
                    ))));
                }
                "setPerspectiveCorrectionEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "perspectiveCorrection", *v);
                    }
                    return Some(Ok(None));
                }
                "isPerspectiveCorrectionEnable" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "perspectiveCorrection")
                            .as_int()
                            .unwrap_or(0),
                    ))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/CompositingMode" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "blending", JavaValue::Int(68)); // REPLACE
                    heap.set_field(r, "depthTest", JavaValue::Int(1));
                    heap.set_field(r, "depthWrite", JavaValue::Int(1));
                    heap.set_field(r, "colorWrite", JavaValue::Int(1));
                    heap.set_field(r, "alphaWrite", JavaValue::Int(1));
                    return Some(Ok(None));
                }
                "setBlending" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "blending", *v);
                    }
                    return Some(Ok(None));
                }
                "getBlending" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "blending").unwrap_or(68),
                    ))));
                }
                "setAlphaThreshold" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "alphaThreshold", *v);
                    }
                    return Some(Ok(None));
                }
                "getAlphaThreshold" => {
                    return Some(Ok(Some(JavaValue::Float(
                        heap.get_field(r, "alphaThreshold")
                            .as_float()
                            .unwrap_or(0.0),
                    ))));
                }
                "setAlphaWriteEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "alphaWrite", *v);
                    }
                    return Some(Ok(None));
                }
                "isAlphaWriteEnabled" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "alphaWrite").unwrap_or(1),
                    ))));
                }
                "isColorWriteEnabled" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "colorWrite").unwrap_or(1),
                    ))));
                }
                "isDepthWriteEnabled" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "depthWrite").unwrap_or(1),
                    ))));
                }
                "isDepthTestEnabled" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "depthTest").unwrap_or(1),
                    ))));
                }
                "isAlphaWriteEnable" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "alphaWrite").unwrap_or(1),
                    ))));
                }
                "setColorWriteEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "colorWrite", *v);
                    }
                    return Some(Ok(None));
                }
                "isColorWriteEnable" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "colorWrite").unwrap_or(1),
                    ))));
                }
                "setDepthTestEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "depthTest", *v);
                    }
                    return Some(Ok(None));
                }
                "isDepthTestEnable" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "depthTest").unwrap_or(1),
                    ))));
                }
                "setDepthWriteEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "depthWrite", *v);
                    }
                    return Some(Ok(None));
                }
                "isDepthWriteEnable" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "depthWrite").unwrap_or(1),
                    ))));
                }
                "setDepthOffset" => {
                    if let Some(f) = args.first() {
                        heap.set_field(r, "depthOffsetFactor", *f);
                    }
                    if let Some(u) = args.get(1) {
                        heap.set_field(r, "depthOffsetUnits", *u);
                    }
                    return Some(Ok(None));
                }
                "getDepthOffsetFactor" => {
                    return Some(Ok(Some(JavaValue::Float(
                        heap.get_field(r, "depthOffsetFactor")
                            .as_float()
                            .unwrap_or(0.0),
                    ))));
                }
                "getDepthOffsetUnits" => {
                    return Some(Ok(Some(JavaValue::Float(
                        heap.get_field(r, "depthOffsetUnits")
                            .as_float()
                            .unwrap_or(0.0),
                    ))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Material" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "shininess", JavaValue::Float(0.0));
                    heap.set_field(r, "vertexColorTracking", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "setColor" => {
                    let targets = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let argb = args.get(1).copied().unwrap_or(JavaValue::Int(0));
                    heap.set_field(r, &format!("color_{}", targets), argb);
                    return Some(Ok(None));
                }
                "getColor" => {
                    let target = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let val = heap.get_field(r, &format!("color_{}", target));
                    return Some(Ok(Some(JavaValue::Int(val.as_int().unwrap_or(0)))));
                }
                "setShininess" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "shininess", *v);
                    }
                    return Some(Ok(None));
                }
                "getShininess" => {
                    return Some(Ok(Some(JavaValue::Float(
                        heap.get_field(r, "shininess").as_float().unwrap_or(0.0),
                    ))));
                }
                "setVertexColorTrackingEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "vertexColorTracking", *v);
                    }
                    return Some(Ok(None));
                }
                "isVertexColorTrackingEnable" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "vertexColorTracking")
                            .as_int()
                            .unwrap_or(0),
                    ))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Light" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "mode", JavaValue::Int(128)); // DIRECTIONAL
                    heap.set_field(r, "color", JavaValue::Int(0x00FFFFFF));
                    heap.set_field(r, "intensity", JavaValue::Float(1.0));
                    return Some(Ok(None));
                }
                "setMode" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "mode", *v);
                    }
                    return Some(Ok(None));
                }
                "getMode" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "mode").unwrap_or(128),
                    ))));
                }
                "setColor" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "color", *v);
                    }
                    return Some(Ok(None));
                }
                "getColor" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "color").as_int().unwrap_or(0x00FFFFFF),
                    ))));
                }
                "setIntensity" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "intensity", *v);
                    }
                    return Some(Ok(None));
                }
                "getIntensity" => {
                    return Some(Ok(Some(JavaValue::Float(
                        Self::m3g_opt_float(heap, r, "intensity").unwrap_or(1.0),
                    ))));
                }
                "setAttenuation" => {
                    if let Some(c) = args.first() {
                        heap.set_field(r, "attenConst", *c);
                    }
                    if let Some(l) = args.get(1) {
                        heap.set_field(r, "attenLinear", *l);
                    }
                    if let Some(q) = args.get(2) {
                        heap.set_field(r, "attenQuad", *q);
                    }
                    return Some(Ok(None));
                }
                "setSpotAngle" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "spotAngle", *v);
                    }
                    return Some(Ok(None));
                }
                "getSpotAngle" => {
                    return Some(Ok(Some(JavaValue::Float(
                        Self::m3g_opt_float(heap, r, "spotAngle").unwrap_or(45.0),
                    ))));
                }
                "setSpotExponent" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "spotExponent", *v);
                    }
                    return Some(Ok(None));
                }
                "getSpotExponent" => {
                    return Some(Ok(Some(JavaValue::Float(
                        heap.get_field(r, "spotExponent").as_float().unwrap_or(0.0),
                    ))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Mesh"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Mesh")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/SkinnedMesh" | "javax/microedition/m3g/MorphingMesh"
                    ) {
                        if let Some(vb) = args.first() {
                            heap.set_field(r, "vertexBuffer", *vb);
                        }
                        if let Some(ib) = args.get(1) {
                            heap.set_field(r, "indexBuffer", *ib);
                        }
                        if let Some(ap) = args.get(2) {
                            heap.set_field(r, "appearance", *ap);
                        }
                        return Some(Ok(None));
                    }
                }
                "getVertexBuffer" => return Some(Ok(Some(heap.get_field(r, "vertexBuffer")))),
                "getIndexBuffer" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let ib_val = heap.get_field(r, "indexBuffer");
                    if let Ok(Some(ib_id)) = ib_val.as_object() {
                        if let Some(ObjectData::Array(ArrayData::Reference(vec))) = heap.get(ib_id)
                        {
                            if idx >= 0 && (idx as usize) < vec.len() {
                                return Some(Ok(Some(JavaValue::Object(vec[idx as usize]))));
                            }
                            return Some(Ok(Some(JavaValue::NULL)));
                        }
                    }
                    return Some(Ok(Some(if idx == 0 { ib_val } else { JavaValue::NULL })));
                }
                "getAppearance" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let ap_val = heap.get_field(r, "appearance");
                    if let Ok(Some(ap_id)) = ap_val.as_object() {
                        if let Some(ObjectData::Array(ArrayData::Reference(vec))) = heap.get(ap_id)
                        {
                            if idx >= 0 && (idx as usize) < vec.len() {
                                return Some(Ok(Some(JavaValue::Object(vec[idx as usize]))));
                            }
                            return Some(Ok(Some(JavaValue::NULL)));
                        }
                    }
                    return Some(Ok(Some(if idx == 0 { ap_val } else { JavaValue::NULL })));
                }
                "setAppearance" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(ap) = args.get(1) {
                        let ap_opt = ap.as_object().ok().flatten();
                        let cur_field = heap.get_field(r, "appearance");
                        if let Ok(Some(arr_id)) = cur_field.as_object() {
                            if let Some(ObjectData::Array(ArrayData::Reference(ref mut vec))) =
                                heap.get_mut(arr_id)
                            {
                                if idx >= 0 && (idx as usize) < vec.len() {
                                    vec[idx as usize] = ap_opt;
                                }
                                return Some(Ok(None));
                            }
                        }
                        if idx <= 0 {
                            heap.set_field(r, "appearance", *ap);
                        }
                    }
                    return Some(Ok(None));
                }
                "getSubmeshCount" => {
                    let count = heap
                        .get_field(r, "indexBuffer")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|ib_id| match heap.get(ib_id) {
                            Some(ObjectData::Array(ArrayData::Reference(vec))) => {
                                Some(vec.len() as i32)
                            }
                            _ => None,
                        })
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(count))));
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
                        let pos_data: Vec<f32> = heap
                            .get_field(pos_id, "data")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|did| match heap.get(did) {
                                Some(ObjectData::Array(ArrayData::Float(f))) => Some(f.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();

                        let tex_id = heap
                            .get_field(vb_id, "texCoords")
                            .as_object()
                            .ok()
                            .flatten();
                        let tex_scale =
                            Self::m3g_opt_float(heap, vb_id, "texScale").unwrap_or(1.0);
                        let tex_bu = heap.get_field(vb_id, "texBiasU").as_float().unwrap_or(0.0);
                        let tex_bv = heap.get_field(vb_id, "texBiasV").as_float().unwrap_or(0.0);
                        let (tex_comps, tex_data): (usize, Vec<f32>) = tex_id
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
                                            Some(f.clone())
                                        }
                                        _ => None,
                                    })
                                    .unwrap_or_default();
                                (c, d)
                            })
                            .unwrap_or((2, Vec::new()));

                        let def_argb =
                            Self::m3g_opt_int(heap, vb_id, "defaultColor").unwrap_or(-1) as u32;
                        let da = ((def_argb >> 24) & 0xFF) as u8;
                        let dr = ((def_argb >> 16) & 0xFF) as u8;
                        let dg = ((def_argb >> 8) & 0xFF) as u8;
                        let db = (def_argb & 0xFF) as u8;
                        let def_rgba = make_rgba(dr, dg, db, if da == 0 { 255 } else { da });

                        let col_id = heap.get_field(vb_id, "colors").as_object().ok().flatten();
                        let (col_comps, col_data): (usize, Vec<f32>) = col_id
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
                                            Some(f.clone())
                                        }
                                        _ => None,
                                    })
                                    .unwrap_or_default();
                                (c, d)
                            })
                            .unwrap_or((0, Vec::new()));

                        let t2d_opt = ap_id
                            .and_then(|aid| heap.get_field(aid, "texture0").as_object().ok().flatten());
                        let tex_img: Option<Image> = t2d_opt
                            .and_then(|t2d| heap.get_field(t2d, "image2D").as_object().ok().flatten())
                            .and_then(|i2d| heap.get_field(i2d, "image").as_object().ok().flatten())
                            .and_then(|imid| context.images.get(&imid).cloned());
                        let (wrap_s, wrap_t, tex_mat, tex_blending) = t2d_opt
                            .map(|t2d| {
                                let ws = Self::m3g_opt_int(heap, t2d, "wrappingS").unwrap_or(241);
                                let wt = Self::m3g_opt_int(heap, t2d, "wrappingT").unwrap_or(241);
                                let tm = context.m3g_transforms.get(&t2d).copied();
                                let tb = Self::m3g_opt_int(heap, t2d, "blending").unwrap_or(227);
                                (ws, wt, tm, tb)
                            })
                            .unwrap_or((241, 241, None, 227));

                        let mut vertices = Vec::with_capacity(v_count);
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

                        let strip_lengths: Vec<i32> = heap
                            .get_field(ib_id, "stripLengths")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|sid| match heap.get(sid) {
                                Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        let explicit_indices: Option<Vec<i32>> = heap
                            .get_field(ib_id, "indices")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|iid| match heap.get(iid) {
                                Some(ObjectData::Array(ArrayData::Int(v))) => Some(v.clone()),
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

                        let mvp = context
                            .renderer_3d
                            .camera_proj
                            .mul(&context.renderer_3d.camera_view)
                            .mul(&model_mat);

                        let mut renderer = context.renderer_3d.clone();
                        with_graphics_target_mut(context, target, |buf| {
                            for len in strip_lengths {
                                let len = len.max(0) as usize;
                                if len >= 3 {
                                    for j in 0..(len - 2) {
                                        let (i0, i1, i2) = if let Some(ref inds) = explicit_indices {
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
                                                tex_img.as_ref(),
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
                        });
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
                                    let mut renderer = context.renderer_3d.clone();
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



        if cls == "javax/microedition/m3g/Node"
            || cls == "javax/microedition/m3g/Transformable"
            || cls == "javax/microedition/m3g/Object3D"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Node")
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Transformable")
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Object3D")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls.as_str(),
                        "javax/microedition/m3g/MorphingMesh"
                            | "javax/microedition/m3g/SkinnedMesh"
                            | "javax/microedition/m3g/AnimationController"
                            | "javax/microedition/m3g/AnimationTrack"
                    ) {
                        return Some(Ok(None));
                    }
                }
                "getParent" => {
                    if let Some(rec) = receiver {
                        for (&parent, children) in &context.m3g_children {
                            if children.contains(&rec) {
                                return Some(Ok(Some(JavaValue::Object(Some(parent)))));
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "setRenderingEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "renderingEnable", *v);
                    }
                    return Some(Ok(None));
                }
                "isRenderingEnable" | "isRenderingEnabled" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "renderingEnable").unwrap_or(1),
                    ))));
                }
                "setPickingEnable" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "pickingEnable", *v);
                    }
                    return Some(Ok(None));
                }
                "isPickingEnable" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "pickingEnable").unwrap_or(1),
                    ))));
                }
                "setScope" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "scope", *v);
                    }
                    return Some(Ok(None));
                }
                "getScope" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "scope").unwrap_or(-1),
                    ))));
                }
                "setAlphaFactor" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "alphaFactor", *v);
                    }
                    return Some(Ok(None));
                }
                "getAlphaFactor" => {
                    return Some(Ok(Some(JavaValue::Float(
                        Self::m3g_opt_float(heap, r, "alphaFactor").unwrap_or(1.0),
                    ))));
                }
                "setTranslation" => {
                    let tx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ty = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let tz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let entry = context.m3g_transforms.entry(r).or_default();
                    entry.m[3] = tx;
                    entry.m[7] = ty;
                    entry.m[11] = tz;
                    return Some(Ok(None));
                }
                "translate" => {
                    let tx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ty = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let tz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_translate(tx, ty, tz);
                    return Some(Ok(None));
                }
                "getTranslation" => {
                    let mat = context.m3g_transforms.get(&r).copied().unwrap_or_default();
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            if f.len() >= 3 {
                                f[0] = mat.m[3];
                                f[1] = mat.m[7];
                                f[2] = mat.m[11];
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "setScale" => {
                    let sx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sy = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let entry = context.m3g_transforms.entry(r).or_default();
                    let tx = entry.m[3];
                    let ty = entry.m[7];
                    let tz = entry.m[11];
                    *entry = crate::m3d::Mat4::identity();
                    entry.post_translate(tx, ty, tz);
                    entry.post_scale(sx, sy, sz);
                    return Some(Ok(None));
                }
                "getScale" => {
                    let mat = context.m3g_transforms.get(&r).copied().unwrap_or_default();
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            if f.len() >= 3 {
                                f[0] = (mat.m[0] * mat.m[0] + mat.m[4] * mat.m[4] + mat.m[8] * mat.m[8]).sqrt();
                                f[1] = (mat.m[1] * mat.m[1] + mat.m[5] * mat.m[5] + mat.m[9] * mat.m[9]).sqrt();
                                f[2] = (mat.m[2] * mat.m[2] + mat.m[6] * mat.m[6] + mat.m[10] * mat.m[10]).sqrt();
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "scale" => {
                    let sx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sy = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_scale(sx, sy, sz);
                    return Some(Ok(None));
                }
                "setOrientation" => {
                    let ang = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ax = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ay = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let az = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let entry = context.m3g_transforms.entry(r).or_default();
                    let tx = entry.m[3];
                    let ty = entry.m[7];
                    let tz = entry.m[11];
                    *entry = crate::m3d::Mat4::identity();
                    entry.post_translate(tx, ty, tz);
                    entry.post_rotate(ang, ax, ay, az);
                    return Some(Ok(None));
                }
                "postRotate" | "preRotate" => {
                    let ang = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ax = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ay = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let az = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    context
                        .m3g_transforms
                        .entry(r)
                        .or_default()
                        .post_rotate(ang, ax, ay, az);
                    return Some(Ok(None));
                }
                "setTransform" => {
                    if let Some(tid) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let mat = context.m3g_transforms.get(&tid).copied().unwrap_or_default();
                        context.m3g_transforms.insert(r, mat);
                    }
                    return Some(Ok(None));
                }
                "getTransform" | "getCompositeTransform" => {
                    let mat = context.m3g_transforms.get(&r).copied().unwrap_or_default();
                    if let Some(tid) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        context.m3g_transforms.insert(tid, mat);
                    }
                    return Some(Ok(None));
                }
                "getTransformTo" => {
                    let dst_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let Some(tid) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                        let mat = if let Some(dst) = dst_opt {
                            if dst == r {
                                crate::m3d::Mat4::identity()
                            } else if let Some(rel) = Self::m3g_find_world_transform(dst, r, context)
                            {
                                rel
                            } else if let Some(mut inv_rel) =
                                Self::m3g_find_world_transform(r, dst, context)
                            {
                                inv_rel.invert();
                                inv_rel
                            } else {
                                context.m3g_transforms.get(&r).copied().unwrap_or_default()
                            }
                        } else {
                            context.m3g_transforms.get(&r).copied().unwrap_or_default()
                        };
                        context.m3g_transforms.insert(tid, mat);
                    }
                    return Some(Ok(Some(JavaValue::Int(1))));
                }
                "setUserID" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "userID", *v);
                    }
                    return Some(Ok(None));
                }
                "getUserID" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "userID").as_int().unwrap_or(0),
                    ))));
                }
                "setUserObject" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "userObject", *v);
                    }
                    return Some(Ok(None));
                }
                "getUserObject" => return Some(Ok(Some(heap.get_field(r, "userObject")))),
                "animate" => {
                    let wt = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let next = Self::m3g_animate_object(r, wt, heap, context);
                    return Some(Ok(Some(JavaValue::Int(next))));
                }
                "find" => {
                    let target_uid = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(start_id) = receiver {
                        let mut visited = std::collections::HashSet::new();
                        let mut queue = std::collections::VecDeque::new();
                        queue.push_back(start_id);
                        while let Some(curr) = queue.pop_front() {
                            if !visited.insert(curr) {
                                continue;
                            }
                            if heap.get_field(curr, "userID").as_int() == Ok(target_uid) {
                                return Some(Ok(Some(JavaValue::Object(Some(curr)))));
                            }
                            if let Ok(Some(refs_id)) =
                                heap.get_field(curr, "__m3g_refs").as_object()
                            {
                                if let Some(ObjectData::Array(ArrayData::Reference(elems))) =
                                    heap.get(refs_id)
                                {
                                    for c in elems.iter().flatten().copied() {
                                        queue.push_back(c);
                                    }
                                }
                            }
                            for next in Self::collect_m3g_direct_refs(heap, context, curr) {
                                queue.push_back(next);
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "setAlignment" | "align" => {
                    return Some(Ok(None));
                }
                "addAnimationTrack" => {
                    if let Some(tr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let mut tracks: Vec<Option<ObjectId>> = heap
                            .get_field(r, "animationTracks")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|aid| match heap.get(aid) {
                                Some(ObjectData::Array(ArrayData::Reference(v))) => Some(v.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        if !tracks.contains(&Some(tr_id)) {
                            tracks.push(Some(tr_id));
                        }
                        let arr = heap.alloc_array_typed(
                            ArrayData::Reference(tracks),
                            "[Ljavax/microedition/m3g/AnimationTrack;".to_string(),
                        );
                        heap.set_field(r, "animationTracks", JavaValue::Object(Some(arr)));
                    }
                    return Some(Ok(None));
                }
                "removeAnimationTrack" => {
                    if let Some(tr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(aid) = heap
                            .get_field(r, "animationTracks")
                            .as_object()
                            .ok()
                            .flatten()
                        {
                            if let Some(ObjectData::Array(ArrayData::Reference(ref mut v))) =
                                heap.get_mut(aid)
                            {
                                v.retain(|e| *e != Some(tr_id));
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "getAnimationTrack" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let res = heap
                        .get_field(r, "animationTracks")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|aid| match heap.get(aid) {
                            Some(ObjectData::Array(ArrayData::Reference(v))) if idx >= 0 => {
                                v.get(idx as usize).copied().flatten()
                            }
                            _ => None,
                        });
                    return Some(Ok(Some(JavaValue::Object(res))));
                }
                "getAnimationTrackCount" => {
                    let cnt = heap
                        .get_field(r, "animationTracks")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|aid| match heap.get(aid) {
                            Some(ObjectData::Array(ArrayData::Reference(v))) => Some(v.len() as i32),
                            _ => None,
                        })
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(cnt))));
                }
                "getOrientation" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            if f.len() >= 4 {
                                f[0] = 0.0;
                                f[1] = 0.0;
                                f[2] = 0.0;
                                f[3] = 1.0;
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "getReferences" => {
                    let refs = Self::collect_m3g_direct_refs(heap, context, r);
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Reference(arr))) =
                            heap.get_mut(arr_id)
                        {
                            for (i, &oid) in refs.iter().enumerate().take(arr.len()) {
                                arr[i] = Some(oid);
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(refs.len() as i32))));
                }
                "duplicate" => {
                    let (dup_cls, orig_fields) =
                        if let Some(ObjectData::Instance(inst)) = heap.get(r) {
                            (inst.class_name.clone(), Some(inst.fields.clone()))
                        } else {
                            (cls.clone(), None)
                        };
                    let dup_id = heap.alloc_instance(&dup_cls);
                    if let Some(fields) = orig_fields {
                        if let Some(ObjectData::Instance(dup_inst)) = heap.get_mut(dup_id) {
                            dup_inst.fields = fields;
                        }
                    }
                    if let Some(mat) = context.m3g_transforms.get(&r).copied() {
                        context.m3g_transforms.insert(dup_id, mat);
                    }
                    if let Some(children) = context.m3g_children.get(&r).cloned() {
                        context.m3g_children.insert(dup_id, children);
                    }
                    return Some(Ok(Some(JavaValue::Object(Some(dup_id)))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Fog"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/Fog")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "mode", JavaValue::Int(81)); // LINEAR
                    heap.set_field(r, "near", JavaValue::Float(0.0));
                    heap.set_field(r, "far", JavaValue::Float(1.0));
                    heap.set_field(r, "density", JavaValue::Float(1.0));
                    heap.set_field(r, "color", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "setColor" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "color", *v);
                    }
                    return Some(Ok(None));
                }
                "getColor" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "color").as_int().unwrap_or(0),
                    ))));
                }
                "setMode" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "mode", *v);
                    }
                    return Some(Ok(None));
                }
                "getMode" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "mode").unwrap_or(81),
                    ))));
                }
                "setDensity" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "density", *v);
                    }
                    return Some(Ok(None));
                }
                "getDensity" => {
                    return Some(Ok(Some(JavaValue::Float(
                        Self::m3g_opt_float(heap, r, "density").unwrap_or(1.0),
                    ))));
                }
                "setLinear" => {
                    if let Some(n) = args.first() {
                        heap.set_field(r, "near", *n);
                    }
                    if let Some(f) = args.get(1) {
                        heap.set_field(r, "far", *f);
                    }
                    return Some(Ok(None));
                }
                "getNearDistance" => {
                    return Some(Ok(Some(JavaValue::Float(
                        heap.get_field(r, "near").as_float().unwrap_or(0.0),
                    ))));
                }
                "getFarDistance" => {
                    return Some(Ok(Some(JavaValue::Float(
                        Self::m3g_opt_float(heap, r, "far").unwrap_or(1.0),
                    ))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/MorphingMesh"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/MorphingMesh")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "vertexBuffer", *v);
                    }
                    if let Some(v) = args.get(1) {
                        heap.set_field(r, "targets", *v);
                    }
                    if let Some(v) = args.get(2) {
                        heap.set_field(r, "indexBuffer", *v);
                    }
                    if let Some(v) = args.get(3) {
                        heap.set_field(r, "appearance", *v);
                    }
                    return Some(Ok(None));
                }
                "getMorphTargetCount" => {
                    let count = heap
                        .get_field(r, "targets")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_array())
                        .map(|a| a.len() as i32)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(count))));
                }
                "getMorphTarget" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let target = heap
                        .get_field(r, "targets")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get(id))
                        .and_then(|o| match o {
                            ObjectData::Array(ArrayData::Reference(v)) => v.get(idx).copied().flatten(),
                            _ => None,
                        });
                    return Some(Ok(Some(JavaValue::Object(target))));
                }
                "setWeights" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "weights", *v);
                    }
                    return Some(Ok(None));
                }
                "getWeights" => {
                    let dst_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let src_vals = heap
                        .get_field(r, "weights")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get(id))
                        .and_then(|o| match o {
                            ObjectData::Array(ArrayData::Float(v)) => Some(v.clone()),
                            _ => None,
                        });
                    if let (Some(did), Some(src)) = (dst_id, src_vals) {
                        if let Some(ObjectData::Array(ArrayData::Float(dst))) = heap.get_mut(did) {
                            let n = dst.len().min(src.len());
                            dst[..n].copy_from_slice(&src[..n]);
                        }
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/SkinnedMesh"
            || class_loader.is_instance_of(&cls, "javax/microedition/m3g/SkinnedMesh")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "vertexBuffer", *v);
                    }
                    if let Some(v) = args.get(1) {
                        heap.set_field(r, "indexBuffer", *v);
                    }
                    if let Some(v) = args.get(2) {
                        heap.set_field(r, "appearance", *v);
                    }
                    if let Some(v) = args.get(3) {
                        heap.set_field(r, "skeleton", *v);
                    }
                    return Some(Ok(None));
                }
                "getSkeleton" => {
                    return Some(Ok(Some(heap.get_field(r, "skeleton"))));
                }
                "addTransform" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "lastBone", *v);
                    }
                    return Some(Ok(None));
                }
                "getBoneVertices" => {
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "getBoneTransform" => {
                    if let Some(tid) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                        context.m3g_transforms.entry(tid).or_insert_with(crate::m3d::Mat4::identity);
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/AnimationController" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    heap.set_field(r, "weight", JavaValue::Float(1.0));
                    heap.set_field(r, "speed", JavaValue::Float(1.0));
                    heap.set_field(r, "refSeqTime", JavaValue::Float(0.0));
                    heap.set_field(r, "refWorldTime", JavaValue::Int(0));
                    heap.set_field(r, "activeStart", JavaValue::Int(0));
                    heap.set_field(r, "activeEnd", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "setActiveInterval" => {
                    let start = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let end = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(r, "activeStart", JavaValue::Int(start));
                    heap.set_field(r, "activeEnd", JavaValue::Int(end));
                    return Some(Ok(None));
                }
                "getActiveIntervalStart" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "activeStart").as_int().unwrap_or(0),
                    ))));
                }
                "getActiveIntervalEnd" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "activeEnd").as_int().unwrap_or(0),
                    ))));
                }
                "setWeight" => {
                    let w = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    heap.set_field(r, "weight", JavaValue::Float(w));
                    return Some(Ok(None));
                }
                "getWeight" => {
                    return Some(Ok(Some(JavaValue::Float(
                        Self::m3g_opt_float(heap, r, "weight").unwrap_or(1.0),
                    ))));
                }
                "setSpeed" => {
                    let speed = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let world_time = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let cur_speed = Self::m3g_opt_float(heap, r, "speed").unwrap_or(1.0);
                    let ref_seq = heap.get_field(r, "refSeqTime").as_float().unwrap_or(0.0);
                    let ref_world = heap.get_field(r, "refWorldTime").as_int().unwrap_or(0);
                    let new_seq = ref_seq + cur_speed * ((world_time - ref_world) as f32);
                    heap.set_field(r, "refSeqTime", JavaValue::Float(new_seq));
                    heap.set_field(r, "refWorldTime", JavaValue::Int(world_time));
                    heap.set_field(r, "speed", JavaValue::Float(speed));
                    return Some(Ok(None));
                }
                "getSpeed" => {
                    return Some(Ok(Some(JavaValue::Float(
                        Self::m3g_opt_float(heap, r, "speed").unwrap_or(1.0),
                    ))));
                }
                "setPosition" => {
                    let seq_time = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let world_time = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(r, "refSeqTime", JavaValue::Float(seq_time));
                    heap.set_field(r, "refWorldTime", JavaValue::Int(world_time));
                    return Some(Ok(None));
                }
                "getPosition" => {
                    let world_time = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let speed = Self::m3g_opt_float(heap, r, "speed").unwrap_or(1.0);
                    let ref_seq = heap.get_field(r, "refSeqTime").as_float().unwrap_or(0.0);
                    let ref_world = heap.get_field(r, "refWorldTime").as_int().unwrap_or(0);
                    let pos = ref_seq + speed * ((world_time - ref_world) as f32);
                    return Some(Ok(Some(JavaValue::Float(pos))));
                }
                "getRefWorldTime" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "refWorldTime").as_int().unwrap_or(0),
                    ))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/AnimationTrack" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "sequence", *v);
                    }
                    if let Some(v) = args.get(1) {
                        heap.set_field(r, "property", *v);
                    }
                    return Some(Ok(None));
                }
                "setController" => {
                    if let Some(v) = args.first() {
                        heap.set_field(r, "controller", *v);
                    }
                    return Some(Ok(None));
                }
                "getController" => {
                    return Some(Ok(Some(heap.get_field(r, "controller"))));
                }
                "getKeyframeSequence" => {
                    return Some(Ok(Some(heap.get_field(r, "sequence"))));
                }
                "getTargetProperty" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "property").as_int().unwrap_or(0),
                    ))));
                }
                _ => {}
            }
        }


        None
    }
}
