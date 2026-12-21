//! JSR-184 M3G geometry buffers & materials: VertexArray, VertexBuffer, TriangleStripArray,
//! Image2D, Texture2D, Appearance, PolygonMode, CompositingMode, Material, Light.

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
    pub(super) fn dispatch_m3g_material_texture(
        cls: &str,
        method_name: &str,
        _descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        context: &mut VmContext,
    ) -> Option<Result<Option<JavaValue>, String>> {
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
            || class_loader.is_instance_of(cls, "javax/microedition/m3g/Appearance")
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

        None
    }
}
