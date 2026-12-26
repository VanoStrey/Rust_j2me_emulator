//! JSR-184 M3G Node, Object3D, Mesh, MorphingMesh, and SkinnedMesh dispatch.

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
    pub(super) fn dispatch_m3g_node_mesh(
        cls: &str,
        method_name: &str,
        _descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        context: &mut VmContext,
    ) -> Option<Result<Option<JavaValue>, String>> {
        if cls == "javax/microedition/m3g/Mesh"
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/Mesh")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if !matches!(
                        cls,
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

        if cls == "javax/microedition/m3g/Node"
            || cls == "javax/microedition/m3g/Transformable"
            || cls == "javax/microedition/m3g/Object3D"
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/Node")
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/Transformable")
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/Object3D")
        {
            let r = receiver.unwrap_or(ObjectId(0));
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
                    let comp = context.m3g_transform_components.entry(r).or_default();
                    comp.translation = [tx, ty, tz];
                    let mat = comp.composite_mat4();
                    context.m3g_transforms.insert(r, mat);
                    return Some(Ok(None));
                }
                "translate" => {
                    let tx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ty = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let tz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let comp = context.m3g_transform_components.entry(r).or_default();
                    comp.translation[0] += tx;
                    comp.translation[1] += ty;
                    comp.translation[2] += tz;
                    let mat = comp.composite_mat4();
                    context.m3g_transforms.insert(r, mat);
                    return Some(Ok(None));
                }
                "getTranslation" => {
                    let xyz = if let Some(comp) = context.m3g_transform_components.get(&r) {
                        comp.translation
                    } else {
                        let mat = context.m3g_transforms.get(&r).copied().unwrap_or_default();
                        [mat.m[3], mat.m[7], mat.m[11]]
                    };
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            if f.len() >= 3 {
                                f[0] = xyz[0];
                                f[1] = xyz[1];
                                f[2] = xyz[2];
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "setScale" => {
                    let sx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sy = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let comp = context.m3g_transform_components.entry(r).or_default();
                    comp.scale = [sx, sy, sz];
                    let mat = comp.composite_mat4();
                    context.m3g_transforms.insert(r, mat);
                    return Some(Ok(None));
                }
                "getScale" => {
                    let xyz = if let Some(comp) = context.m3g_transform_components.get(&r) {
                        comp.scale
                    } else {
                        let mat = context.m3g_transforms.get(&r).copied().unwrap_or_default();
                        [
                            (mat.m[0] * mat.m[0] + mat.m[4] * mat.m[4] + mat.m[8] * mat.m[8]).sqrt(),
                            (mat.m[1] * mat.m[1] + mat.m[5] * mat.m[5] + mat.m[9] * mat.m[9]).sqrt(),
                            (mat.m[2] * mat.m[2] + mat.m[6] * mat.m[6] + mat.m[10] * mat.m[10]).sqrt(),
                        ]
                    };
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            if f.len() >= 3 {
                                f[0] = xyz[0];
                                f[1] = xyz[1];
                                f[2] = xyz[2];
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "scale" => {
                    let sx = args.first().and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sy = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let sz = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let comp = context.m3g_transform_components.entry(r).or_default();
                    comp.scale[0] *= sx;
                    comp.scale[1] *= sy;
                    comp.scale[2] *= sz;
                    let mat = comp.composite_mat4();
                    context.m3g_transforms.insert(r, mat);
                    return Some(Ok(None));
                }
                "setOrientation" => {
                    let ang = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ax = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ay = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let az = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let comp = context.m3g_transform_components.entry(r).or_default();
                    comp.orientation = crate::m3d::math::axis_angle_to_quat(ang, ax, ay, az);
                    let mat = comp.composite_mat4();
                    context.m3g_transforms.insert(r, mat);
                    return Some(Ok(None));
                }
                "postRotate" => {
                    let ang = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ax = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ay = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let az = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let dq = crate::m3d::math::axis_angle_to_quat(ang, ax, ay, az);
                    let comp = context.m3g_transform_components.entry(r).or_default();
                    comp.orientation = crate::m3d::math::quat_mul(comp.orientation, dq);
                    let mat = comp.composite_mat4();
                    context.m3g_transforms.insert(r, mat);
                    return Some(Ok(None));
                }
                "preRotate" => {
                    let ang = args.first().and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ax = args.get(1).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let ay = args.get(2).and_then(|v| v.as_float().ok()).unwrap_or(1.0);
                    let az = args.get(3).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
                    let dq = crate::m3d::math::axis_angle_to_quat(ang, ax, ay, az);
                    let comp = context.m3g_transform_components.entry(r).or_default();
                    comp.orientation = crate::m3d::math::quat_mul(dq, comp.orientation);
                    let mat = comp.composite_mat4();
                    context.m3g_transforms.insert(r, mat);
                    return Some(Ok(None));
                }
                "setTransform" => {
                    let mat = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|tid| context.m3g_transforms.get(&tid).copied())
                        .unwrap_or_default();
                    let comp = context.m3g_transform_components.entry(r).or_default();
                    comp.generic = mat;
                    let composite = comp.composite_mat4();
                    context.m3g_transforms.insert(r, composite);
                    return Some(Ok(None));
                }
                "getTransform" => {
                    let mat = context
                        .m3g_transform_components
                        .get(&r)
                        .map(|c| c.generic)
                        .or_else(|| context.m3g_transforms.get(&r).copied())
                        .unwrap_or_default();
                    if let Some(tid) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        context.m3g_transforms.insert(tid, mat);
                    }
                    return Some(Ok(None));
                }
                "getCompositeTransform" => {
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
                    let aa = context
                        .m3g_transform_components
                        .get(&r)
                        .map(|c| crate::m3d::math::quat_to_axis_angle(c.orientation))
                        .unwrap_or([0.0, 0.0, 0.0, 1.0]);
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Float(f))) = heap.get_mut(arr_id) {
                            if f.len() >= 4 {
                                f[0] = aa[0];
                                f[1] = aa[1];
                                f[2] = aa[2];
                                f[3] = aa[3];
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
                            (cls.to_string(), None)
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
                    if let Some(comp) = context.m3g_transform_components.get(&r).cloned() {
                        context.m3g_transform_components.insert(dup_id, comp);
                    }
                    if let Some(children) = context.m3g_children.get(&r).cloned() {
                        context.m3g_children.insert(dup_id, children);
                    }
                    return Some(Ok(Some(JavaValue::Object(Some(dup_id)))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/m3g/MorphingMesh"
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/MorphingMesh")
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
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/SkinnedMesh")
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

        None
    }
}
