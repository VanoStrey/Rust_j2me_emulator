//! Zero-allocation inline fast paths for `java/io/*` stream reads.

use crate::bridge::native_bridge::NativeBridge;
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;

impl NativeBridge {
    #[inline(always)]
    pub(in crate::bridge) fn dispatch_inline_io(
        class_name: &str,
        method_name: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
    ) -> Option<Result<Option<JavaValue>, String>> {
        if class_name == "java/io/DataInputStream" {
            match method_name {
                "read" if args.is_empty() => {
                    return match Self::data_stream_read_bytes::<1>(heap, receiver) {
                        Ok([val]) => Some(Ok(Some(JavaValue::Int(val as i32)))),
                        Err(e) if e.contains("java/io/EOFException") => {
                            Some(Ok(Some(JavaValue::Int(-1))))
                        }
                        Err(e) => Some(Err(e)),
                    };
                }
                "readByte" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<1>(heap, receiver)
                            .map(|[b]| Some(JavaValue::Int(b as i8 as i32))),
                    );
                }
                "readUnsignedByte" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<1>(heap, receiver)
                            .map(|[b]| Some(JavaValue::Int(b as i32))),
                    );
                }
                "readBoolean" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<1>(heap, receiver)
                            .map(|[b]| Some(JavaValue::Int(if b != 0 { 1 } else { 0 }))),
                    );
                }
                "readShort" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<2>(heap, receiver)
                            .map(|bs| Some(JavaValue::Int(i16::from_be_bytes(bs) as i32))),
                    );
                }
                "readUnsignedShort" | "readChar" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<2>(heap, receiver)
                            .map(|bs| Some(JavaValue::Int(u16::from_be_bytes(bs) as i32))),
                    );
                }
                "readInt" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<4>(heap, receiver)
                            .map(|bs| Some(JavaValue::Int(i32::from_be_bytes(bs)))),
                    );
                }
                "readLong" if args.is_empty() => {
                    return Some(
                        Self::data_stream_read_bytes::<8>(heap, receiver)
                            .map(|bs| Some(JavaValue::Long(i64::from_be_bytes(bs)))),
                    );
                }
                _ => return None,
            }
        }
        if class_name == "java/io/ByteArrayInputStream" && args.is_empty() {
            if let Some(id) = receiver {
                let r_id = Self::resolve_stream_source(heap, id);
                let pos = heap.get_field(r_id, "pos").as_int().unwrap_or(0);
                let count = heap.get_field(r_id, "count").as_int().unwrap_or(0);
                match method_name {
                    "read" => {
                        if pos >= count || pos < 0 {
                            return Some(Ok(Some(JavaValue::Int(-1))));
                        }
                        if let Some(bid) = heap.get_field(r_id, "buf").as_object().ok().flatten() {
                            if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(bid) {
                                if (pos as usize) < b.len() {
                                    let val = b[pos as usize] as u8 as i32;
                                    heap.set_field(r_id, "pos", JavaValue::Int(pos + 1));
                                    return Some(Ok(Some(JavaValue::Int(val))));
                                }
                            }
                        }
                        return Some(Ok(Some(JavaValue::Int(-1))));
                    }
                    "available" => {
                        return Some(Ok(Some(JavaValue::Int((count - pos).max(0)))));
                    }
                    _ => {}
                }
            }
        }
        None
    }
}
