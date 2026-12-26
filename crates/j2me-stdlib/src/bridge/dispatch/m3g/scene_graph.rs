//! JSR-184 M3G scene-graph classes: Background, Sprite3D, RayIntersection, KeyframeSequence,
//! Group, World, Transform, Camera, Fog, AnimationController, AnimationTrack.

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
    pub(super) fn dispatch_m3g_scene_graph(
        cls: &str,
        method_name: &str,
        _descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        context: &mut VmContext,
    ) -> Option<Result<Option<JavaValue>, String>> {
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
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/Sprite3D")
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
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/KeyframeSequence")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let num_kf = args
                        .first()
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(1)
                        .clamp(0, 65_536) as usize;
                    let num_comp = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(3)
                        .clamp(1, 16) as usize;
                    let interp = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(176);
                    heap.set_field(r, "keyframeCount", JavaValue::Int(num_kf as i32));
                    heap.set_field(r, "componentCount", JavaValue::Int(num_comp as i32));
                    heap.set_field(r, "interpolation", JavaValue::Int(interp));
                    heap.set_field(r, "repeatMode", JavaValue::Int(192));
                    heap.set_field(r, "duration", JavaValue::Int(0));
                    heap.set_field(r, "validRangeFirst", JavaValue::Int(0));
                    heap.set_field(
                        r,
                        "validRangeLast",
                        JavaValue::Int(num_kf.saturating_sub(1) as i32),
                    );
                    let t_arr = heap.alloc_array(ArrayData::Int(vec![0; num_kf]));
                    let v_arr = heap.alloc_array(ArrayData::Float(vec![
                        0.0;
                        num_kf.saturating_mul(num_comp)
                    ]));
                    heap.set_field(r, "times", JavaValue::Object(Some(t_arr)));
                    heap.set_field(r, "values", JavaValue::Object(Some(v_arr)));
                    return Some(Ok(None));
                }
                "setKeyframe" => {
                    let idx_i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(-1);
                    let time = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let val_arr_id = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    if idx_i < 0 {
                        return Some(Ok(None));
                    }
                    let idx = idx_i as usize;
                    let src_vals: Vec<f32> = val_arr_id
                        .and_then(|vid| match heap.get(vid) {
                            Some(ObjectData::Array(ArrayData::Float(v))) => Some(v.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    let comp_count = Self::m3g_opt_int(heap, r, "componentCount")
                        .unwrap_or_else(|| src_vals.len().clamp(1, 16) as i32)
                        .clamp(1, 16) as usize;

                    // Ensure `times` array exists (supports instances allocated without `<init>`)
                    let times_id = match heap.get_field(r, "times").as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let cap = Self::m3g_opt_int(heap, r, "keyframeCount")
                                .unwrap_or(0)
                                .max(idx_i.saturating_add(1))
                                .clamp(0, 65_536) as usize;
                            let tid = heap.alloc_array(ArrayData::Int(vec![0; cap]));
                            heap.set_field(r, "times", JavaValue::Object(Some(tid)));
                            heap.set_field(r, "keyframeCount", JavaValue::Int(cap as i32));
                            heap.set_field(r, "componentCount", JavaValue::Int(comp_count as i32));
                            tid
                        }
                    };
                    if let Some(ObjectData::Array(ArrayData::Int(ref mut tvec))) =
                        heap.get_mut(times_id)
                    {
                        if idx >= tvec.len() {
                            return Some(Ok(None));
                        }
                        tvec[idx] = time;
                    }

                    let kcnt = Self::m3g_opt_int(heap, r, "keyframeCount")
                        .unwrap_or(0)
                        .clamp(0, 65_536) as usize;
                    let values_id = match heap.get_field(r, "values").as_object().ok().flatten() {
                        Some(id) => id,
                        None => {
                            let vid = heap.alloc_array(ArrayData::Float(vec![
                                0.0;
                                kcnt.saturating_mul(comp_count)
                            ]));
                            heap.set_field(r, "values", JavaValue::Object(Some(vid)));
                            vid
                        }
                    };
                    if let Some(ObjectData::Array(ArrayData::Float(ref mut vvec))) =
                        heap.get_mut(values_id)
                    {
                        let base = idx.saturating_mul(comp_count);
                        let copy_len = src_vals.len().min(comp_count);
                        for (ci, &val) in src_vals.iter().take(copy_len).enumerate() {
                            if let Some(dst) = vvec.get_mut(base + ci) {
                                *dst = val;
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "getKeyframe" => {
                    let idx_i = args.first().and_then(|v| v.as_int().ok()).unwrap_or(-1);
                    let dst_arr_id = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    if idx_i < 0 {
                        return Some(Ok(Some(JavaValue::Int(0))));
                    }
                    let idx = idx_i as usize;
                    let comp_count = Self::m3g_opt_int(heap, r, "componentCount")
                        .unwrap_or(3)
                        .clamp(1, 16) as usize;
                    let kf_time = heap
                        .get_field(r, "times")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|tid| match heap.get(tid) {
                            Some(ObjectData::Array(ArrayData::Int(v))) => v.get(idx).copied(),
                            _ => None,
                        })
                        .unwrap_or(0);
                    if let Some(did) = dst_arr_id {
                        let vals_slice: Option<Vec<f32>> = heap
                            .get_field(r, "values")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|vid| match heap.get(vid) {
                                Some(ObjectData::Array(ArrayData::Float(v))) => {
                                    let base = idx.saturating_mul(comp_count);
                                    let end = base.saturating_add(comp_count).min(v.len());
                                    if base < end {
                                        Some(v[base..end].to_vec())
                                    } else {
                                        None
                                    }
                                }
                                _ => None,
                            });
                        if let Some(src) = vals_slice {
                            if let Some(ObjectData::Array(ArrayData::Float(ref mut dst))) =
                                heap.get_mut(did)
                            {
                                let n = dst.len().min(src.len());
                                dst[..n].copy_from_slice(&src[..n]);
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(kf_time))));
                }
                "setValidRange" => {
                    let first = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let last = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(r, "validRangeFirst", JavaValue::Int(first));
                    heap.set_field(r, "validRangeLast", JavaValue::Int(last));
                    return Some(Ok(None));
                }
                "getValidRangeFirst" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "validRangeFirst").unwrap_or(0),
                    ))));
                }
                "getValidRangeLast" => {
                    let def_last = Self::m3g_opt_int(heap, r, "keyframeCount")
                        .unwrap_or(1)
                        .saturating_sub(1);
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "validRangeLast").unwrap_or(def_last),
                    ))));
                }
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
                "getKeyframeCount" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "keyframeCount").unwrap_or(1),
                    ))));
                }
                "getComponentCount" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "componentCount").unwrap_or(3),
                    ))));
                }
                "getInterpolationType" => {
                    return Some(Ok(Some(JavaValue::Int(
                        Self::m3g_opt_int(heap, r, "interpolation").unwrap_or(176),
                    ))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/Group"
            || cls == "javax/microedition/m3g/World"
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/Group")
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/World")
        {
            let parent_id = receiver.unwrap_or(ObjectId(0));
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

        if cls == "javax/microedition/m3g/Fog"
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/Fog")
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
                        heap.set_field(r, "keyframeSequence", *v);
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
                    let ks = heap.get_field(r, "keyframeSequence");
                    if matches!(ks, JavaValue::Object(Some(_))) {
                        return Some(Ok(Some(ks)));
                    }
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
