use super::class_loader::ClassLoader;
use super::frame::Frame;
use super::instruction::Instruction;
use crate::heap::object::{ArrayData, Heap, ObjectId};
use crate::heap::value::JavaValue;
use crate::threads::green_thread::{ExceptionEvent, GreenThread, ThreadState};
use std::sync::Arc;

#[derive(Debug)]
pub struct NativeCallData {
    pub class_name: String,
    pub method_name: String,
    pub descriptor: String,
    pub receiver: Option<ObjectId>,
    pub args: Vec<JavaValue>,
}

#[derive(Debug)]
pub enum StepResult {
    Continue,
    QuantumYield,
    Sleep(u64),
    Yield,
    Wait(Option<ObjectId>),
    MonitorEnter(ObjectId),
    MonitorExit(ObjectId),
    ThreadFinished,
    NativeCall(Box<NativeCallData>),
    UnhandledException(ObjectId),
    Error(String),
}

// Keep StepResult compact (<= 32 bytes) so hot step returns avoid large stack-sret copies.
const _: () = assert!(std::mem::size_of::<StepResult>() <= 32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ClinitAction {
    Proceed,
    PushedFrames,
    YieldWait,
    Erroneous,
}

#[derive(Debug, Clone)]
pub enum ClinitPrep {
    Ready,
    Frames(Vec<Frame>),
    YieldWait,
    Erroneous,
}

/// Zero-overhead execution hook for opt-in White-Box bytecode edge coverage and exception logging.
pub trait ExecutionObserver {
    const ENABLED: bool;

    fn on_edge(&mut self, method_id: u32, prev_pc: u32, cur_pc: u32);

    fn on_exception(
        &mut self,
        caught: bool,
        exception_class: &str,
        message: Option<&str>,
        throw_location: &str,
        catch_location: Option<&str>,
    );
}

pub struct NoopObserver;

impl ExecutionObserver for NoopObserver {
    const ENABLED: bool = false;

    #[inline(always)]
    fn on_edge(&mut self, _method_id: u32, _prev_pc: u32, _cur_pc: u32) {}

    #[inline(always)]
    fn on_exception(
        &mut self,
        _caught: bool,
        _exception_class: &str,
        _message: Option<&str>,
        _throw_location: &str,
        _catch_location: Option<&str>,
    ) {}
}

pub enum NativeDispatchResult {
    Continue(Option<JavaValue>),
    Fallback,
    Error(String),
}

pub trait NativeCallHandler {
    const ENABLED: bool;
    #[allow(clippy::too_many_arguments)]
    fn try_handle(
        &mut self,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
    ) -> NativeDispatchResult;
}

pub struct NoopNativeHandler;

impl NativeCallHandler for NoopNativeHandler {
    const ENABLED: bool = false;
    #[inline(always)]
    fn try_handle(
        &mut self,
        _class_name: &str,
        _method_name: &str,
        _descriptor: &str,
        _receiver: Option<ObjectId>,
        _args: &[JavaValue],
        _heap: &mut Heap,
        _class_loader: &mut ClassLoader,
    ) -> NativeDispatchResult {
        NativeDispatchResult::Fallback
    }
}

pub struct Interpreter;

impl Interpreter {
    #[inline]
    pub fn step_slice(
        thread: &mut GreenThread,
        class_loader: &mut ClassLoader,
        heap: &mut Heap,
        max_instructions: usize,
    ) -> StepResult {
        let mut noop = NoopObserver;
        let mut noop_native = NoopNativeHandler;
        Self::step_slice_with_native(
            thread,
            class_loader,
            heap,
            max_instructions,
            &mut noop,
            &mut noop_native,
        )
    }

    #[inline]
    pub fn step_slice_observed<O: ExecutionObserver>(
        thread: &mut GreenThread,
        class_loader: &mut ClassLoader,
        heap: &mut Heap,
        max_instructions: usize,
        observer: &mut O,
    ) -> StepResult {
        let mut noop_native = NoopNativeHandler;
        Self::step_slice_with_native(
            thread,
            class_loader,
            heap,
            max_instructions,
            observer,
            &mut noop_native,
        )
    }

    pub fn step_slice_with_native<O: ExecutionObserver, N: NativeCallHandler>(
        thread: &mut GreenThread,
        class_loader: &mut ClassLoader,
        heap: &mut Heap,
        max_instructions: usize,
        observer: &mut O,
        native_handler: &mut N,
    ) -> StepResult {
        let mut executed = 0usize;
        let res = Self::step_slice_inner(
            thread,
            class_loader,
            heap,
            max_instructions,
            observer,
            native_handler,
            &mut executed,
        );
        thread.instructions_executed += executed as u64;
        res
    }

    #[allow(clippy::too_many_arguments)]
    fn step_slice_inner<O: ExecutionObserver, N: NativeCallHandler>(
        thread: &mut GreenThread,
        class_loader: &mut ClassLoader,
        heap: &mut Heap,
        max_instructions: usize,
        observer: &mut O,
        native_handler: &mut N,
        executed_out: &mut usize,
    ) -> StepResult {
        struct CommitExecuted<'a> {
            out: &'a mut usize,
            val: usize,
        }
        impl Drop for CommitExecuted<'_> {
            #[inline(always)]
            fn drop(&mut self) {
                *self.out = self.val;
            }
        }
        let mut exec_guard = CommitExecuted {
            out: executed_out,
            val: 0,
        };

        type CachedFrameCode = (
            usize,
            usize,
            Arc<Vec<Instruction>>,
            Option<Arc<super::compact_code::CompactMethod>>,
        );
        let mut cached_code: Option<CachedFrameCode> = None;


        while exec_guard.val < max_instructions {
            let stack_len = thread.call_stack.len();
            let Some(frame) = thread.call_stack.last_mut() else {
                thread.state = ThreadState::Terminated;
                return StepResult::ThreadFinished;
            };

            let pc = frame.pc;
            let top_len = frame.instructions.len();
            if pc == 0 && !O::ENABLED && super::aot::try_execute_aot_void(frame, class_loader, heap)
            {
                let top_sync_m = frame.sync_monitor;
                if let Some(popped) = thread.call_stack.pop() {
                    thread.recycle_frame(popped);
                }
                if thread.call_stack.is_empty() {
                    if let Some(m) = top_sync_m {
                        thread.pending_monitor_releases.push(m);
                    }
                    thread.state = ThreadState::Terminated;
                    return StepResult::ThreadFinished;
                }
                if let Some(m) = top_sync_m {
                    return StepResult::MonitorExit(m);
                }
                continue;
            }
            if pc == 0 && !O::ENABLED {
                if let Some(jit_ret) = super::wasm_jit::try_execute_jit(frame, class_loader, heap) {
                    let top_sync_m = frame.sync_monitor;
                    if let Some(popped) = thread.call_stack.pop() {
                        thread.recycle_frame(popped);
                    }
                    if let Some(ret_val) = jit_ret {
                        if let Some(caller) = thread.call_stack.last_mut() {
                            caller.stack.push(JavaValue::Int(ret_val));
                        }
                    }
                    if thread.call_stack.is_empty() {
                        if let Some(m) = top_sync_m {
                            thread.pending_monitor_releases.push(m);
                        }
                        thread.state = ThreadState::Terminated;
                        return StepResult::ThreadFinished;
                    }
                    if let Some(m) = top_sync_m {
                        return StepResult::MonitorExit(m);
                    }
                    continue;
                }
            }
            if pc >= top_len {
                let top_sync_m = frame.sync_monitor;
                // Reached end of method without explicit return
                if let Some(popped) = thread.call_stack.pop() {
                    if popped.method_name == "<clinit>" {
                        class_loader.mark_initialized(&popped.class_name);
                    }
                    thread.recycle_frame(popped);
                }
                if thread.call_stack.is_empty() {
                    if let Some(m) = top_sync_m {
                        thread.pending_monitor_releases.push(m);
                    }
                    thread.state = ThreadState::Terminated;
                    return StepResult::ThreadFinished;
                }
                if let Some(m) = top_sync_m {
                    return StepResult::MonitorExit(m);
                }
                continue;
            }

            let ptr = Arc::as_ptr(&frame.instructions) as usize;
            let cache_hit = matches!(&cached_code, Some((len, p, _, _)) if *len == stack_len && *p == ptr);
            if !cache_hit {
                let compact = Some(class_loader.get_or_compile_compact(&frame.instructions));
                cached_code = Some((stack_len, ptr, Arc::clone(&frame.instructions), compact));
            }
            let Some((_, _, arc_instrs, compact_opt)) = cached_code.as_ref() else {
                return StepResult::Error("Missing cached code".to_string());
            };

            // Fast 8-byte CompactOp inner loop (10× smaller L1 cache footprint than 80-byte Instruction).
            // Runs directly with `pc`, `frame`, and `exec_guard.val` in CPU registers.
            // When `O::ENABLED == true` (white-box bench), CFG branch/return edges are recorded directly
            // without falling back to the 80-byte Instruction loop; when `false` (WASM prod), `if O::ENABLED`
            // compiles away to zero instructions.
            let mut pc = pc;
            if let Some(compact_method) = compact_opt.as_ref() {
                    use super::compact_code::CompactOp;
                    let ops = compact_method.ops.as_ref();
                    let field_refs = compact_method.field_refs.as_ref();
                    let mut hit_fallback = false;
                    macro_rules! compact_ibin {
                        ($a:ident, $b:ident => $expr:expr) => {{
                            let s_len = frame.stack.len();
                            if s_len < 2 {
                                hit_fallback = true;
                                break;
                            }
                            if let (JavaValue::Int($a), JavaValue::Int($b)) =
                                (frame.stack[s_len - 2], frame.stack[s_len - 1])
                            {
                                frame.stack[s_len - 2] = JavaValue::Int($expr);
                                frame.stack.pop();
                                pc += 1;
                                exec_guard.val += 1;
                            } else {
                                hit_fallback = true;
                                break;
                            }
                        }};
                    }
                    macro_rules! compact_iun {
                        ($a:ident => $expr:expr) => {{
                            let s_len = frame.stack.len();
                            if s_len < 1 {
                                hit_fallback = true;
                                break;
                            }
                            if let JavaValue::Int($a) = frame.stack[s_len - 1] {
                                frame.stack[s_len - 1] = JavaValue::Int($expr);
                                pc += 1;
                                exec_guard.val += 1;
                            } else {
                                hit_fallback = true;
                                break;
                            }
                        }};
                    }
                    let mut fast_return: Option<Option<JavaValue>> = None;
                    if O::ENABLED {
                        let cur_pc_u32 = pc as u32;
                        observer.on_edge(frame.method_id, frame.prev_pc, cur_pc_u32);
                        frame.prev_pc = cur_pc_u32;
                    }
                    while exec_guard.val < max_instructions {
                        let Some(&op) = ops.get(pc) else {
                            break;
                        };
                        match op {
                            CompactOp::IReturn => {
                                if frame.sync_monitor.is_none()
                                    && stack_len >= 2
                                    && frame.method_name != "<clinit>"
                                {
                                    if let Some(val @ JavaValue::Int(_)) = frame.stack.pop() {
                                        if O::ENABLED {
                                            observer.on_edge(
                                                frame.method_id,
                                                frame.prev_pc,
                                                pc as u32,
                                            );
                                            frame.prev_pc = pc as u32;
                                        }
                                        exec_guard.val += 1;
                                        fast_return = Some(Some(val));
                                        break;
                                    }
                                }
                                hit_fallback = true;
                                break;
                            }
                            CompactOp::Return => {
                                if frame.sync_monitor.is_none()
                                    && stack_len >= 2
                                    && frame.method_name != "<clinit>"
                                {
                                    if O::ENABLED {
                                        observer.on_edge(
                                            frame.method_id,
                                            frame.prev_pc,
                                            pc as u32,
                                        );
                                        frame.prev_pc = pc as u32;
                                    }
                                    exec_guard.val += 1;
                                    fast_return = Some(None);
                                    break;
                                }
                                hit_fallback = true;
                                break;
                            }
                            CompactOp::Fallback => {
                                if let Some(ins) = frame.instructions.get(pc) {
                                    if try_exec_long_op(
                                        ins,
                                        &mut frame.stack,
                                        &mut frame.locals,
                                        class_loader,
                                    ) {
                                        pc += 1;
                                        exec_guard.val += 1;
                                        continue;
                                    }
                                }
                                hit_fallback = true;
                                break;
                            }
                            CompactOp::BALoadU8 => {
                                let [.., slot, idx_val] = frame.stack.as_mut_slice() else {
                                    hit_fallback = true;
                                    break;
                                };
                                let (JavaValue::Object(Some(arr_ref)), JavaValue::Int(idx)) =
                                    (*slot, *idx_val)
                                else {
                                    hit_fallback = true;
                                    break;
                                };
                                if idx < 0 {
                                    hit_fallback = true;
                                    break;
                                }
                                let Some(crate::heap::object::ObjectData::Array(
                                    ArrayData::Byte(v),
                                )) = heap.get(arr_ref)
                                else {
                                    hit_fallback = true;
                                    break;
                                };
                                let Some(&b) = v.get(idx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                *slot = JavaValue::Int((b as u8) as i32);
                                frame.stack.pop();
                                pc += 3;
                                exec_guard.val += 3;
                            }
                            CompactOp::ILoadAdd(idx) => {
                                let s_len = frame.stack.len();
                                if s_len < 1 {
                                    hit_fallback = true;
                                    break;
                                }
                                if let (JavaValue::Int(a), JavaValue::Int(b)) =
                                    (frame.stack[s_len - 1], frame.get_local(idx as usize))
                                {
                                    frame.stack[s_len - 1] = JavaValue::Int(a.wrapping_add(b));
                                    pc += 2;
                                    exec_guard.val += 2;
                                } else {
                                    hit_fallback = true;
                                    break;
                                }
                            }
                            CompactOp::ILoadSub(idx) => {
                                let s_len = frame.stack.len();
                                if s_len < 1 {
                                    hit_fallback = true;
                                    break;
                                }
                                if let (JavaValue::Int(a), JavaValue::Int(b)) =
                                    (frame.stack[s_len - 1], frame.get_local(idx as usize))
                                {
                                    frame.stack[s_len - 1] = JavaValue::Int(a.wrapping_sub(b));
                                    pc += 2;
                                    exec_guard.val += 2;
                                } else {
                                    hit_fallback = true;
                                    break;
                                }
                            }
                            CompactOp::IAddConst(k) => {
                                let s_len = frame.stack.len();
                                if s_len < 1 {
                                    hit_fallback = true;
                                    break;
                                }
                                if let JavaValue::Int(a) = frame.stack[s_len - 1] {
                                    frame.stack[s_len - 1] = JavaValue::Int(a.wrapping_add(k));
                                    pc += 2;
                                    exec_guard.val += 2;
                                } else {
                                    hit_fallback = true;
                                    break;
                                }
                            }
                            CompactOp::ISubConst(k) => {
                                let s_len = frame.stack.len();
                                if s_len < 1 {
                                    hit_fallback = true;
                                    break;
                                }
                                if let JavaValue::Int(a) = frame.stack[s_len - 1] {
                                    frame.stack[s_len - 1] = JavaValue::Int(a.wrapping_sub(k));
                                    pc += 2;
                                    exec_guard.val += 2;
                                } else {
                                    hit_fallback = true;
                                    break;
                                }
                            }
                            CompactOp::IAndConst(k) => {
                                let s_len = frame.stack.len();
                                if s_len < 1 {
                                    hit_fallback = true;
                                    break;
                                }
                                if let JavaValue::Int(a) = frame.stack[s_len - 1] {
                                    frame.stack[s_len - 1] = JavaValue::Int(a & k);
                                    pc += 2;
                                    exec_guard.val += 2;
                                } else {
                                    hit_fallback = true;
                                    break;
                                }
                            }
                            CompactOp::IShrConst(k) => {
                                let s_len = frame.stack.len();
                                if s_len < 1 {
                                    hit_fallback = true;
                                    break;
                                }
                                if let JavaValue::Int(a) = frame.stack[s_len - 1] {
                                    frame.stack[s_len - 1] = JavaValue::Int(a.wrapping_shr(k as u32));
                                    pc += 2;
                                    exec_guard.val += 2;
                                } else {
                                    hit_fallback = true;
                                    break;
                                }
                            }
                            CompactOp::IShlConst(k) => {
                                let s_len = frame.stack.len();
                                if s_len < 1 {
                                    hit_fallback = true;
                                    break;
                                }
                                if let JavaValue::Int(a) = frame.stack[s_len - 1] {
                                    frame.stack[s_len - 1] = JavaValue::Int(a.wrapping_shl(k as u32));
                                    pc += 2;
                                    exec_guard.val += 2;
                                } else {
                                    hit_fallback = true;
                                    break;
                                }
                            }
                            CompactOp::IMove(src, dst) => {
                                let v = frame.get_local(src as usize);
                                frame.set_local(dst as usize, v);
                                pc += 2;
                                exec_guard.val += 2;
                            }
                            CompactOp::MathMaxI => {
                                let s_len = frame.stack.len();
                                if s_len < 2 {
                                    hit_fallback = true;
                                    break;
                                }
                                if let (JavaValue::Int(a), JavaValue::Int(b)) =
                                    (frame.stack[s_len - 2], frame.stack[s_len - 1])
                                {
                                    frame.stack[s_len - 2] = JavaValue::Int(a.max(b));
                                    frame.stack.pop();
                                    pc += 1;
                                    exec_guard.val += 1;
                                } else {
                                    hit_fallback = true;
                                    break;
                                }
                            }
                            CompactOp::MathMinI => {
                                let s_len = frame.stack.len();
                                if s_len < 2 {
                                    hit_fallback = true;
                                    break;
                                }
                                if let (JavaValue::Int(a), JavaValue::Int(b)) =
                                    (frame.stack[s_len - 2], frame.stack[s_len - 1])
                                {
                                    frame.stack[s_len - 2] = JavaValue::Int(a.min(b));
                                    frame.stack.pop();
                                    pc += 1;
                                    exec_guard.val += 1;
                                } else {
                                    hit_fallback = true;
                                    break;
                                }
                            }
                            CompactOp::MathAbsI => {
                                let s_len = frame.stack.len();
                                if s_len < 1 {
                                    hit_fallback = true;
                                    break;
                                }
                                if let JavaValue::Int(a) = frame.stack[s_len - 1] {
                                    frame.stack[s_len - 1] = JavaValue::Int(a.wrapping_abs());
                                    pc += 1;
                                    exec_guard.val += 1;
                                } else {
                                    hit_fallback = true;
                                    break;
                                }
                            }
                            CompactOp::GetStatic(fidx) => {
                                let Some(fref) = field_refs.get(fidx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                if let Some(slot) = fref.cached_static_slot() {
                                    if let Some(val) = class_loader.get_static_slot(slot) {
                                        frame.push(val);
                                        pc += 1;
                                        exec_guard.val += 1;
                                        continue;
                                    }
                                }
                                if let Some(slot) = class_loader.resolve_static_slot(
                                    &fref.class_name,
                                    &fref.field_name,
                                    &fref.descriptor,
                                ) {
                                    fref.store_static_slot(slot);
                                    if let Some(val) = class_loader.get_static_slot(slot) {
                                        frame.push(val);
                                        pc += 1;
                                        exec_guard.val += 1;
                                        continue;
                                    }
                                }
                                hit_fallback = true;
                                break;
                            }
                            CompactOp::PutStatic(fidx) => {
                                let Some(fref) = field_refs.get(fidx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                let Some(val) = frame.stack.last().copied() else {
                                    hit_fallback = true;
                                    break;
                                };
                                if let Some(slot) = fref.cached_static_slot() {
                                    if class_loader.set_static_slot(slot, val) {
                                        frame.stack.pop();
                                        pc += 1;
                                        exec_guard.val += 1;
                                        continue;
                                    }
                                }
                                if let Some(slot) = class_loader.resolve_static_slot(
                                    &fref.class_name,
                                    &fref.field_name,
                                    &fref.descriptor,
                                ) {
                                    fref.store_static_slot(slot);
                                    if class_loader.set_static_slot(slot, val) {
                                        frame.stack.pop();
                                        pc += 1;
                                        exec_guard.val += 1;
                                        continue;
                                    }
                                }
                                hit_fallback = true;
                                break;
                            }
                            CompactOp::ALoad0GetField(fidx) => {
                                let Some(fref) = field_refs.get(fidx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                let JavaValue::Object(Some(obj_ref)) = frame.get_local(0) else {
                                    hit_fallback = true;
                                    break;
                                };
                                let slot_opt = match fref.cached_slot() {
                                    Some(s) => s,
                                    None => {
                                        let s = class_loader.resolve_field_slot(
                                            &fref.class_name,
                                            &fref.field_name,
                                            &fref.descriptor,
                                        );
                                        fref.store_slot(s);
                                        s
                                    }
                                };
                                if let Some(slot) = slot_opt {
                                    if let Some(v) = heap.get_field_slot(obj_ref, slot) {
                                        frame.push(v);
                                        pc += 2;
                                        exec_guard.val += 2;
                                        continue;
                                    }
                                }
                                hit_fallback = true;
                                break;
                            }
                            CompactOp::ILoadIALoad(lidx) => {
                                let JavaValue::Int(idx) = frame.get_local(lidx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                if idx < 0 {
                                    hit_fallback = true;
                                    break;
                                }
                                let Some(top) = frame.stack.last_mut() else {
                                    hit_fallback = true;
                                    break;
                                };
                                let JavaValue::Object(Some(arr_ref)) = *top else {
                                    hit_fallback = true;
                                    break;
                                };
                                let Some(crate::heap::object::ObjectData::Array(
                                    ArrayData::Int(v),
                                )) = heap.get(arr_ref)
                                else {
                                    hit_fallback = true;
                                    break;
                                };
                                let Some(&val) = v.get(idx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                *top = JavaValue::Int(val);
                                pc += 2;
                                exec_guard.val += 2;
                            }
                            CompactOp::ILoadBALoad(lidx) => {
                                let JavaValue::Int(idx) = frame.get_local(lidx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                if idx < 0 {
                                    hit_fallback = true;
                                    break;
                                }
                                let Some(top) = frame.stack.last_mut() else {
                                    hit_fallback = true;
                                    break;
                                };
                                let JavaValue::Object(Some(arr_ref)) = *top else {
                                    hit_fallback = true;
                                    break;
                                };
                                let Some(crate::heap::object::ObjectData::Array(
                                    ArrayData::Byte(v),
                                )) = heap.get(arr_ref)
                                else {
                                    hit_fallback = true;
                                    break;
                                };
                                let Some(&val) = v.get(idx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                *top = JavaValue::Int(val as i32);
                                pc += 2;
                                exec_guard.val += 2;
                            }
                            CompactOp::GetField(fidx) => {
                                let Some(fref) = field_refs.get(fidx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                let Some(top) = frame.stack.last_mut() else {
                                    hit_fallback = true;
                                    break;
                                };
                                let JavaValue::Object(Some(obj_ref)) = *top else {
                                    hit_fallback = true;
                                    break;
                                };
                                let slot_opt = match fref.cached_slot() {
                                    Some(s) => s,
                                    None => {
                                        let s = class_loader.resolve_field_slot(
                                            &fref.class_name,
                                            &fref.field_name,
                                            &fref.descriptor,
                                        );
                                        fref.store_slot(s);
                                        s
                                    }
                                };
                                if let Some(slot) = slot_opt {
                                    if let Some(v) = heap.get_field_slot(obj_ref, slot) {
                                        *top = v;
                                        pc += 1;
                                        exec_guard.val += 1;
                                        continue;
                                    }
                                }
                                hit_fallback = true;
                                break;
                            }
                            CompactOp::PutField(fidx) => {
                                let s_len = frame.stack.len();
                                if s_len < 2 {
                                    hit_fallback = true;
                                    break;
                                }
                                let Some(fref) = field_refs.get(fidx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                let (JavaValue::Object(Some(obj_ref)), val) =
                                    (frame.stack[s_len - 2], frame.stack[s_len - 1])
                                else {
                                    hit_fallback = true;
                                    break;
                                };
                                let slot_opt = match fref.cached_slot() {
                                    Some(s) => s,
                                    None => {
                                        let s = class_loader.resolve_field_slot(
                                            &fref.class_name,
                                            &fref.field_name,
                                            &fref.descriptor,
                                        );
                                        fref.store_slot(s);
                                        s
                                    }
                                };
                                if let Some(slot) = slot_opt {
                                    if heap.set_field_slot(obj_ref, slot, val) {
                                        frame.stack.truncate(s_len - 2);
                                        pc += 1;
                                        exec_guard.val += 1;
                                        continue;
                                    }
                                }
                                hit_fallback = true;
                                break;
                            }
                        CompactOp::Nop => {
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::AConstNull => {
                            frame.push(JavaValue::NULL);
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::IConst(v) => {
                            frame.push(JavaValue::Int(v));
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::ILoad(i) | CompactOp::ALoad(i) => {
                            frame.push(frame.get_local(i as usize));
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::IStore(i) | CompactOp::AStore(i) => {
                            let Some(val) = frame.stack.pop() else {
                                hit_fallback = true;
                                break;
                            };
                            let idx = i as usize;
                            if let Some(slot) = frame.locals.get_mut(idx) {
                                *slot = val;
                            } else {
                                frame.set_local(idx, val);
                            }
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::Pop => {
                            if frame.stack.pop().is_none() {
                                hit_fallback = true;
                                break;
                            }
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::Dup => {
                            let Some(&v) = frame.stack.last() else {
                                hit_fallback = true;
                                break;
                            };
                            frame.push(v);
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::DupX1 => {
                            let s_len = frame.stack.len();
                            if s_len < 2 {
                                hit_fallback = true;
                                break;
                            }
                            let v1 = frame.stack[s_len - 1];
                            let v2 = frame.stack[s_len - 2];
                            frame.stack[s_len - 2] = v1;
                            frame.stack[s_len - 1] = v2;
                            frame.stack.push(v1);
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::Swap => {
                            let s_len = frame.stack.len();
                            if s_len < 2 {
                                hit_fallback = true;
                                break;
                            }
                            frame.stack.swap(s_len - 1, s_len - 2);
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::IAdd => compact_ibin!(a, b => a.wrapping_add(b)),
                        CompactOp::ISub => compact_ibin!(a, b => a.wrapping_sub(b)),
                        CompactOp::IMul => compact_ibin!(a, b => a.wrapping_mul(b)),
                        CompactOp::IDiv => {
                            let s_len = frame.stack.len();
                            if s_len < 2 {
                                hit_fallback = true;
                                break;
                            }
                            if let (JavaValue::Int(a), JavaValue::Int(b)) =
                                (frame.stack[s_len - 2], frame.stack[s_len - 1])
                            {
                                if b == 0 {
                                    hit_fallback = true;
                                    break;
                                }
                                frame.stack[s_len - 2] = JavaValue::Int(a.wrapping_div(b));
                                frame.stack.pop();
                                pc += 1;
                                exec_guard.val += 1;
                            } else {
                                hit_fallback = true;
                                break;
                            }
                        }
                        CompactOp::IRem => {
                            let s_len = frame.stack.len();
                            if s_len < 2 {
                                hit_fallback = true;
                                break;
                            }
                            if let (JavaValue::Int(a), JavaValue::Int(b)) =
                                (frame.stack[s_len - 2], frame.stack[s_len - 1])
                            {
                                if b == 0 {
                                    hit_fallback = true;
                                    break;
                                }
                                frame.stack[s_len - 2] = JavaValue::Int(a.wrapping_rem(b));
                                frame.stack.pop();
                                pc += 1;
                                exec_guard.val += 1;
                            } else {
                                hit_fallback = true;
                                break;
                            }
                        }
                        CompactOp::INeg => compact_iun!(a => a.wrapping_neg()),
                        CompactOp::IShl => compact_ibin!(a, b => a.wrapping_shl(b as u32)),
                        CompactOp::IShr => compact_ibin!(a, b => a.wrapping_shr(b as u32)),
                        CompactOp::IUShr => {
                            compact_ibin!(a, b => (a as u32).wrapping_shr(b as u32) as i32)
                        }
                        CompactOp::IAnd => compact_ibin!(a, b => a & b),
                        CompactOp::IOr => compact_ibin!(a, b => a | b),
                        CompactOp::IXor => compact_ibin!(a, b => a ^ b),
                        CompactOp::IInc(idx, delta) => {
                            let Some(JavaValue::Int(cur)) = frame.locals.get_mut(idx as usize)
                            else {
                                hit_fallback = true;
                                break;
                            };
                            *cur = cur.wrapping_add(delta as i32);
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::I2B => compact_iun!(a => (a as i8) as i32),
                        CompactOp::I2C => compact_iun!(a => (a as u16) as i32),
                        CompactOp::I2S => compact_iun!(a => (a as i16) as i32),
                        CompactOp::ArrayLength => {
                            let Some(JavaValue::Object(Some(arr_ref))) = frame.stack.last().copied() else {
                                hit_fallback = true;
                                break;
                            };
                            let Some(crate::heap::object::ObjectData::Array(arr)) = heap.get(arr_ref) else {
                                hit_fallback = true;
                                break;
                            };
                            let len = arr.len() as i32;
                            let _ = frame.stack.pop();
                            frame.push(JavaValue::Int(len));
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::IALoad
                        | CompactOp::BALoad
                        | CompactOp::CALoad
                        | CompactOp::SALoad => {
                            let [.., slot, idx_val] = frame.stack.as_mut_slice() else {
                                hit_fallback = true;
                                break;
                            };
                            let (JavaValue::Object(Some(arr_ref)), JavaValue::Int(idx)) =
                                (*slot, *idx_val)
                            else {
                                hit_fallback = true;
                                break;
                            };
                            if idx < 0 {
                                hit_fallback = true;
                                break;
                            }
                            let Some(crate::heap::object::ObjectData::Array(arr)) = heap.get(arr_ref) else {
                                hit_fallback = true;
                                break;
                            };
                            let ui = idx as usize;
                            let val = match arr {
                                ArrayData::Int(v) => v.get(ui).copied(),
                                ArrayData::Byte(v) => v.get(ui).copied().map(|b| b as i32),
                                ArrayData::Boolean(v) => v.get(ui).copied().map(|b| if b { 1 } else { 0 }),
                                ArrayData::Char(v) => v.get(ui).copied().map(|c| c as i32),
                                ArrayData::Short(v) => v.get(ui).copied().map(|s| s as i32),
                                _ => {
                                    hit_fallback = true;
                                    break;
                                }
                            };
                            let Some(v) = val else {
                                hit_fallback = true;
                                break;
                            };
                            *slot = JavaValue::Int(v);
                            frame.stack.pop();
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::IAStore
                        | CompactOp::BAStore
                        | CompactOp::CAStore
                        | CompactOp::SAStore => {
                            let s_len = frame.stack.len();
                            if s_len < 3 {
                                hit_fallback = true;
                                break;
                            }
                            let (
                                JavaValue::Object(Some(arr_ref)),
                                JavaValue::Int(idx),
                                JavaValue::Int(val),
                            ) = (
                                frame.stack[s_len - 3],
                                frame.stack[s_len - 2],
                                frame.stack[s_len - 1],
                            )
                            else {
                                hit_fallback = true;
                                break;
                            };
                            if idx < 0 {
                                hit_fallback = true;
                                break;
                            }
                            let Some(crate::heap::object::ObjectData::Array(arr)) = heap.get_mut(arr_ref) else {
                                hit_fallback = true;
                                break;
                            };
                            let ui = idx as usize;
                            let ok = match arr {
                                ArrayData::Int(v) => v.get_mut(ui).map(|e| *e = val).is_some(),
                                ArrayData::Byte(v) => v.get_mut(ui).map(|e| *e = val as i8).is_some(),
                                ArrayData::Boolean(v) => v.get_mut(ui).map(|e| *e = (val & 1) != 0).is_some(),
                                ArrayData::Char(v) => v.get_mut(ui).map(|e| *e = val as u16).is_some(),
                                ArrayData::Short(v) => v.get_mut(ui).map(|e| *e = val as i16).is_some(),
                                _ => false,
                            };
                            if !ok {
                                hit_fallback = true;
                                break;
                            }
                            frame.stack.truncate(s_len - 3);
                            pc += 1;
                            exec_guard.val += 1;
                        }
                        CompactOp::Goto(t) => {
                            exec_guard.val += 1;
                            let target = t as usize;
                            if O::ENABLED {
                                observer.on_edge(frame.method_id, pc as u32, target as u32);
                                frame.prev_pc = target as u32;
                            }
                            if let Some(res) = Self::branch_to(frame, pc, target) {
                                return res;
                            }
                            pc = target;
                        }
                        CompactOp::IfEq(t)
                        | CompactOp::IfNe(t)
                        | CompactOp::IfLt(t)
                        | CompactOp::IfGe(t)
                        | CompactOp::IfGt(t)
                        | CompactOp::IfLe(t) => {
                            let Some(JavaValue::Int(a)) = frame.stack.last().copied() else {
                                hit_fallback = true;
                                break;
                            };
                            frame.stack.pop();
                            exec_guard.val += 1;
                            let take = match op {
                                CompactOp::IfEq(_) => a == 0,
                                CompactOp::IfNe(_) => a != 0,
                                CompactOp::IfLt(_) => a < 0,
                                CompactOp::IfGe(_) => a >= 0,
                                CompactOp::IfGt(_) => a > 0,
                                _ => a <= 0,
                            };
                            if take {
                                let target = t as usize;
                                if O::ENABLED {
                                    observer.on_edge(frame.method_id, pc as u32, target as u32);
                                    frame.prev_pc = target as u32;
                                }
                                if let Some(res) = Self::branch_to(frame, pc, target) {
                                    return res;
                                }
                                pc = target;
                            } else {
                                if O::ENABLED {
                                    observer.on_edge(frame.method_id, pc as u32, (pc + 1) as u32);
                                    frame.prev_pc = (pc + 1) as u32;
                                }
                                pc += 1;
                            }
                        }
                        CompactOp::IfICmpEq(t)
                        | CompactOp::IfICmpNe(t)
                        | CompactOp::IfICmpLt(t)
                        | CompactOp::IfICmpGe(t)
                        | CompactOp::IfICmpGt(t)
                        | CompactOp::IfICmpLe(t) => {
                            let s_len = frame.stack.len();
                            if s_len < 2 {
                                hit_fallback = true;
                                break;
                            }
                            let (JavaValue::Int(a), JavaValue::Int(b)) =
                                (frame.stack[s_len - 2], frame.stack[s_len - 1])
                            else {
                                hit_fallback = true;
                                break;
                            };
                            frame.stack.truncate(s_len - 2);
                            exec_guard.val += 1;
                            let take = match op {
                                CompactOp::IfICmpEq(_) => a == b,
                                CompactOp::IfICmpNe(_) => a != b,
                                CompactOp::IfICmpLt(_) => a < b,
                                CompactOp::IfICmpGe(_) => a >= b,
                                CompactOp::IfICmpGt(_) => a > b,
                                _ => a <= b,
                            };
                            if take {
                                let target = t as usize;
                                if O::ENABLED {
                                    observer.on_edge(frame.method_id, pc as u32, target as u32);
                                    frame.prev_pc = target as u32;
                                }
                                if let Some(res) = Self::branch_to(frame, pc, target) {
                                    return res;
                                }
                                pc = target;
                            } else {
                                if O::ENABLED {
                                    observer.on_edge(frame.method_id, pc as u32, (pc + 1) as u32);
                                    frame.prev_pc = (pc + 1) as u32;
                                }
                                pc += 1;
                            }
                        }
                        CompactOp::IfNull(t) | CompactOp::IfNonNull(t) => {
                            let Some(JavaValue::Object(r)) = frame.stack.last().copied() else {
                                hit_fallback = true;
                                break;
                            };
                            frame.stack.pop();
                            exec_guard.val += 1;
                            let take = match op {
                                CompactOp::IfNull(_) => r.is_none(),
                                _ => r.is_some(),
                            };
                            if take {
                                let target = t as usize;
                                if O::ENABLED {
                                    observer.on_edge(frame.method_id, pc as u32, target as u32);
                                    frame.prev_pc = target as u32;
                                }
                                if let Some(res) = Self::branch_to(frame, pc, target) {
                                    return res;
                                }
                                pc = target;
                            } else {
                                if O::ENABLED {
                                    observer.on_edge(frame.method_id, pc as u32, (pc + 1) as u32);
                                    frame.prev_pc = (pc + 1) as u32;
                                }
                                pc += 1;
                            }
                        }
                    }
                }
                if let Some(ret_val_opt) = fast_return {
                    if let Some(popped) = thread.call_stack.pop() {
                        thread.recycle_frame(popped);
                    }
                    if let Some(ret_val) = ret_val_opt {
                        if let Some(caller) = thread.call_stack.last_mut() {
                            caller.stack.push(ret_val);
                        }
                    }
                    continue;
                }
                if !hit_fallback {
                    frame.pc = pc;
                    continue;
                }
                frame.pc = pc + 1;
            } else {
                frame.pc = pc + 1;
            }

            let Some(instr) = arc_instrs.get(pc) else {
                return StepResult::Error(format!("Bytecode PC {} out of bounds", pc));
            };
            exec_guard.val += 1;

            match Self::step_slow_instruction(
                thread,
                class_loader,
                heap,
                observer,
                native_handler,
                instr,
                pc,
            ) {
                StepResult::Continue => {}
                other => return other,
            }
        }

        StepResult::QuantumYield
    }

    pub fn check_object_is_instance(
        heap: &Heap,
        class_loader: &ClassLoader,
        id: ObjectId,
        target_class: &str,
    ) -> bool {
        match heap.get(id) {
            Some(crate::heap::object::ObjectData::Instance(inst)) => {
                class_loader.is_instance_of(&inst.class_name, target_class)
            }
            Some(crate::heap::object::ObjectData::String(_)) => {
                class_loader.is_instance_of("java/lang/String", target_class)
            }
            Some(crate::heap::object::ObjectData::Array(arr)) => {
                let fallback_desc = match arr {
                    ArrayData::Boolean(_) => "[Z",
                    ArrayData::Byte(_) => "[B",
                    ArrayData::Char(_) => "[C",
                    ArrayData::Short(_) => "[S",
                    ArrayData::Int(_) => "[I",
                    ArrayData::Long(_) => "[J",
                    ArrayData::Float(_) => "[F",
                    ArrayData::Double(_) => "[D",
                    ArrayData::Reference(_) => "[Ljava/lang/Object;",
                };
                let arr_desc = heap.get_array_descriptor(id).unwrap_or(fallback_desc);
                class_loader.is_array_assignable_to(arr_desc, target_class)
            }
            None => false,
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn alloc_multi_array(heap: &mut Heap, cls: &str, dims: &[usize]) -> ObjectId {
        if dims.is_empty() {
            return heap.alloc_array(ArrayData::Reference(Vec::new()));
        }
        let norm_cls = cls.replace('.', "/");
        let total_dims = norm_cls.bytes().take_while(|&b| b == b'[').count();
        Self::alloc_multi_array_inner(heap, &norm_cls, total_dims, total_dims, dims)
    }

    fn alloc_multi_array_inner(
        heap: &mut Heap,
        cls: &str,
        total_dims: usize,
        remaining_depth: usize,
        dims: &[usize],
    ) -> ObjectId {
        let len = dims[0].min(1024 * 1024);
        let prefix_skip = total_dims.saturating_sub(remaining_depth);
        let level_desc = if prefix_skip < cls.len() {
            cls[prefix_skip..].to_string()
        } else {
            "[Ljava/lang/Object;".to_string()
        };
        if dims.len() == 1 {
            if remaining_depth > 1 {
                let refs = vec![None; len];
                heap.alloc_array_typed(ArrayData::Reference(refs), level_desc)
            } else {
                let elem_char = cls.trim_start_matches('[').chars().next().unwrap_or('L');
                let arr_data = match elem_char {
                    'Z' => ArrayData::Boolean(vec![false; len]),
                    'B' => ArrayData::Byte(vec![0; len]),
                    'C' => ArrayData::Char(vec![0; len]),
                    'S' => ArrayData::Short(vec![0; len]),
                    'I' => ArrayData::Int(vec![0; len]),
                    'J' => ArrayData::Long(vec![0; len]),
                    'F' => ArrayData::Float(vec![0.0; len]),
                    'D' => ArrayData::Double(vec![0.0; len]),
                    _ => ArrayData::Reference(vec![None; len]),
                };
                heap.alloc_array_typed(arr_data, level_desc)
            }
        } else {
            let mut refs = Vec::with_capacity(len);
            for _ in 0..len {
                let sub = Self::alloc_multi_array_inner(
                    heap,
                    cls,
                    total_dims,
                    remaining_depth.saturating_sub(1),
                    &dims[1..],
                );
                refs.push(Some(sub));
            }
            heap.alloc_array_typed(ArrayData::Reference(refs), level_desc)
        }
    }

    /// Two-pass `<clinit>` preparation without mutating any frame PC.
    ///
    /// Pass 1 validates the entire superclass hierarchy for `Erroneous` or foreign
    /// `BeingInitialized` states before Pass 2 mutates any `ClassInitState`.
    pub fn prepare_clinit_frames(
        owner_tid: u32,
        class_loader: &mut ClassLoader,
        class_name: &str,
    ) -> ClinitPrep {
        use crate::vm::class_loader::ClassInitState;

        let normalized = class_name.replace('.', "/");
        match class_loader.get_init_state(&normalized) {
            ClassInitState::Initialized => return ClinitPrep::Ready,
            ClassInitState::Erroneous => return ClinitPrep::Erroneous,
            ClassInitState::BeingInitialized(owner) if owner == owner_tid => {
                return ClinitPrep::Ready;
            }
            ClassInitState::BeingInitialized(_) => return ClinitPrep::YieldWait,
            ClassInitState::Uninitialized => {}
        }

        // Build hierarchy chain from base (Object -> SuperClass -> Class) with cycle guard
        let mut hierarchy = Vec::new();
        let mut visited = std::collections::HashSet::new();
        let mut curr = Some(normalized);
        while let Some(cls_name) = curr {
            if !visited.insert(cls_name.clone()) {
                break;
            }
            hierarchy.push(cls_name.clone());
            if let Some(cls) = class_loader.get_class(&cls_name) {
                curr = cls.super_class.clone();
            } else {
                curr = None;
            }
        }
        hierarchy.reverse();

        // Pass 1: Read-only hierarchy validation (prevents partial BeingInitialized orphans)
        let mut pending_init = Vec::new();
        for cls_name in &hierarchy {
            match class_loader.get_init_state(cls_name) {
                ClassInitState::Initialized => {}
                ClassInitState::Erroneous => return ClinitPrep::Erroneous,
                ClassInitState::BeingInitialized(owner) if owner == owner_tid => {}
                ClassInitState::BeingInitialized(_) => return ClinitPrep::YieldWait,
                ClassInitState::Uninitialized => pending_init.push(cls_name.clone()),
            }
        }

        // Pass 2: Atomically transition uninitialized classes and gather <clinit> frames
        let mut clinit_methods = Vec::new();
        for cls_name in &pending_init {
            if let Some(m) = class_loader
                .predecoded_methods
                .get(&(cls_name.clone(), "<clinit>".to_string(), "()V".to_string()))
                .cloned()
            {
                class_loader.mark_being_initialized(cls_name, owner_tid);
                clinit_methods.push((cls_name.clone(), m));
            } else {
                class_loader.mark_initialized(cls_name);
            }
        }

        if clinit_methods.is_empty() {
            return ClinitPrep::Ready;
        }

        let frames = clinit_methods
            .into_iter()
            .rev()
            .map(|(cls_name, method)| {
                Frame::new(
                    cls_name,
                    "<clinit>".to_string(),
                    "()V".to_string(),
                    Arc::clone(&method.instructions),
                    method.max_locals,
                    method.max_stack,
                    method.exception_table.clone(),
                    Arc::clone(&method.pc_map),
                )
                .with_method_id(method.method_id)
            })
            .collect();

        ClinitPrep::Frames(frames)
    }

    #[cold]
    #[inline(never)]
    pub(super) fn check_and_trigger_clinit(
        thread: &mut GreenThread,
        class_loader: &mut ClassLoader,
        class_name: &str,
    ) -> ClinitAction {
        match Self::prepare_clinit_frames(thread.id.0, class_loader, class_name) {
            ClinitPrep::Ready => ClinitAction::Proceed,
            ClinitPrep::Erroneous => ClinitAction::Erroneous,
            ClinitPrep::YieldWait => {
                if let Some(current_frame) = thread.call_stack.last_mut() {
                    if current_frame.pc > 0 {
                        current_frame.pc -= 1;
                    }
                }
                ClinitAction::YieldWait
            }
            ClinitPrep::Frames(frames) => {
                // Rewind current frame PC so the triggering instruction re-runs once `<clinit>` completes
                if let Some(current_frame) = thread.call_stack.last_mut() {
                    if current_frame.pc > 0 {
                        current_frame.pc -= 1;
                    }
                }
                thread.call_stack.extend(frames);
                ClinitAction::PushedFrames
            }
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn throw_npe_observed<O: ExecutionObserver>(
        thread: &mut GreenThread,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        observer: &mut O,
    ) -> StepResult {
        let (loc, cur_inst) = if let Some(f) = thread.call_stack.last() {
            let cur = f.pc.saturating_sub(1);
            let inst_str = f
                .instructions
                .get(cur)
                .map(|i| format!("{:?}", i))
                .unwrap_or_else(|| "unknown".to_string());
            (
                format!("{}.{}{} (pc={})", f.class_name, f.method_name, f.descriptor, cur),
                inst_str,
            )
        } else {
            ("unknown".to_string(), "unknown".to_string())
        };
        let msg = format!("Null pointer dereference during {} at {}", cur_inst, loc);
        let id = heap.alloc_instance("java/lang/NullPointerException");
        let msg_id = heap.alloc_string(&msg);
        heap.set_field(id, "detailMessage", JavaValue::Object(Some(msg_id)));
        Self::handle_athrow_observed(thread, heap, class_loader, id, observer)
    }

    #[cold]
    #[inline(never)]
    pub(super) fn throw_aiobe_observed<O: ExecutionObserver>(
        thread: &mut GreenThread,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        observer: &mut O,
    ) -> StepResult {
        let (loc, cur_inst) = if let Some(f) = thread.call_stack.last() {
            let cur = f.pc.saturating_sub(1);
            let inst_str = f
                .instructions
                .get(cur)
                .map(|i| format!("{:?}", i))
                .unwrap_or_else(|| "unknown".to_string());
            (
                format!("{}.{}{} (pc={})", f.class_name, f.method_name, f.descriptor, cur),
                inst_str,
            )
        } else {
            ("unknown".to_string(), "unknown".to_string())
        };
        let msg = format!("Array index out of bounds during {} at {}", cur_inst, loc);
        let id = heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
        let msg_id = heap.alloc_string(&msg);
        heap.set_field(id, "detailMessage", JavaValue::Object(Some(msg_id)));
        Self::handle_athrow_observed(thread, heap, class_loader, id, observer)
    }

    #[cold]
    #[inline(never)]
    pub(super) fn throw_arithmetic_observed<O: ExecutionObserver>(
        thread: &mut GreenThread,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        observer: &mut O,
    ) -> StepResult {
        let (loc, cur_inst) = if let Some(f) = thread.call_stack.last() {
            let cur = f.pc.saturating_sub(1);
            let inst_str = f
                .instructions
                .get(cur)
                .map(|i| format!("{:?}", i))
                .unwrap_or_else(|| "unknown".to_string());
            (
                format!("{}.{}{} (pc={})", f.class_name, f.method_name, f.descriptor, cur),
                inst_str,
            )
        } else {
            ("unknown".to_string(), "unknown".to_string())
        };
        let msg = format!("/ by zero during {} at {}", cur_inst, loc);
        let id = heap.alloc_instance("java/lang/ArithmeticException");
        let msg_id = heap.alloc_string(&msg);
        heap.set_field(id, "detailMessage", JavaValue::Object(Some(msg_id)));
        Self::handle_athrow_observed(thread, heap, class_loader, id, observer)
    }

    #[inline]
    pub fn branch_to(frame: &mut Frame, cur_pc: usize, target: usize) -> Option<StepResult> {
        frame.pc = target;
        if target <= cur_pc {
            if frame.last_loop_target == target {
                frame.loop_iteration_count += 1;
                if frame.loop_iteration_count >= 50_000 {
                    frame.loop_iteration_count = 0;
                    return Some(StepResult::Yield);
                }
            } else {
                frame.last_loop_target = target;
                frame.loop_iteration_count = 1;
            }
        } else {
            frame.loop_iteration_count = 0;
        }
        None
    }

    #[inline]
    pub fn handle_athrow(
        thread: &mut GreenThread,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        exc_id: ObjectId,
    ) -> StepResult {
        let mut noop = NoopObserver;
        Self::handle_athrow_observed(thread, heap, class_loader, exc_id, &mut noop)
    }

    #[cold]
    #[inline(never)]
    pub fn handle_athrow_observed<O: ExecutionObserver>(
        thread: &mut GreenThread,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        exc_id: ObjectId,
        observer: &mut O,
    ) -> StepResult {
        let (exc_name, exc_msg) =
            if let Some(crate::heap::object::ObjectData::Instance(i)) = heap.get(exc_id) {
                let msg = i.fields.get("detailMessage").and_then(|v| {
                    if let JavaValue::Object(Some(sid)) = v {
                        heap.get_string_utf8(*sid)
                    } else {
                        None
                    }
                });
                (i.class_name.clone(), msg)
            } else {
                ("UnknownException".to_string(), None)
            };

        let (throw_class, throw_method, throw_desc, throw_pc) =
            if let Some(f) = thread.call_stack.last() {
                (
                    f.class_name.clone(),
                    f.method_name.clone(),
                    f.descriptor.clone(),
                    f.pc.saturating_sub(1),
                )
            } else {
                (String::new(), String::new(), String::new(), 0)
            };

        thread.exceptions_thrown += 1;

        let stack_trace: Vec<String> = thread
            .call_stack
            .iter()
            .rev()
            .map(|f| {
                let cur = f.pc.saturating_sub(1);
                let inst = f
                    .instructions
                    .get(cur)
                    .map(|i| format!("{:?}", i))
                    .unwrap_or_else(|| "none".to_string());
                format!(
                    "  at {}.{}{} (pc={}, instr={})",
                    f.class_name, f.method_name, f.descriptor, cur, inst
                )
            })
            .collect();

        // Phase 1: Search for an exception handler across the call stack
        let mut target_frame_idx = None;
        let mut target_handler_idx = None;

        for (frame_idx, frame) in thread.call_stack.iter().enumerate().rev() {
            let cur_instr = frame.pc.saturating_sub(1);
            for entry in &frame.exception_table {
                let start_idx = frame.pc_map.get(&entry.start_pc).copied();
                let end_idx = frame
                    .pc_map
                    .get(&entry.end_pc)
                    .copied()
                    .unwrap_or(frame.instructions.len());

                if let Some(s_idx) = start_idx {
                    if cur_instr < s_idx || cur_instr >= end_idx {
                        continue;
                    }
                } else {
                    continue;
                }

                let type_matches = match (&entry.catch_class, entry.catch_type) {
                    (None, 0) => true, // catch_type == 0 catches everything (finally)
                    (None, _) => false, // invalid non-zero catch_type never acts as finally
                    (Some(name), _) => class_loader.is_instance_of(&exc_name, name),
                };
                if type_matches {
                    if let Some(&h_idx) = frame.pc_map.get(&entry.handler_pc) {
                        target_frame_idx = Some(frame_idx);
                        target_handler_idx = Some(h_idx);
                        break;
                    }
                }
            }
            if target_frame_idx.is_some() {
                break;
            }
        }

        // Phase 2: If a catch block was found, unwind directly to it
        if let (Some(target_f_idx), Some(handler_idx)) = (target_frame_idx, target_handler_idx) {
            while thread.call_stack.len() > target_f_idx + 1 {
                if let Some(frame) = thread.call_stack.pop() {
                    if frame.method_name == "<clinit>" {
                        class_loader.mark_erroneous(&frame.class_name);
                    }
                    if let Some(m) = frame.sync_monitor {
                        thread.pending_monitor_releases.push(m);
                    }
                }
            }
            if let Some(frame) = thread.call_stack.last_mut() {
                thread.exceptions_caught += 1;
                thread.caught_exception_classes.insert(exc_name.clone());
                let is_critical = exc_name == "java/lang/NullPointerException"
                    || exc_name == "java/lang/NoClassDefFoundError"
                    || exc_name == "java/lang/ClassNotFoundException"
                    || exc_name == "java/lang/NoSuchMethodError"
                    || exc_name == "java/lang/NoSuchFieldError"
                    || exc_name == "java/lang/ArrayIndexOutOfBoundsException"
                    || exc_name == "java/lang/IndexOutOfBoundsException"
                    || exc_name == "java/lang/StringIndexOutOfBoundsException"
                    || exc_name == "java/lang/ArrayStoreException"
                    || exc_name == "java/lang/ArithmeticException"
                    || exc_name == "java/lang/ClassCastException"
                    || exc_name == "java/lang/IllegalStateException"
                    || exc_name == "java/lang/OutOfMemoryError"
                    || exc_name == "java/lang/SecurityException"
                    || exc_name == "java/lang/VerifyError"
                    || exc_name == "java/lang/LinkageError";
                if is_critical {
                    thread.critical_exceptions_caught += 1;
                    if std::env::var_os("J2ME_LOG_CRIT_EXC").is_some() {
                        eprintln!("[CRIT_EXC] Caught {} msg={:?} at {}.{}:{} in thread {}", exc_name, exc_msg, throw_class, throw_method, throw_pc, thread.name);
                    }
                }
                if O::ENABLED {
                    let throw_loc = format!(
                        "{}.{}{} (pc={})",
                        throw_class, throw_method, throw_desc, throw_pc
                    );
                    let catch_loc = format!(
                        "{}.{}{} (pc={})",
                        frame.class_name, frame.method_name, frame.descriptor, handler_idx
                    );
                    observer.on_exception(
                        true,
                        &exc_name,
                        exc_msg.as_deref(),
                        &throw_loc,
                        Some(&catch_loc),
                    );
                }
                thread.last_exception_event = Some(ExceptionEvent {
                    exception_class: exc_name,
                    message: exc_msg,
                    thread_name: thread.name.clone(),
                    class_name: throw_class,
                    method_name: throw_method,
                    descriptor: throw_desc,
                    pc: throw_pc,
                    caught: true,
                    stack_trace,
                });
                frame.stack.clear();
                frame.push(JavaValue::Object(Some(exc_id)));
                frame.pc = handler_idx;
                if !thread.pending_monitor_releases.is_empty() {
                    return StepResult::Yield;
                }
                return StepResult::Continue;
            }
        }

        // Phase 3: No catch handler in entire call stack - mark any failing `<clinit>` as Erroneous
        for f in &thread.call_stack {
            if f.method_name == "<clinit>" {
                class_loader.mark_erroneous(&f.class_name);
            }
        }
        thread.exceptions_uncaught += 1;
        if O::ENABLED {
            let throw_loc = format!(
                "{}.{}{} (pc={})",
                throw_class, throw_method, throw_desc, throw_pc
            );
            observer.on_exception(
                false,
                &exc_name,
                exc_msg.as_deref(),
                &throw_loc,
                None,
            );
        }
        let signature = format!("{}.{}{} pc={} [{}]", throw_class, throw_method, throw_desc, throw_pc, exc_name);
        thread.last_exception_event = Some(ExceptionEvent {
            exception_class: exc_name.clone(),
            message: exc_msg,
            thread_name: thread.name.clone(),
            class_name: throw_class,
            method_name: throw_method,
            descriptor: throw_desc,
            pc: throw_pc,
            caught: false,
            stack_trace: stack_trace.clone(),
        });

        if !thread.strict_mode && thread.call_stack.len() > 1 {
            thread.auto_healing_count += 1;
            thread.last_auto_healing_signature = Some(signature);
            if let Some(ref ev) = thread.last_exception_event {
                thread.auto_healing_events.push(ev.clone());
            }
            let Some(failing_frame) = thread.call_stack.pop() else {
                return StepResult::UnhandledException(exc_id);
            };
            if let Some(m) = failing_frame.sync_monitor {
                thread.pending_monitor_releases.push(m);
            }
            let ret_desc = if let Some(idx) = failing_frame.descriptor.rfind(')') {
                &failing_frame.descriptor[idx + 1..]
            } else {
                &failing_frame.descriptor[..]
            };
            if ret_desc != "V" {
                if let Some(parent_frame) = thread.call_stack.last_mut() {
                    parent_frame.push(JavaValue::default_for_descriptor(ret_desc));
                }
            }
            if !thread.pending_monitor_releases.is_empty() {
                StepResult::Yield
            } else {
                StepResult::Continue
            }
        } else {
            StepResult::UnhandledException(exc_id)
        }
    }
}

/// Out-of-line fast handler for 64-bit `long` ops and `Dup2` invoked only from `CompactOp::Fallback`.
/// Keeping this `#[inline(never)]` preserves the compact I-cache footprint of the pure-int `CompactOp`
/// loop (zero regression on `god_of_war`) while eliminating millions of full loop exits in Gameloft titles.
#[inline(never)]
fn try_exec_long_op(
    ins: &Instruction,
    stack: &mut Vec<JavaValue>,
    locals: &mut [JavaValue],
    class_loader: &mut ClassLoader,
) -> bool {
    match ins {
        Instruction::LConst(v) | Instruction::LdcLong(v) => {
            stack.push(JavaValue::Long(*v));
            true
        }
        Instruction::LLoad(idx) => {
            if let Some(&v) = locals.get(*idx as usize) {
                if matches!(v, JavaValue::Long(_)) {
                    stack.push(v);
                    return true;
                }
            }
            false
        }
        Instruction::LStore(idx) => {
            if let Some(JavaValue::Long(v)) = stack.last().copied() {
                if let Some(slot) = locals.get_mut(*idx as usize) {
                    stack.pop();
                    *slot = JavaValue::Long(v);
                    return true;
                }
            }
            false
        }
        Instruction::PutStatic {
            class_name,
            field_name,
            descriptor,
        } => {
            if class_loader.initialized_classes.contains(class_name.as_str()) {
                if let Some(val) = stack.pop() {
                    class_loader.set_static(class_name, field_name, descriptor, val);
                    return true;
                }
            }
            false
        }
        Instruction::I2L => {
            if let Some(top) = stack.last_mut() {
                if let JavaValue::Int(v) = *top {
                    *top = JavaValue::Long(v as i64);
                    return true;
                }
            }
            false
        }
        Instruction::L2I => {
            if let Some(top) = stack.last_mut() {
                if let JavaValue::Long(v) = *top {
                    *top = JavaValue::Int(v as i32);
                    return true;
                }
            }
            false
        }
        Instruction::LNeg => {
            if let Some(top) = stack.last_mut() {
                if let JavaValue::Long(v) = *top {
                    *top = JavaValue::Long(v.wrapping_neg());
                    return true;
                }
            }
            false
        }
        Instruction::LAdd => {
            let n = stack.len();
            if n >= 2 {
                if let (JavaValue::Long(a), JavaValue::Long(b)) = (stack[n - 2], stack[n - 1]) {
                    stack.pop();
                    stack[n - 2] = JavaValue::Long(a.wrapping_add(b));
                    return true;
                }
            }
            false
        }
        Instruction::LSub => {
            let n = stack.len();
            if n >= 2 {
                if let (JavaValue::Long(a), JavaValue::Long(b)) = (stack[n - 2], stack[n - 1]) {
                    stack.pop();
                    stack[n - 2] = JavaValue::Long(a.wrapping_sub(b));
                    return true;
                }
            }
            false
        }
        Instruction::LMul => {
            let n = stack.len();
            if n >= 2 {
                if let (JavaValue::Long(a), JavaValue::Long(b)) = (stack[n - 2], stack[n - 1]) {
                    stack.pop();
                    stack[n - 2] = JavaValue::Long(a.wrapping_mul(b));
                    return true;
                }
            }
            false
        }
        Instruction::LAnd => {
            let n = stack.len();
            if n >= 2 {
                if let (JavaValue::Long(a), JavaValue::Long(b)) = (stack[n - 2], stack[n - 1]) {
                    stack.pop();
                    stack[n - 2] = JavaValue::Long(a & b);
                    return true;
                }
            }
            false
        }
        Instruction::LOr => {
            let n = stack.len();
            if n >= 2 {
                if let (JavaValue::Long(a), JavaValue::Long(b)) = (stack[n - 2], stack[n - 1]) {
                    stack.pop();
                    stack[n - 2] = JavaValue::Long(a | b);
                    return true;
                }
            }
            false
        }
        Instruction::LXor => {
            let n = stack.len();
            if n >= 2 {
                if let (JavaValue::Long(a), JavaValue::Long(b)) = (stack[n - 2], stack[n - 1]) {
                    stack.pop();
                    stack[n - 2] = JavaValue::Long(a ^ b);
                    return true;
                }
            }
            false
        }
        Instruction::LShl => {
            let n = stack.len();
            if n >= 2 {
                if let (JavaValue::Long(a), JavaValue::Int(s)) = (stack[n - 2], stack[n - 1]) {
                    stack.pop();
                    stack[n - 2] = JavaValue::Long(a.wrapping_shl((s & 0x3F) as u32));
                    return true;
                }
            }
            false
        }
        Instruction::LShr => {
            let n = stack.len();
            if n >= 2 {
                if let (JavaValue::Long(a), JavaValue::Int(s)) = (stack[n - 2], stack[n - 1]) {
                    stack.pop();
                    stack[n - 2] = JavaValue::Long(a.wrapping_shr((s & 0x3F) as u32));
                    return true;
                }
            }
            false
        }
        Instruction::LUShr => {
            let n = stack.len();
            if n >= 2 {
                if let (JavaValue::Long(a), JavaValue::Int(s)) = (stack[n - 2], stack[n - 1]) {
                    stack.pop();
                    stack[n - 2] =
                        JavaValue::Long(((a as u64).wrapping_shr((s & 0x3F) as u32)) as i64);
                    return true;
                }
            }
            false
        }
        Instruction::LCmp => {
            let n = stack.len();
            if n >= 2 {
                if let (JavaValue::Long(a), JavaValue::Long(b)) = (stack[n - 2], stack[n - 1]) {
                    stack.pop();
                    let cmp = if a > b {
                        1
                    } else if a < b {
                        -1
                    } else {
                        0
                    };
                    stack[n - 2] = JavaValue::Int(cmp);
                    return true;
                }
            }
            false
        }
        Instruction::Dup2 => {
            if let Some(&top) = stack.last() {
                if matches!(top, JavaValue::Long(_) | JavaValue::Double(_)) {
                    stack.push(top);
                    return true;
                }
                let n = stack.len();
                if n >= 2 {
                    let a = stack[n - 2];
                    if !matches!(a, JavaValue::Long(_) | JavaValue::Double(_)) {
                        stack.push(a);
                        stack.push(top);
                        return true;
                    }
                }
            }
            false
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threads::green_thread::ThreadId;

    #[test]
    fn test_branch_to_loop_yield_preserves_loop_target_over_50k_iterations() {
        // Loop:
        // 0: IInc { index: 0, const_val: 1 }
        // 1: ILoad(0)
        // 2: IConst(60000) -> SiPush/LdcInt(60000)
        // 3: IfICmpLt(0)
        // 4: ILoad(0)
        // 5: IReturn
        let instructions = Arc::new(vec![
            Instruction::IInc {
                index: 0,
                const_val: 1,
            },
            Instruction::ILoad(0),
            Instruction::LdcInt(60_000),
            Instruction::IfICmpLt(0),
            Instruction::ILoad(0),
            Instruction::IReturn,
        ]);
        let mut frame = Frame::new(
            "Test".to_string(),
            "loop".to_string(),
            "()I".to_string(),
            instructions,
            2,
            4,
            Vec::new(),
            Arc::new(std::collections::HashMap::new()),
        );
        frame.set_local(0, JavaValue::Int(0));
        let mut thread = GreenThread::new(ThreadId(1), "main".to_string(), frame, None);
        let mut cl = ClassLoader::new();
        let mut heap = Heap::new();

        // Execute in slices until ThreadFinished
        let mut finished = false;
        for _ in 0..100 {
            let res = Interpreter::step_slice(&mut thread, &mut cl, &mut heap, 50_000);
            if matches!(res, StepResult::ThreadFinished) {
                finished = true;
                break;
            }
        }
        assert!(finished, "Loop should complete all 60,000 iterations");
        assert!(
            thread.instructions_executed >= 240_000,
            "Should execute at least 60,000 * 4 instructions, got {}",
            thread.instructions_executed
        );
    }

    #[test]
    fn test_div_by_zero_throws_arithmetic_exception_and_ldc_interns() {
        let instructions = Arc::new(vec![
            Instruction::LdcString("HELLO".to_string()),
            Instruction::LdcString("HELLO".to_string()),
            Instruction::IfACmpNe(5),
            Instruction::IConst(10),
            Instruction::IConst(0),
            Instruction::IDiv,
            Instruction::IReturn,
        ]);
        let frame = Frame::new(
            "Test".to_string(),
            "div".to_string(),
            "()I".to_string(),
            instructions,
            1,
            4,
            Vec::new(),
            Arc::new(std::collections::HashMap::new()),
        );
        let mut thread = GreenThread::new(ThreadId(1), "main".to_string(), frame, None);
        thread.strict_mode = true;
        let mut cl = ClassLoader::new();
        let mut heap = Heap::new();

        let res = Interpreter::step_slice(&mut thread, &mut cl, &mut heap, 100);
        match res {
            StepResult::UnhandledException(exc_id) => {
                let cls = heap
                    .get(exc_id)
                    .and_then(|o| o.as_instance())
                    .map(|i| i.class_name.as_str());
                assert_eq!(cls, Some("java/lang/ArithmeticException"));
            }
            other => panic!("Expected ArithmeticException, got {:?}", other),
        }
    }

    #[test]
    fn test_array_instanceof_and_checkcast_multidimensional() {
        let cl = ClassLoader::new();
        assert!(cl.is_array_assignable_to("[I", "[I"));
        assert!(!cl.is_array_assignable_to("[I", "[B"));
        assert!(cl.is_array_assignable_to("[[I", "[[I"));
        assert!(cl.is_array_assignable_to("[[I", "[Ljava/lang/Object;"));
        assert!(cl.is_array_assignable_to("[[I", "java/lang/Object"));
        assert!(!cl.is_array_assignable_to("[Ljava/lang/Object;", "[Ljava/lang/String;"));
        assert!(cl.is_array_assignable_to("[Ljava/lang/String;", "[Ljava/lang/Object;"));
    }

    #[test]
    fn test_synchronized_run_emits_thread_finished_and_releases_monitor() {
        let mut heap = Heap::new();
        let mon_id = heap.alloc_instance("java/lang/Object");
        let instructions = Arc::new(vec![Instruction::Return]);
        let mut frame = Frame::new(
            "Test".to_string(),
            "run".to_string(),
            "()V".to_string(),
            instructions,
            1,
            1,
            Vec::new(),
            Arc::new(std::collections::HashMap::new()),
        );
        frame.sync_monitor = Some(mon_id);
        let mut thread = GreenThread::new(ThreadId(1), "worker".to_string(), frame, None);
        let mut cl = ClassLoader::new();

        let res = Interpreter::step_slice(&mut thread, &mut cl, &mut heap, 10);
        assert!(matches!(res, StepResult::ThreadFinished));
        assert_eq!(thread.pending_monitor_releases, vec![mon_id]);
        assert_eq!(thread.state, ThreadState::Terminated);
    }

    #[test]
    fn test_strict_mode_empty_stack_ops_return_error_without_panic() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let bad_ops = vec![
            Instruction::IAdd,
            Instruction::LAdd,
            Instruction::FAdd,
            Instruction::DAdd,
            Instruction::INeg,
            Instruction::IShl,
            Instruction::I2L,
            Instruction::LCmp,
            Instruction::TableSwitch {
                default_target: 0,
                low: 0,
                high: 0,
                targets: vec![0],
            },
            Instruction::NewArray(10),
            Instruction::ANewArray("java/lang/Object".to_string()),
            Instruction::InstanceOf("java/lang/Object".to_string()),
        ];

        for op in bad_ops {
            let frame = Frame::new(
                "Malformed".to_string(),
                "bad".to_string(),
                "()V".to_string(),
                Arc::new(vec![op.clone(), Instruction::Return]),
                1,
                2,
                Vec::new(),
                Arc::new(std::collections::HashMap::new()),
            );
            let mut thread = GreenThread::new(ThreadId(1), "main".to_string(), frame, None);
            thread.strict_mode = true;
            let res = Interpreter::step_slice(&mut thread, &mut cl, &mut heap, 5);
            assert!(
                matches!(res, StepResult::Error(_)),
                "Expected StepResult::Error on empty stack for {:?}, got {:?}",
                op,
                res
            );
        }
    }
}
