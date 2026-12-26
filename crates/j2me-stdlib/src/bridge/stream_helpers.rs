//! Stream, Modified-UTF-8, and encoding helper routines for `NativeBridge`.

use crate::bridge::context::VmContext;
use crate::bridge::native_bridge::NativeBridge;
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;

/// Zero-allocation error type for stream reads; Java exception objects are materialized only
/// when a throwing API (e.g. `readByte`/`readInt`/`readFully`) actually needs to throw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamReadError {
    Eof,
    NullPointer,
    Io,
}

impl StreamReadError {
    #[cold]
    pub(in crate::bridge) fn into_java_exception(self, heap: &mut Heap) -> String {
        let cls = match self {
            StreamReadError::Eof => "java/io/EOFException",
            StreamReadError::NullPointer => "java/lang/NullPointerException",
            StreamReadError::Io => "java/io/IOException",
        };
        let exc_id = heap.alloc_instance(cls);
        format!("EXC:{}:{}", cls, exc_id.0)
    }
}

impl NativeBridge {
    pub(in crate::bridge) fn get_rms_name(receiver: Option<ObjectId>, heap: &Heap) -> String {
        receiver
            .and_then(|r| heap.get_field(r, "name").as_object().ok().flatten())
            .and_then(|id| heap.get_string_utf8(id))
            .unwrap_or_else(|| "default".to_string())
    }

    pub(in crate::bridge) fn decode_modified_utf8(bytes: &[u8]) -> Result<String, ()> {
        let mut chars = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let b1 = bytes[i];
            if b1 & 0x80 == 0 {
                // 1-byte format (0..127): standard ASCII
                chars.push(b1 as u16);
                i += 1;
            } else if (b1 & 0xE0) == 0xC0 {
                // 2-byte format: 110xxxxx 10xxxxxx (including null character 0xC0 0x80)
                if i + 1 >= bytes.len() {
                    return Err(());
                }
                let b2 = bytes[i + 1];
                if (b2 & 0xC0) != 0x80 {
                    return Err(());
                }
                let ch = (((b1 & 0x1F) as u16) << 6) | ((b2 & 0x3F) as u16);
                chars.push(ch);
                i += 2;
            } else if (b1 & 0xF0) == 0xE0 {
                // 3-byte format: 1110xxxx 10xxxxxx 10xxxxxx
                if i + 2 >= bytes.len() {
                    return Err(());
                }
                let b2 = bytes[i + 1];
                let b3 = bytes[i + 2];
                if (b2 & 0xC0) != 0x80 || (b3 & 0xC0) != 0x80 {
                    return Err(());
                }
                let ch = (((b1 & 0x0F) as u16) << 12)
                    | (((b2 & 0x3F) as u16) << 6)
                    | ((b3 & 0x3F) as u16);
                chars.push(ch);
                i += 3;
            } else {
                return Err(());
            }
        }
        String::from_utf16(&chars).map_err(|_| ())
    }

    pub fn resolve_stream_source(heap: &Heap, mut stream_id: ObjectId) -> ObjectId {
        let mut depth = 0;
        while depth < 16 {
            if let Some(buf_id) = heap.get_field(stream_id, "buf").as_object().ok().flatten() {
                if heap.get(buf_id).map(|o| o.as_array().is_some()).unwrap_or(false) {
                    return stream_id;
                }
            }
            if let Some(inner) = heap.get_field(stream_id, "in").as_object().ok().flatten() {
                stream_id = inner;
                depth += 1;
            } else {
                break;
            }
        }
        stream_id
    }

    /// If `stream_id` is a custom guest Java `InputStream` subclass (without a native `buf` byte[]),
    /// synchronously drain its `read([BII)I` / `read([B)I` / `read()I` bytecode into a native
    /// `ByteArrayInputStream` so `DataInputStream` and `Image.createImage(InputStream)` work
    /// transparently on XOR/compressed/sliced custom streams.
    pub(in crate::bridge) fn materialize_guest_input_stream(
        stream_id: ObjectId,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Option<ObjectId> {
        let resolved = Self::resolve_stream_source(heap, stream_id);
        if let Some(buf_id) = heap.get_field(resolved, "buf").as_object().ok().flatten() {
            if heap.get(buf_id).map(|o| o.as_array().is_some()).unwrap_or(false) {
                return None;
            }
        }
        let cls_name = match heap.get(stream_id) {
            Some(ObjectData::Instance(inst)) => inst.class_name.clone(),
            _ => return None,
        };
        if cls_name == "java/io/InputStream"
            || cls_name == "java/io/ByteArrayInputStream"
            || cls_name == "java/io/DataInputStream"
        {
            return None;
        }

        // Prefer bulk read([BII)I or read([B)I for speed; fall back to read()I.
        let mode = class_loader
            .find_method(&cls_name, "read", "([BII)I")
            .map(|m| (3u8, m))
            .or_else(|| class_loader.find_method(&cls_name, "read", "([B)I").map(|m| (1u8, m)))
            .or_else(|| class_loader.find_method(&cls_name, "read", "()I").map(|m| (0u8, m)))?;

        let (arity, predecoded) = mode;
        let mut out_bytes: Vec<i8> = Vec::new();
        let chunk_arr_id = if arity > 0 {
            Some(heap.alloc_array(ArrayData::Byte(vec![0i8; 4096])))
        } else {
            None
        };

        const MAX_OUT_BYTES: usize = 4 * 1024 * 1024;
        const MAX_TOTAL_SLICES: usize = 500_000;
        let mut total_slices = 0usize;

        while out_bytes.len() < MAX_OUT_BYTES && total_slices < MAX_TOTAL_SLICES {
            let sentinel = j2me_core::vm::frame::Frame::new(
                "<native_stream_sentinel>".to_string(),
                "drain".to_string(),
                "()V".to_string(),
                std::sync::Arc::new(vec![
                    j2me_core::vm::instruction::Instruction::InvokeStatic {
                        class_name: "<native_stream_sentinel>".to_string(),
                        method_name: "done".to_string(),
                        descriptor: "()V".to_string(),
                    },
                ]),
                1,
                4,
                Vec::new(),
                std::sync::Arc::new(std::collections::HashMap::new()),
            );
            let mut method_frame = j2me_core::vm::frame::Frame::new(
                predecoded.class_name.clone(),
                predecoded.name.clone(),
                predecoded.descriptor.clone(),
                std::sync::Arc::clone(&predecoded.instructions),
                predecoded.max_locals.max(4),
                predecoded.max_stack.max(4),
                predecoded.exception_table.clone(),
                std::sync::Arc::clone(&predecoded.pc_map),
            );
            method_frame.method_id = predecoded.method_id;
            method_frame.set_local(0, JavaValue::Object(Some(stream_id)));
            if arity == 1 {
                if let Some(arr_id) = chunk_arr_id {
                    method_frame.set_local(1, JavaValue::Object(Some(arr_id)));
                }
            } else if arity == 3 {
                if let Some(arr_id) = chunk_arr_id {
                    method_frame.set_local(1, JavaValue::Object(Some(arr_id)));
                    method_frame.set_local(2, JavaValue::Int(0));
                    method_frame.set_local(3, JavaValue::Int(4096));
                }
            }

            let mut tmp_thread = j2me_core::threads::green_thread::GreenThread::new(
                j2me_core::threads::green_thread::ThreadId(u32::MAX),
                "stream-drain".to_string(),
                sentinel,
                None,
            );
            tmp_thread.strict_mode = context.strict_mode;
            tmp_thread.call_stack.push(method_frame);

            let mut ret_val: Option<i32> = None;
            let mut failed = false;
            while tmp_thread.call_stack.len() > 1 && total_slices < MAX_TOTAL_SLICES {
                total_slices += 1;
                let step = j2me_core::vm::interpreter::Interpreter::step_slice(
                    &mut tmp_thread,
                    class_loader,
                    heap,
                    5000,
                );
                match step {
                    j2me_core::vm::interpreter::StepResult::Continue
                    | j2me_core::vm::interpreter::StepResult::QuantumYield
                    | j2me_core::vm::interpreter::StepResult::Yield
                    | j2me_core::vm::interpreter::StepResult::MonitorEnter(_)
                    | j2me_core::vm::interpreter::StepResult::MonitorExit(_) => {}
                    j2me_core::vm::interpreter::StepResult::NativeCall(call) => {
                        let j2me_core::vm::interpreter::NativeCallData {
                            class_name,
                            method_name,
                            descriptor,
                            receiver,
                            args,
                        } = *call;
                        if class_name == "<native_stream_sentinel>" {
                            break;
                        }
                        match Self::dispatch(
                            &class_name,
                            &method_name,
                            &descriptor,
                            receiver,
                            &args,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(Some(v)) => {
                                if let Some(f) = tmp_thread.call_stack.last_mut() {
                                    f.push(v);
                                }
                            }
                            Ok(None) => {}
                            Err(_) => {
                                failed = true;
                                break;
                            }
                        }
                    }
                    _ => {
                        failed = true;
                        break;
                    }
                }
            }

            if failed || tmp_thread.call_stack.len() != 1 {
                break;
            }
            if let Some(f) = tmp_thread.call_stack.first_mut() {
                if let Ok(v) = f.pop_int() {
                    ret_val = Some(v);
                }
            }
            match ret_val {
                Some(n) if arity == 0 => {
                    if n < 0 {
                        break;
                    }
                    out_bytes.push((n & 0xFF) as u8 as i8);
                }
                Some(n) if n > 0 => {
                    let count = (n as usize).min(4096);
                    if let Some(arr_id) = chunk_arr_id {
                        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(arr_id) {
                            out_bytes.extend_from_slice(&b[..count.min(b.len())]);
                        }
                    }
                }
                _ => break,
            }
        }

        let len = out_bytes.len() as i32;
        let arr_id = heap.alloc_array(ArrayData::Byte(out_bytes));
        let bais_id = heap.alloc_instance("java/io/ByteArrayInputStream");
        heap.set_field(bais_id, "buf", JavaValue::Object(Some(arr_id)));
        heap.set_field(bais_id, "pos", JavaValue::Int(0));
        heap.set_field(bais_id, "mark", JavaValue::Int(0));
        heap.set_field(bais_id, "count", JavaValue::Int(len));
        Some(bais_id)
    }

    /// Reads up to `max_bytes` from a custom guest `InputStream` subclass by invoking its
    /// overridden `read()I` method synchronously, used by inherited `InputStream.read([B)/([BII)/skip(J)`.
    pub(in crate::bridge) fn read_guest_input_stream_chunk(
        stream_id: ObjectId,
        max_bytes: usize,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Option<Vec<i8>> {
        let cls_name = match heap.get(stream_id) {
            Some(ObjectData::Instance(inst)) => inst.class_name.clone(),
            _ => return None,
        };
        let predecoded = class_loader.find_method(&cls_name, "read", "()I")?;
        let capped = max_bytes.min(1024 * 1024);
        let mut out_bytes = Vec::with_capacity(capped.min(4096));
        let mut total_slices = 0usize;
        const MAX_TOTAL_SLICES: usize = 500_000;

        while out_bytes.len() < capped && total_slices < MAX_TOTAL_SLICES {
            let sentinel = j2me_core::vm::frame::Frame::new(
                "<native_stream_sentinel>".to_string(),
                "drain".to_string(),
                "()V".to_string(),
                std::sync::Arc::new(vec![
                    j2me_core::vm::instruction::Instruction::InvokeStatic {
                        class_name: "<native_stream_sentinel>".to_string(),
                        method_name: "done".to_string(),
                        descriptor: "()V".to_string(),
                    },
                ]),
                1,
                4,
                Vec::new(),
                std::sync::Arc::new(std::collections::HashMap::new()),
            );
            let mut method_frame = j2me_core::vm::frame::Frame::new(
                predecoded.class_name.clone(),
                predecoded.name.clone(),
                predecoded.descriptor.clone(),
                std::sync::Arc::clone(&predecoded.instructions),
                predecoded.max_locals.max(2),
                predecoded.max_stack.max(4),
                predecoded.exception_table.clone(),
                std::sync::Arc::clone(&predecoded.pc_map),
            );
            method_frame.method_id = predecoded.method_id;
            method_frame.set_local(0, JavaValue::Object(Some(stream_id)));

            let mut tmp_thread = j2me_core::threads::green_thread::GreenThread::new(
                j2me_core::threads::green_thread::ThreadId(u32::MAX),
                "stream-chunk".to_string(),
                sentinel,
                None,
            );
            tmp_thread.strict_mode = context.strict_mode;
            tmp_thread.call_stack.push(method_frame);

            let mut failed = false;
            while tmp_thread.call_stack.len() > 1 && total_slices < MAX_TOTAL_SLICES {
                total_slices += 1;
                let step = j2me_core::vm::interpreter::Interpreter::step_slice(
                    &mut tmp_thread,
                    class_loader,
                    heap,
                    5000,
                );
                match step {
                    j2me_core::vm::interpreter::StepResult::Continue
                    | j2me_core::vm::interpreter::StepResult::QuantumYield
                    | j2me_core::vm::interpreter::StepResult::Yield
                    | j2me_core::vm::interpreter::StepResult::MonitorEnter(_)
                    | j2me_core::vm::interpreter::StepResult::MonitorExit(_) => {}
                    j2me_core::vm::interpreter::StepResult::NativeCall(call) => {
                        let j2me_core::vm::interpreter::NativeCallData {
                            class_name,
                            method_name,
                            descriptor,
                            receiver,
                            args,
                        } = *call;
                        if class_name == "<native_stream_sentinel>" {
                            break;
                        }
                        match Self::dispatch(
                            &class_name,
                            &method_name,
                            &descriptor,
                            receiver,
                            &args,
                            heap,
                            class_loader,
                            scheduler,
                            context,
                            thread_idx,
                        ) {
                            Ok(Some(v)) => {
                                if let Some(f) = tmp_thread.call_stack.last_mut() {
                                    f.push(v);
                                }
                            }
                            Ok(None) => {}
                            Err(_) => {
                                failed = true;
                                break;
                            }
                        }
                    }
                    _ => {
                        failed = true;
                        break;
                    }
                }
            }

            if failed || tmp_thread.call_stack.len() != 1 {
                break;
            }
            let byte_val = tmp_thread
                .call_stack
                .first_mut()
                .and_then(|f| f.pop_int().ok())
                .unwrap_or(-1);
            if byte_val < 0 {
                break;
            }
            out_bytes.push((byte_val & 0xFF) as u8 as i8);
        }
        Some(out_bytes)
    }

    /// Zero-allocation helper reading `N` big-endian bytes from a `DataInputStream` with a single
    /// stream/field resolution. Returns [`StreamReadError`] without allocating exception objects
    /// or formatting strings on EOF/error.
    #[inline]
    pub(in crate::bridge) fn data_stream_read_bytes_raw<const N: usize>(
        heap: &mut Heap,
        dis_id: Option<ObjectId>,
    ) -> Result<[u8; N], StreamReadError> {
        let r = dis_id.ok_or(StreamReadError::NullPointer)?;
        let inner_id = heap
            .get_field(r, "in")
            .as_object()
            .ok()
            .flatten()
            .ok_or(StreamReadError::NullPointer)?;
        let in_stream = Self::resolve_stream_source(heap, inner_id);
        let buf_id = heap
            .get_field(in_stream, "buf")
            .as_object()
            .ok()
            .flatten()
            .ok_or(StreamReadError::Io)?;
        let pos = heap.get_field(in_stream, "pos").as_int().unwrap_or(0);
        let count = heap.get_field(in_stream, "count").as_int().unwrap_or(0);

        if pos < 0 || pos.saturating_add(N as i32) > count {
            return Err(StreamReadError::Eof);
        }

        let start = pos as usize;
        let end = start + N;
        let mut out = [0u8; N];
        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(buf_id) {
            if end > b.len() {
                return Err(StreamReadError::Eof);
            }
            for (dst, &src) in out.iter_mut().zip(&b[start..end]) {
                *dst = src as u8;
            }
            heap.set_field(in_stream, "pos", JavaValue::Int(pos + N as i32));
            return Ok(out);
        }

        Err(StreamReadError::Io)
    }

    /// Reads `N` big-endian bytes from a `DataInputStream` with a single stream/field resolution
    /// (avoids 2×/4×/8× redundant heap & HashMap lookups for `readShort`/`readInt`/`readLong`).
    #[inline]
    pub(in crate::bridge) fn data_stream_read_bytes<const N: usize>(
        heap: &mut Heap,
        dis_id: Option<ObjectId>,
    ) -> Result<[u8; N], String> {
        Self::data_stream_read_bytes_raw::<N>(heap, dis_id)
            .map_err(|err| err.into_java_exception(heap))
    }

    /// Reads `len` bytes from a `DataInputStream` in a single stream/field lookup.
    pub(in crate::bridge) fn data_stream_read_vec(
        heap: &mut Heap,
        dis_id: Option<ObjectId>,
        len: usize,
    ) -> Result<Vec<u8>, String> {
        let r = match dis_id {
            Some(id) => id,
            None => return Err(StreamReadError::NullPointer.into_java_exception(heap)),
        };
        let inner_id = match heap.get_field(r, "in").as_object().ok().flatten() {
            Some(id) => id,
            None => return Err(StreamReadError::NullPointer.into_java_exception(heap)),
        };
        let in_stream = Self::resolve_stream_source(heap, inner_id);
        let buf_id = match heap.get_field(in_stream, "buf").as_object().ok().flatten() {
            Some(id) => id,
            None => return Err(StreamReadError::Io.into_java_exception(heap)),
        };
        let pos = heap.get_field(in_stream, "pos").as_int().unwrap_or(0);
        let count = heap.get_field(in_stream, "count").as_int().unwrap_or(0);

        let len_i32 = match i32::try_from(len) {
            Ok(v) => v,
            Err(_) => return Err(StreamReadError::Eof.into_java_exception(heap)),
        };
        if pos < 0 || pos.saturating_add(len_i32) > count {
            return Err(StreamReadError::Eof.into_java_exception(heap));
        }

        let start = pos as usize;
        let end = start + len;
        if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(buf_id) {
            if end > b.len() {
                return Err(StreamReadError::Eof.into_java_exception(heap));
            }
            let out: Vec<u8> = b[start..end].iter().map(|&v| v as u8).collect();
            heap.set_field(in_stream, "pos", JavaValue::Int(pos + len_i32));
            return Ok(out);
        }

        Err(StreamReadError::Io.into_java_exception(heap))
    }

    #[inline]
    pub(in crate::bridge) fn data_stream_read_u8(
        heap: &mut Heap,
        dis_id: Option<ObjectId>,
    ) -> Result<u8, String> {
        Self::data_stream_read_bytes::<1>(heap, dis_id).map(|[b]| b)
    }

    pub(in crate::bridge) fn stream_read_bytes_raw(
        heap: &mut Heap,
        stream_id: ObjectId,
        dst_arr_id: ObjectId,
        off: usize,
        len: usize,
    ) -> Result<usize, StreamReadError> {
        let stream_id = Self::resolve_stream_source(heap, stream_id);
        let buf_id = heap
            .get_field(stream_id, "buf")
            .as_object()
            .ok()
            .flatten()
            .ok_or(StreamReadError::Io)?;
        let pos_i = heap.get_field(stream_id, "pos").as_int().unwrap_or(0);
        let count_i = heap.get_field(stream_id, "count").as_int().unwrap_or(0);

        if (pos_i < 0 || pos_i >= count_i) && len > 0 {
            return Err(StreamReadError::Eof);
        }
        if pos_i < 0 || count_i <= pos_i {
            return Ok(0);
        }

        let pos = pos_i as usize;
        let count = count_i as usize;
        let avail = count.saturating_sub(pos);
        let to_copy = len.min(avail);
        if to_copy == 0 {
            return Ok(0);
        }

        let slice = match heap.get(buf_id) {
            Some(ObjectData::Array(ArrayData::Byte(b))) => {
                if pos + to_copy <= b.len() {
                    b[pos..pos + to_copy].to_vec()
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        };

        if let Some(ObjectData::Array(ArrayData::Byte(dst))) = heap.get_mut(dst_arr_id) {
            if off + to_copy <= dst.len() {
                dst[off..off + to_copy].copy_from_slice(&slice);
            }
        }
        heap.set_field(stream_id, "pos", JavaValue::Int((pos + to_copy) as i32));
        Ok(to_copy)
    }

    pub(in crate::bridge) fn stream_read_bytes(
        heap: &mut Heap,
        stream_id: ObjectId,
        dst_arr_id: ObjectId,
        off: usize,
        len: usize,
    ) -> Result<usize, String> {
        Self::stream_read_bytes_raw(heap, stream_id, dst_arr_id, off, len)
            .map_err(|err| err.into_java_exception(heap))
    }

    pub(in crate::bridge) fn output_stream_write_bytes(heap: &mut Heap, receiver: Option<ObjectId>, bytes: &[i8]) {
        if let Some(r_id) = receiver {
            let out_id = heap.get_field(r_id, "out").as_object().ok().flatten();
            if let Some(oid) = out_id {
                Self::output_stream_write_bytes(heap, Some(oid), bytes);
            } else {
                let buf_id = heap.get_field(r_id, "buf").as_object().ok().flatten();
                if let Some(bid) = buf_id {
                    if let Some(ObjectData::Array(ArrayData::Byte(buf))) = heap.get_mut(bid) {
                        buf.extend_from_slice(bytes);
                    }
                }
            }
        }
    }

    pub(in crate::bridge) fn output_stream_write_byte(heap: &mut Heap, receiver: Option<ObjectId>, b: i8) {
        Self::output_stream_write_bytes(heap, receiver, &[b]);
    }

    pub(in crate::bridge) fn decode_string_bytes(bytes: &[u8], enc: Option<&str>) -> String {
        crate::cldc::encoding::decode_bytes(bytes, enc.unwrap_or("UTF-8"))
    }

    pub(in crate::bridge) fn encode_string_bytes(s: &str, enc: Option<&str>) -> Vec<u8> {
        // Default CLDC/MIDP platform encoding (`microedition.encoding = ISO-8859-1`,
        // or CP1251 when Cyrillic is present): strictly 1 byte per char.
        let default_enc = if s
            .chars()
            .any(|c| (0x0400..=0x045F).contains(&(c as u32)))
        {
            "windows-1251"
        } else {
            "ISO-8859-1"
        };
        crate::cldc::encoding::encode_string(s, enc.unwrap_or(default_enc))
    }

}
