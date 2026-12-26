//! CLDC/JSR-75 IO: InputStream, DataInputStream, ByteArrayOutputStream, Readers/Writers, FileConnection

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
use crate::bridge::stream_helpers::StreamReadError;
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
    pub(in crate::bridge) fn dispatch_io(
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
        macro_rules! try_io {
            ($expr:expr) => {
                match $expr {
                    Ok(v) => v,
                    Err(e) => return Some(Err(e)),
                }
            };
        }
        let is_data_input_stream = cls == "java/io/DataInputStream"
            || class_loader.is_instance_of(&cls, "java/io/DataInputStream");
        let is_other_input_stream = !is_data_input_stream
            && (cls.ends_with("InputStream")
                || cls == "java/io/InputStream"
                || cls == "java/io/ByteArrayInputStream"
                || class_loader.is_instance_of(&cls, "java/io/InputStream"));

        // 7. java/io/InputStream & java/io/ByteArrayInputStream
        if is_other_input_stream {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        if !args.is_empty() {
                            let buf_val = match args[0].as_object().ok().flatten() {
                                Some(id) => JavaValue::Object(Some(id)),
                                None => {
                                    let empty_arr = heap.alloc_array(ArrayData::Byte(Vec::new()));
                                    JavaValue::Object(Some(empty_arr))
                                }
                            };
                            heap.set_field(r_id, "buf", buf_val);
                            let offset = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                            heap.set_field(r_id, "pos", JavaValue::Int(offset));
                            heap.set_field(r_id, "mark", JavaValue::Int(offset));
                            let count = if args.len() >= 3 {
                                let len = args[2].as_int().unwrap_or(0);
                                offset + len
                            } else {
                                if let Ok(Some(arr_id)) = buf_val.as_object() {
                                    heap.get(arr_id)
                                        .and_then(|o| o.as_array())
                                        .map(|a| a.len() as i32)
                                        .unwrap_or(0)
                                } else {
                                    0
                                }
                            };
                            heap.set_field(r_id, "count", JavaValue::Int(count));
                        }
                    }
                    return Some(Ok(None));
                }
                "read" => {
                    let r_id = receiver
                        .map(|id| Self::resolve_stream_source(heap, id))
                        .unwrap_or(ObjectId(0));
                    let pos = heap.get_field(r_id, "pos").as_int().unwrap_or(0);
                    let count = heap.get_field(r_id, "count").as_int().unwrap_or(0);
                    let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();

                    if args.is_empty() {
                        // read() -> int
                        if pos >= count {
                            return Some(Ok(Some(JavaValue::Int(-1))));
                        }
                        if let Some(bid) = buf_id {
                            if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(bid) {
                                if (pos as usize) < b.len() {
                                    let val = b[pos as usize] as u8 as i32;
                                    heap.set_field(r_id, "pos", JavaValue::Int(pos + 1));
                                    return Some(Ok(Some(JavaValue::Int(val))));
                                }
                            }
                        }
                        return Some(Ok(Some(JavaValue::Int(-1))));
                    } else {
                        // read(byte[] b) or read(byte[] b, int off, int len)
                        let dst_arr_id = args[0].as_object().ok().flatten();
                        let dst_off =
                            args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                        let dst_len = if args.len() >= 3 {
                            args[2].as_int().unwrap_or(0) as usize
                        } else {
                            dst_arr_id
                                .and_then(|id| heap.get(id))
                                .and_then(|o| o.as_array())
                                .map(|a| a.len())
                                .unwrap_or(0)
                        };

                        if dst_len == 0 {
                            return Some(Ok(Some(JavaValue::Int(0))));
                        }

                        if buf_id.is_none() {
                            if let Some(chunk) = Self::read_guest_input_stream_chunk(
                                r_id,
                                dst_len,
                                heap,
                                class_loader,
                                scheduler,
                                context,
                                thread_idx,
                            ) {
                                if chunk.is_empty() {
                                    return Some(Ok(Some(JavaValue::Int(-1))));
                                }
                                if let Some(dst_id) = dst_arr_id {
                                    if let Some(ObjectData::Array(ArrayData::Byte(dst))) =
                                        heap.get_mut(dst_id)
                                    {
                                        let copy_len = chunk.len().min(dst.len().saturating_sub(dst_off));
                                        dst[dst_off..dst_off + copy_len]
                                            .copy_from_slice(&chunk[..copy_len]);
                                        return Some(Ok(Some(JavaValue::Int(copy_len as i32))));
                                    }
                                }
                                return Some(Ok(Some(JavaValue::Int(-1))));
                            }
                        }

                        if pos >= count {
                            return Some(Ok(Some(JavaValue::Int(-1))));
                        }
                        let avail = (count - pos) as usize;
                        let to_read = dst_len.min(avail);
                        if to_read == 0 {
                            return Some(Ok(Some(JavaValue::Int(0))));
                        }

                        let src_bytes: Option<Vec<i8>> =
                            buf_id.and_then(|bid| match heap.get(bid) {
                                Some(ObjectData::Array(ArrayData::Byte(b))) => {
                                    let p = pos as usize;
                                    Some(b[p..p + to_read].to_vec())
                                }
                                _ => None,
                            });

                        if let (Some(bytes), Some(dst_id)) = (src_bytes, dst_arr_id) {
                            if let Some(ObjectData::Array(ArrayData::Byte(dst))) =
                                heap.get_mut(dst_id)
                            {
                                if dst_off + to_read <= dst.len() {
                                    dst[dst_off..dst_off + to_read].copy_from_slice(&bytes[..]);
                                    heap.set_field(
                                        r_id,
                                        "pos",
                                        JavaValue::Int(pos + to_read as i32),
                                    );
                                    return Some(Ok(Some(JavaValue::Int(to_read as i32))));
                                }
                            }
                        }
                        return Some(Ok(Some(JavaValue::Int(-1))));
                    }
                }
                "skip" => {
                    let r_id = receiver
                        .map(|id| Self::resolve_stream_source(heap, id))
                        .unwrap_or(ObjectId(0));
                    let n = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0).max(0);
                    let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();
                    if buf_id.is_none() {
                        if let Some(chunk) = Self::read_guest_input_stream_chunk(
                            r_id,
                            n as usize,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            return Some(Ok(Some(JavaValue::Long(chunk.len() as i64))));
                        }
                    }
                    let pos = heap.get_field(r_id, "pos").as_int().unwrap_or(0);
                    let count = heap.get_field(r_id, "count").as_int().unwrap_or(0);
                    let actual = (n as i32).min(count - pos).max(0);
                    heap.set_field(r_id, "pos", JavaValue::Int(pos + actual));
                    return Some(Ok(Some(JavaValue::Long(actual as i64))));
                }
                "available" => {
                    let r_id = receiver
                        .map(|id| Self::resolve_stream_source(heap, id))
                        .unwrap_or(ObjectId(0));
                    let pos = heap.get_field(r_id, "pos").as_int().unwrap_or(0);
                    let count = heap.get_field(r_id, "count").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int((count - pos).max(0)))));
                }
                "close" => return Some(Ok(None)),
                "reset" => {
                    let r_id = receiver
                        .map(|id| Self::resolve_stream_source(heap, id))
                        .unwrap_or(ObjectId(0));
                    let mark = heap.get_field(r_id, "mark").as_int().unwrap_or(0);
                    heap.set_field(r_id, "pos", JavaValue::Int(mark));
                    return Some(Ok(None));
                }
                "mark" => {
                    let r_id = receiver
                        .map(|id| Self::resolve_stream_source(heap, id))
                        .unwrap_or(ObjectId(0));
                    let pos = heap.get_field(r_id, "pos").as_int().unwrap_or(0);
                    heap.set_field(r_id, "mark", JavaValue::Int(pos));
                    return Some(Ok(None));
                }
                "markSupported" => return Some(Ok(Some(JavaValue::Int(1)))),
                _ => {}
            }
        }

        // 8. java/io/DataInputStream
        if is_data_input_stream {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        if let Some(stream_arg) = args.first() {
                            let final_in = if let Ok(Some(sid)) = stream_arg.as_object() {
                                if let Some(bais_id) = Self::materialize_guest_input_stream(
                                    sid,
                                    heap,
                                    class_loader,
                                    scheduler,
                                    context,
                                    thread_idx,
                                ) {
                                    JavaValue::Object(Some(bais_id))
                                } else {
                                    *stream_arg
                                }
                            } else {
                                *stream_arg
                            };
                            heap.set_field(r_id, "in", final_in);
                        }
                    }
                    return Some(Ok(None));
                }
                "readFully" => {
                    let in_stream = match receiver
                        .and_then(|r| heap.get_field(r, "in").as_object().ok().flatten())
                    {
                        Some(id) => id,
                        None => {
                            let exc_id = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc_id.0)));
                        }
                    };
                    let dst_id = match args.first().and_then(|v| v.as_object().ok()).flatten() {
                        Some(id) => id,
                        None => {
                            let exc_id = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc_id.0)));
                        }
                    };
                    let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                    let len = if args.len() >= 3 {
                        args[2].as_int().unwrap_or(0) as usize
                    } else {
                        heap.get(dst_id)
                            .and_then(|o| o.as_array())
                            .map(|a| a.len())
                            .unwrap_or(0)
                    };

                    try_io!(Self::stream_read_bytes(heap, in_stream, dst_id, off, len));
                    return Some(Ok(None));
                }
                "readByte" => {
                    let b = try_io!(Self::data_stream_read_u8(heap, receiver));
                    return Some(Ok(Some(JavaValue::Int(b as i8 as i32))));
                }
                "readUnsignedByte" => {
                    let b = try_io!(Self::data_stream_read_u8(heap, receiver));
                    return Some(Ok(Some(JavaValue::Int(b as i32))));
                }
                "readShort" => {
                    let bs = try_io!(Self::data_stream_read_bytes::<2>(heap, receiver));
                    return Some(Ok(Some(JavaValue::Int(i16::from_be_bytes(bs) as i32))));
                }
                "readUnsignedShort" => {
                    let bs = try_io!(Self::data_stream_read_bytes::<2>(heap, receiver));
                    return Some(Ok(Some(JavaValue::Int(u16::from_be_bytes(bs) as i32))));
                }
                "readInt" => {
                    let bs = try_io!(Self::data_stream_read_bytes::<4>(heap, receiver));
                    return Some(Ok(Some(JavaValue::Int(i32::from_be_bytes(bs)))));
                }
                "readLong" => {
                    let bs = try_io!(Self::data_stream_read_bytes::<8>(heap, receiver));
                    return Some(Ok(Some(JavaValue::Long(i64::from_be_bytes(bs)))));
                }
                "readFloat" => {
                    let bs = try_io!(Self::data_stream_read_bytes::<4>(heap, receiver));
                    return Some(Ok(Some(JavaValue::Float(f32::from_bits(u32::from_be_bytes(bs))))));
                }
                "readDouble" => {
                    let bs = try_io!(Self::data_stream_read_bytes::<8>(heap, receiver));
                    return Some(Ok(Some(JavaValue::Double(f64::from_bits(u64::from_be_bytes(bs))))));
                }
                "readBoolean" => {
                    let [b] = try_io!(Self::data_stream_read_bytes::<1>(heap, receiver));
                    return Some(Ok(Some(JavaValue::Int(if b != 0 { 1 } else { 0 }))));
                }
                "readChar" => {
                    let bs = try_io!(Self::data_stream_read_bytes::<2>(heap, receiver));
                    return Some(Ok(Some(JavaValue::Int(u16::from_be_bytes(bs) as i32))));
                }
                "readUTF" => {
                    // Handles both instance `dis.readUTF()` and static `DataInputStream.readUTF(DataInput in)`
                    let target = receiver
                        .or_else(|| args.first().and_then(|v| v.as_object().ok()).flatten());
                    let len_bs = try_io!(Self::data_stream_read_bytes::<2>(heap, target));
                    let utflen = u16::from_be_bytes(len_bs) as usize;
                    let buf = try_io!(Self::data_stream_read_vec(heap, target, utflen));
                    match Self::decode_modified_utf8(&buf) {
                        Ok(s) => {
                            let sid = heap.alloc_string(&s);
                            return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                        }
                        Err(_) => {
                            let exc = heap.alloc_instance("java/io/UTFDataFormatException");
                            return Some(Err(format!("EXC:java/io/UTFDataFormatException:{}", exc.0)));
                        }
                    }
                }
                "read" => {
                    if args.is_empty() {
                        match Self::data_stream_read_bytes_raw::<1>(heap, receiver) {
                            Ok([val]) => return Some(Ok(Some(JavaValue::Int(val as i32)))),
                            Err(StreamReadError::Eof) => {
                                return Some(Ok(Some(JavaValue::Int(-1))));
                            }
                            Err(err) => return Some(Err(err.into_java_exception(heap))),
                        }
                    } else {
                        let Some(r) = receiver else {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        };
                        let Some(raw_in) = heap.get_field(r, "in").as_object().ok().flatten() else {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        };
                        let s_id = Self::resolve_stream_source(heap, raw_in);
                        let Some(d_id) = args[0].as_object().ok().flatten() else {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        };
                        let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0) as usize;
                        let len = if args.len() >= 3 {
                            args[2].as_int().unwrap_or(0) as usize
                        } else {
                            heap.get(d_id)
                                .and_then(|o| o.as_array())
                                .map(|a| a.len())
                                .unwrap_or(0)
                        };
                        match Self::stream_read_bytes_raw(heap, s_id, d_id, off, len) {
                            Ok(n) => return Some(Ok(Some(JavaValue::Int(n as i32)))),
                            Err(StreamReadError::Eof) => {
                                return Some(Ok(Some(JavaValue::Int(-1))));
                            }
                            Err(err) => return Some(Err(err.into_java_exception(heap))),
                        }
                    }
                }
                "skipBytes" => {
                    let n = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let in_stream = receiver.map(|r| Self::resolve_stream_source(heap, r));
                    if let Some(s_id) = in_stream {
                        let pos = heap.get_field(s_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(s_id, "count").as_int().unwrap_or(0);
                        let actual = n.min(count - pos).max(0);
                        heap.set_field(s_id, "pos", JavaValue::Int(pos + actual));
                        return Some(Ok(Some(JavaValue::Int(actual))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "skip" => {
                    let n = args.first().and_then(|v| v.as_long().ok()).unwrap_or(0) as i32;
                    let in_stream = receiver.map(|r| Self::resolve_stream_source(heap, r));
                    if let Some(s_id) = in_stream {
                        let pos = heap.get_field(s_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(s_id, "count").as_int().unwrap_or(0);
                        let actual = n.min(count - pos).max(0);
                        heap.set_field(s_id, "pos", JavaValue::Int(pos + actual));
                        return Some(Ok(Some(JavaValue::Long(actual as i64))));
                    }
                    return Some(Ok(Some(JavaValue::Long(0))));
                }
                "available" => {
                    let in_stream = receiver.map(|r| Self::resolve_stream_source(heap, r));
                    if let Some(s_id) = in_stream {
                        let pos = heap.get_field(s_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(s_id, "count").as_int().unwrap_or(0);
                        return Some(Ok(Some(JavaValue::Int((count - pos).max(0)))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "mark" => {
                    let in_stream = receiver.map(|r| Self::resolve_stream_source(heap, r));
                    if let Some(s_id) = in_stream {
                        let pos = heap.get_field(s_id, "pos").as_int().unwrap_or(0);
                        heap.set_field(s_id, "mark", JavaValue::Int(pos));
                    }
                    return Some(Ok(None));
                }
                "reset" => {
                    let in_stream = receiver.map(|r| Self::resolve_stream_source(heap, r));
                    if let Some(s_id) = in_stream {
                        let mark = heap.get_field(s_id, "mark").as_int().unwrap_or(0);
                        heap.set_field(s_id, "pos", JavaValue::Int(mark));
                    }
                    return Some(Ok(None));
                }
                "markSupported" => return Some(Ok(Some(JavaValue::Int(1)))),
                "close" => return Some(Ok(None)),
                _ => {}
            }
        }

        // 9. java/io/ByteArrayOutputStream & DataOutputStream
        if cls == "java/io/ByteArrayOutputStream"
            || cls == "java/io/DataOutputStream"
            || cls.ends_with("OutputStream")
            || class_loader.is_instance_of(&cls, "java/io/OutputStream")
        {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        if cls == "java/io/ByteArrayOutputStream" {
                            let cap = args
                                .first()
                                .and_then(|v| v.as_int().ok())
                                .unwrap_or(32)
                                .max(0) as usize;
                            let buf_id = heap.alloc_array(ArrayData::Byte(Vec::with_capacity(cap)));
                            heap.set_field(r_id, "buf", JavaValue::Object(Some(buf_id)));
                        } else {
                            // FilterOutputStream / DataOutputStream
                            if let Some(out_arg) = args.first() {
                                heap.set_field(r_id, "out", *out_arg);
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "write" => {
                    if args.len() == 1 {
                        if let Ok(Some(arr_id)) = args[0].as_object() {
                            if let Some(ObjectData::Array(ArrayData::Byte(src))) = heap.get(arr_id)
                            {
                                let slice = src.clone();
                                Self::output_stream_write_bytes(heap, receiver, &slice);
                            }
                        } else {
                            let b = args[0].as_int().unwrap_or(0) as i8;
                            Self::output_stream_write_byte(heap, receiver, b);
                        }
                    } else if args.len() >= 3 {
                        let arr_id = args[0].as_object().ok().flatten();
                        let off = args[1].as_int().unwrap_or(0) as usize;
                        let len = args[2].as_int().unwrap_or(0) as usize;
                        if let Some(aid) = arr_id {
                            if let Some(ObjectData::Array(ArrayData::Byte(src))) = heap.get(aid) {
                                let end = (off + len).min(src.len());
                                if off <= end {
                                    let slice = src[off..end].to_vec();
                                    Self::output_stream_write_bytes(heap, receiver, &slice);
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "writeByte" => {
                    let b = args[0].as_int().unwrap_or(0) as i8;
                    Self::output_stream_write_byte(heap, receiver, b);
                    return Some(Ok(None));
                }
                "writeShort" => {
                    let s = args[0].as_int().unwrap_or(0) as u16;
                    Self::output_stream_write_bytes(heap, receiver, &[(s >> 8) as i8, s as i8]);
                    return Some(Ok(None));
                }
                "writeChar" => {
                    let c = args[0].as_int().unwrap_or(0) as u16;
                    Self::output_stream_write_bytes(heap, receiver, &[(c >> 8) as i8, c as i8]);
                    return Some(Ok(None));
                }
                "writeChars" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let Some(s) = str_id.and_then(|id| heap.get_string_utf8(id)) else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                    };
                    let mut out = Vec::with_capacity(s.len() * 2);
                    for u in s.encode_utf16() {
                        out.push((u >> 8) as i8);
                        out.push(u as i8);
                    }
                    Self::output_stream_write_bytes(heap, receiver, &out);
                    return Some(Ok(None));
                }
                "writeInt" => {
                    let i = args[0].as_int().unwrap_or(0) as u32;
                    Self::output_stream_write_bytes(
                        heap,
                        receiver,
                        &[(i >> 24) as i8, (i >> 16) as i8, (i >> 8) as i8, i as i8],
                    );
                    return Some(Ok(None));
                }
                "writeLong" => {
                    let l = args[0].as_long().unwrap_or(0) as u64;
                    let mut b = [0i8; 8];
                    for shift in 0..8 {
                        b[7 - shift] = (l >> (shift * 8)) as i8;
                    }
                    Self::output_stream_write_bytes(heap, receiver, &b);
                    return Some(Ok(None));
                }
                "writeFloat" => {
                    let v = args[0].as_float().unwrap_or(0.0);
                    let b: Vec<i8> = v.to_be_bytes().iter().map(|&x| x as i8).collect();
                    Self::output_stream_write_bytes(heap, receiver, &b);
                    return Some(Ok(None));
                }
                "writeDouble" => {
                    let v = args[0].as_double().unwrap_or(0.0);
                    let b: Vec<i8> = v.to_be_bytes().iter().map(|&x| x as i8).collect();
                    Self::output_stream_write_bytes(heap, receiver, &b);
                    return Some(Ok(None));
                }
                "writeBoolean" => {
                    let b = args[0].as_int().unwrap_or(0) != 0;
                    Self::output_stream_write_byte(heap, receiver, if b { 1 } else { 0 });
                    return Some(Ok(None));
                }
                "writeUTF" => {
                    let str_id = args[0].as_object().ok().flatten();
                    let s = match str_id.and_then(|id| heap.get_string_utf8(id)) {
                        Some(s) => s,
                        None => {
                            let exc = heap.alloc_instance("java/lang/NullPointerException");
                            return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                        }
                    };
                    let mut utf_bytes: Vec<u8> = Vec::with_capacity(s.len());
                    for ch in s.chars() {
                        let u = ch as u32;
                        if u == 0 {
                            utf_bytes.push(0xC0);
                            utf_bytes.push(0x80);
                        } else if u <= 0x007F {
                            utf_bytes.push(u as u8);
                        } else if u <= 0x07FF {
                            utf_bytes.push((0xC0 | ((u >> 6) & 0x1F)) as u8);
                            utf_bytes.push((0x80 | (u & 0x3F)) as u8);
                        } else if u <= 0xFFFF {
                            utf_bytes.push((0xE0 | ((u >> 12) & 0x0F)) as u8);
                            utf_bytes.push((0x80 | ((u >> 6) & 0x3F)) as u8);
                            utf_bytes.push((0x80 | (u & 0x3F)) as u8);
                        } else {
                            // Encode astral code point as CESU-8 surrogate pair
                            let v = u - 0x10000;
                            let high = 0xD800 + ((v >> 10) & 0x3FF);
                            let low = 0xDC00 + (v & 0x3FF);
                            for surr in [high, low] {
                                utf_bytes.push((0xE0 | ((surr >> 12) & 0x0F)) as u8);
                                utf_bytes.push((0x80 | ((surr >> 6) & 0x3F)) as u8);
                                utf_bytes.push((0x80 | (surr & 0x3F)) as u8);
                            }
                        }
                    }
                    if utf_bytes.len() > 65535 {
                        let exc = heap.alloc_instance("java/io/UTFDataFormatException");
                        return Some(Err(format!("EXC:java/io/UTFDataFormatException:{}", exc.0)));
                    }
                    let len = utf_bytes.len() as u16;
                    let mut payload = Vec::with_capacity(utf_bytes.len() + 2);
                    payload.push((len >> 8) as i8);
                    payload.push(len as i8);
                    for b in utf_bytes {
                        payload.push(b as i8);
                    }
                    Self::output_stream_write_bytes(heap, receiver, &payload);
                    return Some(Ok(None));
                }
                "flush" | "close" => {
                    if let Some(r_id) = receiver {
                        let target_id = if cls == "java/io/DataOutputStream" {
                            heap.get_field(r_id, "out")
                                .as_object()
                                .ok()
                                .flatten()
                                .unwrap_or(r_id)
                        } else {
                            r_id
                        };
                        let vfs_path = heap
                            .get_field(target_id, "vfs_path")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|sid| heap.get_string_utf8(sid));
                        if let Some(path) = vfs_path {
                            let bytes = heap
                                .get_field(target_id, "buf")
                                .as_object()
                                .ok()
                                .flatten()
                                .and_then(|bid| heap.get(bid))
                                .and_then(|obj| match obj {
                                    ObjectData::Array(ArrayData::Byte(b)) => {
                                        Some(b.iter().map(|&x| x as u8).collect::<Vec<u8>>())
                                    }
                                    _ => None,
                                })
                                .unwrap_or_default();
                            context
                                .virtual_fs
                                .insert(path, crate::bridge::context::VirtualFsEntry::File(bytes));
                        }
                    }
                    return Some(Ok(None));
                }
                "toByteArray" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();
                    if let Some(bid) = buf_id {
                        let cloned_b =
                            if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(bid) {
                                Some(b.clone())
                            } else {
                                None
                            };
                        if let Some(b) = cloned_b {
                            let copy_id = heap.alloc_array(ArrayData::Byte(b));
                            return Some(Ok(Some(JavaValue::Object(Some(copy_id)))));
                        }
                    }
                    let empty_id = heap.alloc_array(ArrayData::Byte(Vec::new()));
                    return Some(Ok(Some(JavaValue::Object(Some(empty_id)))));
                }
                "size" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();
                    let len = buf_id
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(len as i32))));
                }
                "toString" if cls == "java/io/ByteArrayOutputStream" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();
                    let raw: Vec<u8> = buf_id
                        .and_then(|id| heap.get(id))
                        .and_then(|o| match o {
                            ObjectData::Array(ArrayData::Byte(b)) => {
                                Some(b.iter().map(|&x| x as u8).collect())
                            }
                            _ => None,
                        })
                        .unwrap_or_default();
                    let enc = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id));
                    let s = Self::decode_string_bytes(&raw, enc.as_deref());
                    let sid = heap.alloc_string(&s);
                    return Some(Ok(Some(JavaValue::Object(Some(sid)))));
                }
                "reset" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();
                    if let Some(bid) = buf_id {
                        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get_mut(bid) {
                            b.clear();
                        }
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        // 9b. java/io/InputStreamReader & java/io/Reader
        if cls == "java/io/InputStreamReader"
            || cls == "java/io/Reader"
            || class_loader.is_instance_of(&cls, "java/io/InputStreamReader")
            || class_loader.is_instance_of(&cls, "java/io/Reader")
        {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        if let Some(in_stream) = args.first() {
                            let final_in = if let Ok(Some(sid)) = in_stream.as_object() {
                                if let Some(bais_id) = Self::materialize_guest_input_stream(
                                    sid,
                                    heap,
                                    class_loader,
                                    scheduler,
                                    context,
                                    thread_idx,
                                ) {
                                    JavaValue::Object(Some(bais_id))
                                } else {
                                    *in_stream
                                }
                            } else {
                                *in_stream
                            };
                            heap.set_field(r_id, "in", final_in);
                        }
                        if let Some(enc_val) = args.get(1) {
                            heap.set_field(r_id, "encoding", *enc_val);
                        }
                    }
                    return Some(Ok(None));
                }
                "read" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let in_val = heap.get_field(r_id, "in").as_object().ok().flatten();
                    let mut stream_id = match in_val {
                        Some(sid) => sid,
                        None => return Some(Ok(Some(JavaValue::Int(-1)))),
                    };
                    if let Some(bais_id) = Self::materialize_guest_input_stream(
                        stream_id,
                        heap,
                        class_loader,
                        scheduler,
                        context,
                        thread_idx,
                    ) {
                        heap.set_field(r_id, "in", JavaValue::Object(Some(bais_id)));
                        stream_id = bais_id;
                    }
                    let stream_id = Self::resolve_stream_source(heap, stream_id);
                    let enc = heap
                        .get_field(r_id, "encoding")
                        .as_object()
                        .ok()
                        .flatten()
                        .and_then(|id| heap.get_string_utf8(id));

                    if args.is_empty() {
                        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(stream_id, "count").as_int().unwrap_or(0);
                        let buf_id = heap.get_field(stream_id, "buf").as_object().ok().flatten();
                        if pos < count {
                            if let Some(bid) = buf_id {
                                let decoded_opt: Option<(i32, i32)> =
                                    if let Some(ObjectData::Array(ArrayData::Byte(b))) =
                                        heap.get(bid)
                                    {
                                        let p = pos as usize;
                                        if p < b.len() {
                                            let b0 = b[p] as u8;
                                            let is_utf8 = enc
                                                .as_deref()
                                                .map(|e| {
                                                    let u = e.to_ascii_uppercase();
                                                    u == "UTF-8" || u == "UTF8"
                                                })
                                                .unwrap_or(true);
                                            if is_utf8 && (b0 & 0xE0) == 0xC0 && p + 1 < b.len() {
                                                let b1 = b[p + 1] as u8;
                                                if (b1 & 0xC0) == 0x80 {
                                                    let cp = (((b0 & 0x1F) as u32) << 6)
                                                        | ((b1 & 0x3F) as u32);
                                                    Some((cp as i32, 2))
                                                } else {
                                                    let s = Self::decode_string_bytes(
                                                        &[b0],
                                                        enc.as_deref(),
                                                    );
                                                    Some((
                                                        s.chars().next().unwrap_or('?') as i32,
                                                        1,
                                                    ))
                                                }
                                            } else if is_utf8
                                                && (b0 & 0xF0) == 0xE0
                                                && p + 2 < b.len()
                                            {
                                                let b1 = b[p + 1] as u8;
                                                let b2 = b[p + 2] as u8;
                                                if (b1 & 0xC0) == 0x80 && (b2 & 0xC0) == 0x80 {
                                                    let cp = (((b0 & 0x0F) as u32) << 12)
                                                        | (((b1 & 0x3F) as u32) << 6)
                                                        | ((b2 & 0x3F) as u32);
                                                    Some((cp as i32, 3))
                                                } else {
                                                    let s = Self::decode_string_bytes(
                                                        &[b0],
                                                        enc.as_deref(),
                                                    );
                                                    Some((
                                                        s.chars().next().unwrap_or('?') as i32,
                                                        1,
                                                    ))
                                                }
                                            } else {
                                                let s = Self::decode_string_bytes(
                                                    &[b0],
                                                    enc.as_deref(),
                                                );
                                                Some((s.chars().next().unwrap_or('?') as i32, 1))
                                            }
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    };
                                if let Some((ch, adv)) = decoded_opt {
                                    heap.set_field(stream_id, "pos", JavaValue::Int(pos + adv));
                                    return Some(Ok(Some(JavaValue::Int(ch))));
                                }
                            }
                        }
                        return Some(Ok(Some(JavaValue::Int(-1))));
                    } else {
                        let cbuf_id = match args[0].as_object().ok().flatten() {
                            Some(cid) => cid,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Some(Err(format!(
                                    "EXC:java/lang/NullPointerException:{}",
                                    exc.0
                                )));
                            }
                        };
                        let off = args
                            .get(1)
                            .and_then(|v| v.as_int().ok())
                            .unwrap_or(0)
                            .max(0) as usize;
                        let max_len = if args.len() >= 3 {
                            args[2].as_int().unwrap_or(0).max(0) as usize
                        } else {
                            heap.get(cbuf_id)
                                .and_then(|o| o.as_array())
                                .map(|a| a.len())
                                .unwrap_or(0)
                        };

                        if max_len == 0 {
                            return Some(Ok(Some(JavaValue::Int(0))));
                        }

                        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(stream_id, "count").as_int().unwrap_or(0);
                        let buf_id = heap.get_field(stream_id, "buf").as_object().ok().flatten();

                        if pos >= count {
                            return Some(Ok(Some(JavaValue::Int(-1))));
                        }

                        let available = (count - pos).max(0) as usize;
                        let to_read = available.min(max_len);

                        if let Some(bid) = buf_id {
                            let (chars_to_copy, bytes_consumed) =
                                if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(bid)
                                {
                                    let start = pos as usize;
                                    let end = (start + to_read).min(b.len());
                                    let raw: Vec<u8> =
                                        b[start..end].iter().map(|&x| x as u8).collect();
                                    let decoded =
                                        Self::decode_string_bytes(&raw, enc.as_deref());
                                    let utf16: Vec<u16> =
                                        decoded.encode_utf16().take(max_len).collect();
                                    (utf16, raw.len())
                                } else {
                                    (Vec::new(), 0)
                                };

                            let read_len = chars_to_copy.len();
                            if let Some(ObjectData::Array(ArrayData::Char(chars))) =
                                heap.get_mut(cbuf_id)
                            {
                                for (i, &ch) in chars_to_copy.iter().enumerate() {
                                    if off + i < chars.len() {
                                        chars[off + i] = ch;
                                    }
                                }
                            }
                            heap.set_field(
                                stream_id,
                                "pos",
                                JavaValue::Int(pos + bytes_consumed as i32),
                            );
                            return Some(Ok(Some(JavaValue::Int(if read_len == 0 {
                                -1
                            } else {
                                read_len as i32
                            }))));
                        }
                        return Some(Ok(Some(JavaValue::Int(-1))));
                    }
                }
                "ready" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let in_val = heap.get_field(r_id, "in").as_object().ok().flatten();
                    if let Some(raw_stream_id) = in_val {
                        let stream_id = Self::resolve_stream_source(heap, raw_stream_id);
                        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(stream_id, "count").as_int().unwrap_or(0);
                        return Some(Ok(Some(JavaValue::Int(if pos < count { 1 } else { 0 }))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "close" => {
                    return Some(Ok(None));
                }
                "skip" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let n = args
                        .first()
                        .and_then(|v| v.as_long().ok())
                        .unwrap_or(0)
                        .max(0) as i32;
                    let in_val = heap.get_field(r_id, "in").as_object().ok().flatten();
                    if let Some(raw_stream_id) = in_val {
                        let stream_id = Self::resolve_stream_source(heap, raw_stream_id);
                        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
                        let count = heap.get_field(stream_id, "count").as_int().unwrap_or(0);
                        let actual = n.min(count - pos).max(0);
                        heap.set_field(stream_id, "pos", JavaValue::Int(pos + actual));
                        return Some(Ok(Some(JavaValue::Long(actual as i64))));
                    }
                    return Some(Ok(Some(JavaValue::Long(0))));
                }
                "markSupported" => return Some(Ok(Some(JavaValue::Int(1)))),
                "mark" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let in_val = heap.get_field(r_id, "in").as_object().ok().flatten();
                    if let Some(raw_stream_id) = in_val {
                        let stream_id = Self::resolve_stream_source(heap, raw_stream_id);
                        let pos = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
                        heap.set_field(r_id, "markPos", JavaValue::Int(pos));
                    }
                    return Some(Ok(None));
                }
                "reset" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    let mark_pos = heap.get_field(r_id, "markPos").as_int().unwrap_or(0);
                    let in_val = heap.get_field(r_id, "in").as_object().ok().flatten();
                    if let Some(raw_stream_id) = in_val {
                        let stream_id = Self::resolve_stream_source(heap, raw_stream_id);
                        heap.set_field(stream_id, "pos", JavaValue::Int(mark_pos));
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }


        if cls == "java/io/OutputStreamWriter" || cls == "java/io/Writer" {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(out) = args.first() {
                        heap.set_field(r, "out", *out);
                    }
                    return Some(Ok(None));
                }
                "write" => {
                    let out_id = heap.get_field(r, "out").as_object().ok().flatten();
                    if descriptor.starts_with("(I)") {
                        let ch = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                        let mut buf = [0u8; 4];
                        let s = char::from_u32(ch as u32)
                            .map(|c| c.encode_utf8(&mut buf).as_bytes())
                            .unwrap_or(&[]);
                        let bytes: Vec<i8> = s.iter().map(|&b| b as i8).collect();
                        Self::output_stream_write_bytes(heap, out_id, &bytes);
                    } else if descriptor.starts_with("(Ljava/lang/String;") {
                        let s = args
                            .first()
                            .and_then(|v| v.as_object().ok())
                            .flatten()
                            .and_then(|sid| heap.get_string_utf8(sid))
                            .unwrap_or_default();
                        let slice: String = if args.len() >= 3 {
                            let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                            let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                            s.chars().skip(off).take(len).collect()
                        } else {
                            s
                        };
                        let bytes: Vec<i8> = slice.as_bytes().iter().map(|&b| b as i8).collect();
                        Self::output_stream_write_bytes(heap, out_id, &bytes);
                    } else if descriptor.starts_with("([C") {
                        let chars = args
                            .first()
                            .and_then(|v| v.as_object().ok())
                            .flatten()
                            .and_then(|cid| heap.get(cid))
                            .and_then(|o| match o {
                                ObjectData::Array(ArrayData::Char(v)) => Some(v.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        let (off, len) = if args.len() >= 3 {
                            let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                            let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                            (off.min(chars.len()), len.min(chars.len().saturating_sub(off)))
                        } else {
                            (0, chars.len())
                        };
                        let text = String::from_utf16_lossy(&chars[off..off + len]);
                        let bytes: Vec<i8> = text.as_bytes().iter().map(|&b| b as i8).collect();
                        Self::output_stream_write_bytes(heap, out_id, &bytes);
                    }
                    return Some(Ok(None));
                }
                "flush" | "close" => {
                    let out_id = heap.get_field(r, "out").as_object().ok().flatten();
                    if let Some(oid) = out_id {
                        let vfs_path = heap
                            .get_field(oid, "vfs_path")
                            .as_object()
                            .ok()
                            .flatten()
                            .and_then(|sid| heap.get_string_utf8(sid));
                        if let Some(path) = vfs_path {
                            let bytes = heap
                                .get_field(oid, "buf")
                                .as_object()
                                .ok()
                                .flatten()
                                .and_then(|bid| heap.get(bid))
                                .and_then(|obj| match obj {
                                    ObjectData::Array(ArrayData::Byte(b)) => {
                                        Some(b.iter().map(|&x| x as u8).collect::<Vec<u8>>())
                                    }
                                    _ => None,
                                })
                                .unwrap_or_default();
                            context
                                .virtual_fs
                                .insert(path, crate::bridge::context::VirtualFsEntry::File(bytes));
                        }
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }


        // 30. JSR-75 FileConnection (in-memory sandboxed virtual FS)
        if cls == "javax/microedition/io/file/FileSystemRegistry" {
            match method_name {
                "listRoots" => {
                    let root_str = heap.alloc_string("root1/");
                    let arr = heap.alloc_array(ArrayData::Reference(vec![Some(root_str)]));
                    let enum_id = heap.alloc_instance("java/util/Enumerator");
                    heap.set_field(enum_id, "array", JavaValue::Object(Some(arr)));
                    heap.set_field(enum_id, "cursor", JavaValue::Int(0));
                    return Some(Ok(Some(JavaValue::Object(Some(enum_id)))));
                }
                "addFileSystemListener" | "removeFileSystemListener" => {
                    return Some(Ok(Some(JavaValue::Int(1))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/io/file/FileConnection" {
            let r = receiver.unwrap_or(ObjectId(0));
            let path = heap
                .get_field(r, "path")
                .as_object()
                .ok()
                .flatten()
                .and_then(|sid| heap.get_string_utf8(sid))
                .unwrap_or_default();
            match method_name {
                "isOpen" => {
                    return Some(Ok(Some(JavaValue::Int(
                        heap.get_field(r, "open").as_int().unwrap_or(1),
                    ))));
                }
                "close" => {
                    heap.set_field(r, "open", JavaValue::Int(0));
                    return Some(Ok(None));
                }
                "exists" => {
                    let exists = context.virtual_fs.contains_key(&path)
                        || context.virtual_fs.contains_key(&format!("{}/", path.trim_end_matches('/')));
                    return Some(Ok(Some(JavaValue::Int(if exists { 1 } else { 0 }))));
                }
                "isDirectory" => {
                    let dir_key = format!("{}/", path.trim_end_matches('/'));
                    let is_dir = matches!(
                        context.virtual_fs.get(&path).or_else(|| context.virtual_fs.get(&dir_key)),
                        Some(crate::bridge::context::VirtualFsEntry::Dir)
                    );
                    return Some(Ok(Some(JavaValue::Int(if is_dir { 1 } else { 0 }))));
                }
                "create" => {
                    context
                        .virtual_fs
                        .entry(path)
                        .or_insert_with(|| crate::bridge::context::VirtualFsEntry::File(Vec::new()));
                    return Some(Ok(None));
                }
                "mkdir" => {
                    let dir_key = format!("{}/", path.trim_end_matches('/'));
                    context
                        .virtual_fs
                        .insert(dir_key, crate::bridge::context::VirtualFsEntry::Dir);
                    return Some(Ok(None));
                }
                "delete" => {
                    let dir_key = format!("{}/", path.trim_end_matches('/'));
                    context.virtual_fs.remove(&path);
                    context.virtual_fs.remove(&dir_key);
                    return Some(Ok(None));
                }
                "fileSize" => {
                    let sz = match context.virtual_fs.get(&path) {
                        Some(crate::bridge::context::VirtualFsEntry::File(b)) => b.len() as i64,
                        _ => -1,
                    };
                    return Some(Ok(Some(JavaValue::Long(sz))));
                }
                "availableSize" | "totalSize" => {
                    return Some(Ok(Some(JavaValue::Long(16 * 1024 * 1024))));
                }
                "openInputStream" | "openDataInputStream" => {
                    let data = match context.virtual_fs.get(&path) {
                        Some(crate::bridge::context::VirtualFsEntry::File(b)) => {
                            b.iter().map(|&x| x as i8).collect::<Vec<i8>>()
                        }
                        _ => Vec::new(),
                    };
                    let len = data.len() as i32;
                    let buf_id = heap.alloc_array(ArrayData::Byte(data));
                    let stream_id = heap.alloc_instance("java/io/ByteArrayInputStream");
                    heap.set_field(stream_id, "buf", JavaValue::Object(Some(buf_id)));
                    heap.set_field(stream_id, "pos", JavaValue::Int(0));
                    heap.set_field(stream_id, "count", JavaValue::Int(len));
                    if method_name == "openDataInputStream" {
                        let dis_id = heap.alloc_instance("java/io/DataInputStream");
                        heap.set_field(dis_id, "in", JavaValue::Object(Some(stream_id)));
                        return Some(Ok(Some(JavaValue::Object(Some(dis_id)))));
                    }
                    return Some(Ok(Some(JavaValue::Object(Some(stream_id)))));
                }
                "openOutputStream" | "openDataOutputStream" => {
                    let buf_id = heap.alloc_array(ArrayData::Byte(Vec::new()));
                    let stream_id = heap.alloc_instance("java/io/ByteArrayOutputStream");
                    let path_str = heap.alloc_string(&path);
                    heap.set_field(stream_id, "buf", JavaValue::Object(Some(buf_id)));
                    heap.set_field(stream_id, "count", JavaValue::Int(0));
                    heap.set_field(stream_id, "vfs_path", JavaValue::Object(Some(path_str)));
                    if method_name == "openDataOutputStream" {
                        let dos_id = heap.alloc_instance("java/io/DataOutputStream");
                        heap.set_field(dos_id, "out", JavaValue::Object(Some(stream_id)));
                        return Some(Ok(Some(JavaValue::Object(Some(dos_id)))));
                    }
                    return Some(Ok(Some(JavaValue::Object(Some(stream_id)))));
                }
                "list" => {
                    let prefix = format!("{}/", path.trim_end_matches('/'));
                    let mut entries: Vec<Option<ObjectId>> = Vec::new();
                    let mut keys: Vec<String> = context
                        .virtual_fs
                        .keys()
                        .filter(|k| *k != &prefix && k.starts_with(&prefix))
                        .map(|k| k[prefix.len()..].to_string())
                        .collect();
                    keys.sort();
                    for name in keys {
                        entries.push(Some(heap.alloc_string(&name)));
                    }
                    let arr = heap.alloc_array(ArrayData::Reference(entries));
                    let enum_id = heap.alloc_instance("java/util/Enumerator");
                    heap.set_field(enum_id, "array", JavaValue::Object(Some(arr)));
                    heap.set_field(enum_id, "cursor", JavaValue::Int(0));
                    return Some(Ok(Some(JavaValue::Object(Some(enum_id)))));
                }
                "getURL" => return Some(Ok(Some(heap.get_field(r, "url")))),
                "getPath" => return Some(Ok(Some(heap.get_field(r, "path")))),
                "getName" => {
                    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
                    let s = heap.alloc_string(name);
                    return Some(Ok(Some(JavaValue::Object(Some(s)))));
                }
                "canRead" | "canWrite" => return Some(Ok(Some(JavaValue::Int(1)))),
                "isHidden" => return Some(Ok(Some(JavaValue::Int(0)))),
                _ => {}
            }
        }


        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_input_stream_reset_resolves_nested_streams() {
        let mut heap = Heap::new();
        let mut loader = ClassLoader::new();
        let mut scheduler = Scheduler::default();
        let mut context = VmContext::new(240, 320, 44100);

        let buf = heap.alloc_array(ArrayData::Byte(vec![10, 20, 30, 40]));
        let bais = heap.alloc_instance("java/io/ByteArrayInputStream");
        heap.set_field(bais, "buf", JavaValue::Object(Some(buf)));
        heap.set_field(bais, "pos", JavaValue::Int(0));
        heap.set_field(bais, "mark", JavaValue::Int(0));
        heap.set_field(bais, "count", JavaValue::Int(4));

        let inner_dis = heap.alloc_instance("java/io/DataInputStream");
        heap.set_field(inner_dis, "in", JavaValue::Object(Some(bais)));
        let outer_dis = heap.alloc_instance("java/io/DataInputStream");
        heap.set_field(outer_dis, "in", JavaValue::Object(Some(inner_dis)));

        // Advance 1 byte, mark at pos=1, read 2 more bytes (pos=3), then reset -> pos=1.
        let b0 = NativeBridge::dispatch_io(
            "java/io/DataInputStream",
            "java/io/DataInputStream",
            "read",
            "()I",
            Some(outer_dis),
            &[],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(b0, Some(Ok(Some(JavaValue::Int(10)))));

        let _ = NativeBridge::dispatch_io(
            "java/io/DataInputStream",
            "java/io/DataInputStream",
            "mark",
            "(I)V",
            Some(outer_dis),
            &[JavaValue::Int(16)],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        let _ = NativeBridge::dispatch_io(
            "java/io/DataInputStream",
            "java/io/DataInputStream",
            "readShort",
            "()S",
            Some(outer_dis),
            &[],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(heap.get_field(bais, "pos").as_int(), Ok(3));

        let _ = NativeBridge::dispatch_io(
            "java/io/DataInputStream",
            "java/io/DataInputStream",
            "reset",
            "()V",
            Some(outer_dis),
            &[],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(heap.get_field(bais, "pos").as_int(), Ok(1));

        let after_reset = NativeBridge::dispatch_io(
            "java/io/DataInputStream",
            "java/io/DataInputStream",
            "read",
            "()I",
            Some(outer_dis),
            &[],
            &mut heap,
            &mut loader,
            &mut scheduler,
            &mut context,
            0,
        );
        assert_eq!(after_reset, Some(Ok(Some(JavaValue::Int(20)))));
    }
}
