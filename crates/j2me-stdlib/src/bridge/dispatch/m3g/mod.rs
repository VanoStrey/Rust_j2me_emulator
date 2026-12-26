//! JSR-184 Mobile 3D Graphics (M3G 1.1) classes

mod loader;
mod loader_link;
mod material_texture;
mod node_transform;
mod render_pipeline;
mod scene_graph;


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
    pub(super) fn m3g_opt_int(heap: &Heap, id: ObjectId, key: &str) -> Option<i32> {
        match heap.get(id) {
            Some(ObjectData::Instance(inst)) => inst.fields.get(key).and_then(|v| v.as_int().ok()),
            _ => None,
        }
    }

    #[inline]
    pub(super) fn m3g_opt_float(heap: &Heap, id: ObjectId, key: &str) -> Option<f32> {
        match heap.get(id) {
            Some(ObjectData::Instance(inst)) => {
                inst.fields.get(key).and_then(|v| v.as_float().ok())
            }
            _ => None,
        }
    }

    /// Applies JSR-184 `Background` clear (depth clear, solid color clear, and optional `Image2D` blit).
    pub(super) fn m3g_apply_background(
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
            let vp = context.renderer_3d.viewport_rect();
            let fb_w = context.renderer_3d.width;
            let fb_h = context.renderer_3d.height;
            with_graphics_target_mut(context, target, |buf| {
                if let Some(rgba) = clear_color_rgba {
                    crate::m3d::SoftwareRenderer3D::clear_color_in_viewport(
                        vp, buf, fb_w, fb_h, rgba,
                    );
                }
                if let Some((ref img, cx, cy, cw, ch, mx, my)) = bg_img_info {
                    crate::m3d::SoftwareRenderer3D::blit_background_image_in_viewport(
                        vp, buf, fb_w, fb_h, img, cx, cy, cw, ch, mx, my,
                    );
                }
            });
        }
    }

    /// Finds the accumulated model transform from `root` down to `target` in `m3g_children`.
    pub(super) fn m3g_find_world_transform(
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
    pub(super) fn m3g_animate_object(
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
                let ks_id = match heap
                    .get_field(tr_id, "keyframeSequence")
                    .as_object()
                    .ok()
                    .flatten()
                    .or_else(|| heap.get_field(tr_id, "sequence").as_object().ok().flatten())
                {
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
                let interp_mode = Self::m3g_opt_int(heap, ks_id, "interpolation").unwrap_or(176); // 176=LINEAR, 180=STEP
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
                let eff_alpha = if interp_mode == 180 { 0.0 } else { alpha };
                for (ci, dst) in sampled.iter_mut().take(n).enumerate() {
                    let v0 = values[k0 * comp_count + ci];
                    let v1 = values[k1 * comp_count + ci];
                    *dst = v0 + (v1 - v0) * eff_alpha;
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
                let comp = context.m3g_transform_components.entry(node_id).or_default();
                if let Some(tx) = anim_tx {
                    comp.translation = tx;
                }
                if let Some(quat) = anim_quat {
                    comp.orientation = quat;
                }
                if let Some(scale) = anim_scale {
                    comp.scale = scale;
                }
                let m = comp.composite_mat4();
                context.m3g_transforms.insert(node_id, m);
            }
        }
        0
    }

    #[allow(clippy::too_many_arguments, clippy::ptr_arg, clippy::needless_borrow, clippy::collapsible_match, unused_variables)]
    pub(in crate::bridge) fn dispatch_m3g(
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
        // 27. M3G (JSR 184) & Mascot Capsule Micro3D Engine Stubs
        if let Some(res) =
            Self::dispatch_m3g_loader(cls, method_name, args, heap, class_loader, context)
        {
            return Some(res);
        }
        if let Some(res) = Self::dispatch_m3g_scene_graph(
            cls,
            method_name,
            descriptor,
            receiver,
            args,
            heap,
            class_loader,
            context,
        ) {
            return Some(res);
        }
        if let Some(res) = Self::dispatch_m3g_material_texture(
            cls,
            method_name,
            descriptor,
            receiver,
            args,
            heap,
            class_loader,
            context,
        ) {
            return Some(res);
        }
        if let Some(res) = Self::dispatch_m3g_graphics3d(
            cls,
            method_name,
            descriptor,
            receiver,
            args,
            heap,
            class_loader,
            context,
        ) {
            return Some(res);
        }
        if let Some(res) = Self::dispatch_m3g_node_mesh(
            cls,
            method_name,
            descriptor,
            receiver,
            args,
            heap,
            class_loader,
            context,
        ) {
            return Some(res);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn call(
        cls: &str,
        method: &str,
        desc: &str,
        rec: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        cl: &mut ClassLoader,
        sched: &mut Scheduler,
        ctx: &mut VmContext,
    ) -> Option<JavaValue> {
        NativeBridge::dispatch_m3g(cls, cls, method, desc, rec, args, heap, cl, sched, ctx, 0)
            .expect("handled by dispatch_m3g")
            .expect("no guest exception")
    }

    #[test]
    fn transform_components_preserve_trs_and_distinguish_pre_vs_post_rotate() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut sched = Scheduler::new(1000);
        let mut ctx = VmContext::new(128, 128, 44100);

        let n1 = heap.alloc_instance("javax/microedition/m3g/Group");
        call("javax/microedition/m3g/Group", "setTranslation", "(FFF)V", Some(n1), &[JavaValue::Float(10.0), JavaValue::Float(20.0), JavaValue::Float(30.0)], &mut heap, &mut cl, &mut sched, &mut ctx);
        call("javax/microedition/m3g/Group", "setOrientation", "(FFFF)V", Some(n1), &[JavaValue::Float(90.0), JavaValue::Float(1.0), JavaValue::Float(0.0), JavaValue::Float(0.0)], &mut heap, &mut cl, &mut sched, &mut ctx);
        call("javax/microedition/m3g/Group", "setScale", "(FFF)V", Some(n1), &[JavaValue::Float(2.0), JavaValue::Float(3.0), JavaValue::Float(4.0)], &mut heap, &mut cl, &mut sched, &mut ctx);

        // Verify orientation was NOT wiped by setScale
        let ori_arr = heap.alloc_array(ArrayData::Float(vec![0.0; 4]));
        call("javax/microedition/m3g/Group", "getOrientation", "([F)V", Some(n1), &[JavaValue::Object(Some(ori_arr))], &mut heap, &mut cl, &mut sched, &mut ctx);
        if let Some(ObjectData::Array(ArrayData::Float(v))) = heap.get(ori_arr) {
            assert!((v[0] - 90.0).abs() < 1e-3, "expected 90 deg, got {}", v[0]);
            assert!((v[1] - 1.0).abs() < 1e-3);
        } else {
            panic!("expected float[]");
        }

        // Duplicate must carry independent components
        let dup = call("javax/microedition/m3g/Group", "duplicate", "()Ljavax/microedition/m3g/Object3D;", Some(n1), &[], &mut heap, &mut cl, &mut sched, &mut ctx)
            .expect("dup")
            .as_object()
            .expect("obj")
            .expect("non-null");
        assert!(ctx.m3g_transform_components.contains_key(&dup));

        // Compare postRotate vs preRotate starting from Rx(90)
        let a = heap.alloc_instance("javax/microedition/m3g/Group");
        let b = heap.alloc_instance("javax/microedition/m3g/Group");
        call("javax/microedition/m3g/Group", "setOrientation", "(FFFF)V", Some(a), &[JavaValue::Float(90.0), JavaValue::Float(1.0), JavaValue::Float(0.0), JavaValue::Float(0.0)], &mut heap, &mut cl, &mut sched, &mut ctx);
        call("javax/microedition/m3g/Group", "postRotate", "(FFFF)V", Some(a), &[JavaValue::Float(90.0), JavaValue::Float(0.0), JavaValue::Float(1.0), JavaValue::Float(0.0)], &mut heap, &mut cl, &mut sched, &mut ctx);

        call("javax/microedition/m3g/Group", "setOrientation", "(FFFF)V", Some(b), &[JavaValue::Float(90.0), JavaValue::Float(1.0), JavaValue::Float(0.0), JavaValue::Float(0.0)], &mut heap, &mut cl, &mut sched, &mut ctx);
        call("javax/microedition/m3g/Group", "preRotate", "(FFFF)V", Some(b), &[JavaValue::Float(90.0), JavaValue::Float(0.0), JavaValue::Float(1.0), JavaValue::Float(0.0)], &mut heap, &mut cl, &mut sched, &mut ctx);

        let va = ctx.m3g_transforms[&a].transform_vec4([1.0, 0.0, 0.0, 1.0]);
        let vb = ctx.m3g_transforms[&b].transform_vec4([1.0, 0.0, 0.0, 1.0]);
        assert!((va[1] - 1.0).abs() < 1e-4, "postRotate expected (0,1,0), got {va:?}");
        assert!((vb[2] + 1.0).abs() < 1e-4, "preRotate expected (0,0,-1), got {vb:?}");
    }

    #[test]
    fn keyframe_sequence_set_keyframe_animates_via_animation_track_preserving_scale() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut sched = Scheduler::new(1000);
        let mut ctx = VmContext::new(128, 128, 44100);

        let ks = heap.alloc_instance("javax/microedition/m3g/KeyframeSequence");
        call("javax/microedition/m3g/KeyframeSequence", "<init>", "(III)V", Some(ks), &[JavaValue::Int(2), JavaValue::Int(3), JavaValue::Int(176)], &mut heap, &mut cl, &mut sched, &mut ctx);
        let kf0 = heap.alloc_array(ArrayData::Float(vec![0.0, 0.0, 0.0]));
        let kf1 = heap.alloc_array(ArrayData::Float(vec![10.0, 20.0, 30.0]));
        call("javax/microedition/m3g/KeyframeSequence", "setKeyframe", "(II[F)V", Some(ks), &[JavaValue::Int(0), JavaValue::Int(0), JavaValue::Object(Some(kf0))], &mut heap, &mut cl, &mut sched, &mut ctx);
        call("javax/microedition/m3g/KeyframeSequence", "setKeyframe", "(II[F)V", Some(ks), &[JavaValue::Int(1), JavaValue::Int(1000), JavaValue::Object(Some(kf1))], &mut heap, &mut cl, &mut sched, &mut ctx);
        call("javax/microedition/m3g/KeyframeSequence", "setDuration", "(I)V", Some(ks), &[JavaValue::Int(1000)], &mut heap, &mut cl, &mut sched, &mut ctx);

        let track = heap.alloc_instance("javax/microedition/m3g/AnimationTrack");
        call("javax/microedition/m3g/AnimationTrack", "<init>", "(Ljavax/microedition/m3g/KeyframeSequence;I)V", Some(track), &[JavaValue::Object(Some(ks)), JavaValue::Int(274)], &mut heap, &mut cl, &mut sched, &mut ctx);
        let got_ks = call("javax/microedition/m3g/AnimationTrack", "getKeyframeSequence", "()Ljavax/microedition/m3g/KeyframeSequence;", Some(track), &[], &mut heap, &mut cl, &mut sched, &mut ctx);
        assert_eq!(got_ks, Some(JavaValue::Object(Some(ks))));

        let node = heap.alloc_instance("javax/microedition/m3g/Group");
        call("javax/microedition/m3g/Group", "setScale", "(FFF)V", Some(node), &[JavaValue::Float(2.0), JavaValue::Float(2.0), JavaValue::Float(2.0)], &mut heap, &mut cl, &mut sched, &mut ctx);
        call("javax/microedition/m3g/Group", "addAnimationTrack", "(Ljavax/microedition/m3g/AnimationTrack;)V", Some(node), &[JavaValue::Object(Some(track))], &mut heap, &mut cl, &mut sched, &mut ctx);
        call("javax/microedition/m3g/Group", "animate", "(I)I", Some(node), &[JavaValue::Int(500)], &mut heap, &mut cl, &mut sched, &mut ctx);

        let mat = ctx.m3g_transforms[&node];
        assert!((mat.m[3] - 5.0).abs() < 1e-3);
        assert!((mat.m[7] - 10.0).abs() < 1e-3);
        assert!((mat.m[11] - 15.0).abs() < 1e-3);
        assert!((mat.m[0] - 2.0).abs() < 1e-3, "animate TRANSLATION must preserve scale");
    }
}
