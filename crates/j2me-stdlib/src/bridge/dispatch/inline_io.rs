//! Zero-allocation inline fast paths for `java/io/*` stream reads.

use crate::bridge::native_bridge::NativeBridge;
use crate::bridge::stream_helpers::StreamReadError;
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
                    return match Self::data_stream_read_bytes_raw::<1>(heap, receiver) {
                        Ok([val]) => Some(Ok(Some(JavaValue::Int(val as i32)))),
                        Err(StreamReadError::Eof) => Some(Ok(Some(JavaValue::Int(-1)))),
                        Err(err) => Some(Err(err.into_java_exception(heap))),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_data_input_stream_read_eof_is_zero_alloc_and_read_byte_throws() {
        let mut heap = Heap::new();
        let buf = heap.alloc_array(ArrayData::Byte(vec![42]));
        let bais = heap.alloc_instance("java/io/ByteArrayInputStream");
        heap.set_field(bais, "buf", JavaValue::Object(Some(buf)));
        heap.set_field(bais, "pos", JavaValue::Int(0));
        heap.set_field(bais, "count", JavaValue::Int(1));

        let dis = heap.alloc_instance("java/io/DataInputStream");
        heap.set_field(dis, "in", JavaValue::Object(Some(bais)));

        let first = NativeBridge::dispatch_inline_io(
            "java/io/DataInputStream",
            "read",
            Some(dis),
            &[],
            &mut heap,
        );
        assert_eq!(first, Some(Ok(Some(JavaValue::Int(42)))));

        let allocs_before = heap.total_allocations;
        let eof = NativeBridge::dispatch_inline_io(
            "java/io/DataInputStream",
            "read",
            Some(dis),
            &[],
            &mut heap,
        );
        assert_eq!(eof, Some(Ok(Some(JavaValue::Int(-1)))));
        assert_eq!(
            heap.total_allocations, allocs_before,
            "DataInputStream.read() at EOF must not allocate EOFException"
        );

        let err = NativeBridge::dispatch_inline_io(
            "java/io/DataInputStream",
            "readByte",
            Some(dis),
            &[],
            &mut heap,
        );
        assert!(matches!(err, Some(Err(ref s)) if s.starts_with("EXC:java/io/EOFException:")));
        assert_eq!(heap.total_allocations, allocs_before + 1);
    }
}
