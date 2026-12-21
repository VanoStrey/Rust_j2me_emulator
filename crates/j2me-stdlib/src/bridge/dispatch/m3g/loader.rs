//! JSR-184 M3G binary stream Loader (Pass 1: section decompression & object allocation).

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

pub(super) fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
                data.get(off..off + 2)
                    .and_then(|s| s.try_into().ok())
                    .map(u16::from_le_bytes)
            }

pub(super) fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
                data.get(off..off + 4)
                    .and_then(|s| s.try_into().ok())
                    .map(u32::from_le_bytes)
            }

pub(super) fn read_f32_le(data: &[u8], off: usize) -> Option<f32> {
                data.get(off..off + 4)
                    .and_then(|s| s.try_into().ok())
                    .map(f32::from_le_bytes)
            }

pub(super) fn m3g_parse_transformable(data: &[u8]) -> Option<crate::m3d::Mat4> {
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

pub(super) fn m3g_object3d_body_offset(data: &[u8]) -> Option<usize> {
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

pub(super) fn m3g_transformable_body_offset(data: &[u8]) -> Option<usize> {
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

pub(super) fn m3g_node_body_offset(data: &[u8]) -> Option<(usize, Option<u32>, Option<u32>)> {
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

pub(super) fn resolve_m3g_ref(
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

impl NativeBridge {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dispatch_m3g_loader(
        cls: &str,
        method_name: &str,
        args: &[JavaValue],
        heap: &mut Heap,
        _class_loader: &mut ClassLoader,
        context: &mut VmContext,
    ) -> Option<Result<Option<JavaValue>, String>> {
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


            return super::loader_link::m3g_link_parsed_records(
                parsed_records,
                all_stream_objs,
                all_objs,
                worlds,
                root_candidates,
                renderable_nodes,
                aux_nodes,
                heap,
                context,
            );
        }
        None
    }
}
