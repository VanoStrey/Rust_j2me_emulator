//! JSR-184 M3G binary stream Loader (Pass 2: ObjectIndex reference linking & root resolution).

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
use super::loader::{
    m3g_node_body_offset, m3g_object3d_body_offset, m3g_parse_transformable,
    m3g_transformable_body_offset, read_f32_le, read_u16_le, read_u32_le, resolve_m3g_ref,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn m3g_link_parsed_records(
    parsed_records: Vec<(u8, Option<ObjectId>, Vec<u8>)>,
    all_stream_objs: Vec<Option<ObjectId>>,
    all_objs: Vec<ObjectId>,
    worlds: Vec<ObjectId>,
    root_candidates: Vec<ObjectId>,
    renderable_nodes: Vec<ObjectId>,
    aux_nodes: Vec<ObjectId>,
    heap: &mut Heap,
    context: &mut VmContext,
) -> Option<Result<Option<JavaValue>, String>> {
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
                    if let Some(comp) = m3g_parse_transformable(data) {
                        let mat = comp.composite_mat4();
                        context.m3g_transform_components.insert(oid, comp);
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
            Some(Ok(Some(JavaValue::Object(Some(arr_id)))))
}
