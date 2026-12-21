use super::class_loader::{parse_param_count, ClassLoader};
use super::frame::Frame;
use super::instruction::Instruction;
use crate::heap::object::{ArrayData, Heap, ObjectId};
use crate::heap::value::JavaValue;
use crate::threads::green_thread::{ExceptionEvent, GreenThread, ThreadState};
use std::sync::Arc;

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
    NativeCall {
        class_name: String,
        method_name: String,
        descriptor: String,
        receiver: Option<ObjectId>,
        args: Vec<JavaValue>,
    },
    UnhandledException(ObjectId),
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClinitAction {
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
        macro_rules! pop_val {
            ($expr:expr) => {
                match $expr {
                    Ok(v) => v,
                    Err(e) => return StepResult::Error(e),
                }
            };
        }

        let mut cached_code: Option<(
            usize,
            usize,
            Arc<Vec<Instruction>>,
            Option<Arc<super::compact_code::CompactMethod>>,
        )> = None;

        macro_rules! ensure_clinit {
            ($cls:expr) => {
                match Self::check_and_trigger_clinit(thread, class_loader, $cls) {
                    ClinitAction::Proceed => {}
                    ClinitAction::PushedFrames => {
                        continue;
                    }
                    ClinitAction::YieldWait => {
                        thread.on_yield();
                        return StepResult::Yield;
                    }
                    ClinitAction::Erroneous => {
                        let exc = heap.alloc_instance("java/lang/NoClassDefFoundError");
                        return Self::handle_athrow_observed(
                            thread,
                            heap,
                            class_loader,
                            exc,
                            observer,
                        );
                    }
                }
            };
        }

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
                let compact = if !O::ENABLED {
                    Some(class_loader.get_or_compile_compact(&frame.instructions))
                } else {
                    None
                };
                cached_code = Some((stack_len, ptr, Arc::clone(&frame.instructions), compact));
            }
            let Some((_, _, arc_instrs, compact_opt)) = cached_code.as_ref() else {
                return StepResult::Error("Missing cached code".to_string());
            };

            // Fast 8-byte CompactOp inner loop (10× smaller L1 cache footprint than 80-byte Instruction).
            // Runs directly with `pc`, `frame`, and `exec_guard.val` in CPU registers.
            let mut pc = pc;
            if !O::ENABLED {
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
                    while exec_guard.val < max_instructions {
                        let Some(&op) = ops.get(pc) else {
                            break;
                        };
                        match op {
                            CompactOp::IReturn | CompactOp::Return => {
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
                                let s_len = frame.stack.len();
                                if s_len < 2 {
                                    hit_fallback = true;
                                    break;
                                }
                                let (JavaValue::Object(Some(arr_ref)), JavaValue::Int(idx)) =
                                    (frame.stack[s_len - 2], frame.stack[s_len - 1])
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
                                frame.stack.pop();
                                *frame.stack.last_mut().unwrap() = JavaValue::Int((b as u8) as i32);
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
                                let sv = class_loader.static_version;
                                if let Some(val) = fref.cached_static(sv) {
                                    frame.push(val);
                                    pc += 1;
                                    exec_guard.val += 1;
                                    continue;
                                }
                                if !fref.clinit_done.get() {
                                    if !class_loader.initialized_classes.contains(&fref.class_name) {
                                        hit_fallback = true;
                                        break;
                                    }
                                    fref.clinit_done.set(true);
                                }
                                let val = if let Some(v) = class_loader
                                    .static_fields
                                    .get(&fref.class_name)
                                    .and_then(|fields| fields.get(&fref.typed_key))
                                    .copied()
                                {
                                    v
                                } else {
                                    class_loader.get_static_with_heap(
                                        heap,
                                        &fref.class_name,
                                        &fref.field_name,
                                        &fref.descriptor,
                                    )
                                };
                                fref.store_static(class_loader.static_version, val);
                                frame.push(val);
                                pc += 1;
                                exec_guard.val += 1;
                            }
                            CompactOp::GetField(fidx) => {
                                let Some(fref) = field_refs.get(fidx as usize) else {
                                    hit_fallback = true;
                                    break;
                                };
                                let Some(JavaValue::Object(Some(obj_ref))) =
                                    frame.stack.last().copied()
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
                                    if let Some(v) = heap.get_field_slot(obj_ref, slot) {
                                        *frame.stack.last_mut().unwrap() = v;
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
                            let s_len = frame.stack.len();
                            if s_len < 2 {
                                hit_fallback = true;
                                break;
                            }
                            let (JavaValue::Object(Some(arr_ref)), JavaValue::Int(idx)) =
                                (frame.stack[s_len - 2], frame.stack[s_len - 1])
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
                            frame.stack.pop();
                            *frame.stack.last_mut().unwrap() = JavaValue::Int(v);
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
                                if let Some(res) = Self::branch_to(frame, pc, target) {
                                    return res;
                                }
                                pc = target;
                            } else {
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
                                if let Some(res) = Self::branch_to(frame, pc, target) {
                                    return res;
                                }
                                pc = target;
                            } else {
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
                                if let Some(res) = Self::branch_to(frame, pc, target) {
                                    return res;
                                }
                                pc = target;
                            } else {
                                pc += 1;
                            }
                        }
                    }
                }
                    if !hit_fallback {
                        frame.pc = pc;
                        continue;
                    }
                    frame.pc = pc + 1;
                } else {
                    frame.pc = pc + 1;
                }
            } else {
                frame.pc = pc + 1;
            }

            let Some(instr) = arc_instrs.get(pc) else {
                return StepResult::Error(format!("Bytecode PC {} out of bounds", pc));
            };
            exec_guard.val += 1;

            let cur_pc = pc;
            if O::ENABLED {
                if !matches!(
                    instr,
                    Instruction::New(_)
                        | Instruction::GetStatic { .. }
                        | Instruction::PutStatic { .. }
                        | Instruction::InvokeStatic { .. }
                ) {
                    let cur_pc_u32 = pc as u32;
                    observer.on_edge(frame.method_id, frame.prev_pc, cur_pc_u32);
                    frame.prev_pc = cur_pc_u32;
                }
            }

            match *instr {
                Instruction::Nop => {}
                Instruction::AConstNull => frame.push(JavaValue::NULL),
                Instruction::IConst(val) => frame.push(JavaValue::Int(val)),
                Instruction::LConst(val) => frame.push(JavaValue::Long(val)),
                Instruction::FConst(val) => frame.push(JavaValue::Float(val)),
                Instruction::DConst(val) => frame.push(JavaValue::Double(val)),
                Instruction::BiPush(val) => frame.push(JavaValue::Int(val as i32)),
                Instruction::SiPush(val) => frame.push(JavaValue::Int(val as i32)),
                Instruction::LdcInt(val) => frame.push(JavaValue::Int(val)),
                Instruction::LdcFloat(val) => frame.push(JavaValue::Float(val)),
                Instruction::LdcLong(val) => frame.push(JavaValue::Long(val)),
                Instruction::LdcDouble(val) => frame.push(JavaValue::Double(val)),
                Instruction::LdcString(ref s) => {
                    let str_id = heap.intern_string(s);
                    frame.push(JavaValue::Object(Some(str_id)));
                }
                Instruction::LdcClass(ref name) => {
                    let cls_id = class_loader.get_or_create_class_object(heap, name);
                    frame.push(JavaValue::Object(Some(cls_id)));
                }

                // Loads
                Instruction::ILoad(idx) => frame.push(frame.get_local(idx as usize)),
                Instruction::LLoad(idx) => frame.push(frame.get_local(idx as usize)),
                Instruction::FLoad(idx) => frame.push(frame.get_local(idx as usize)),
                Instruction::DLoad(idx) => frame.push(frame.get_local(idx as usize)),
                Instruction::ALoad(idx) => frame.push(frame.get_local(idx as usize)),

                Instruction::IALoad
                | Instruction::BALoad
                | Instruction::CALoad
                | Instruction::SALoad => {
                    let index = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    if index < 0 {
                        return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                    }
                    let val = match heap.get(arr_ref) {
                        Some(crate::heap::object::ObjectData::Array(arr)) => {
                            if (index as usize) >= arr.len() {
                                return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                            }
                            match arr {
                                ArrayData::Int(v) => v.get(index as usize).copied().map(JavaValue::Int),
                                ArrayData::Byte(v) => v
                                    .get(index as usize)
                                    .copied()
                                    .map(|b| JavaValue::Int(b as i32)),
                                ArrayData::Boolean(v) => v
                                    .get(index as usize)
                                    .copied()
                                    .map(|b| JavaValue::Int(if b { 1 } else { 0 })),
                                ArrayData::Char(v) => v
                                    .get(index as usize)
                                    .copied()
                                    .map(|c| JavaValue::Int(c as i32)),
                                ArrayData::Short(v) => v
                                    .get(index as usize)
                                    .copied()
                                    .map(|s| JavaValue::Int(s as i32)),
                                _ => None,
                            }
                        }
                        _ => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                    };
                    match val {
                        Some(v) => frame.push(v),
                        None => {
                            frame.push(JavaValue::Int(0));
                        }
                    }
                }
                Instruction::LALoad => {
                    let index = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    if index < 0 {
                        return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                    }
                    match heap.get(arr_ref) {
                        Some(crate::heap::object::ObjectData::Array(arr)) => {
                            if (index as usize) >= arr.len() {
                                return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                            }
                            if let ArrayData::Long(v) = arr {
                                frame.push(JavaValue::Long(v[index as usize]));
                            } else {
                                frame.push(JavaValue::Long(0));
                            }
                        }
                        _ => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                    }
                }
                Instruction::FALoad => {
                    let index = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    if index < 0 {
                        return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                    }
                    match heap.get(arr_ref) {
                        Some(crate::heap::object::ObjectData::Array(arr)) => {
                            if (index as usize) >= arr.len() {
                                return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                            }
                            if let ArrayData::Float(v) = arr {
                                frame.push(JavaValue::Float(v[index as usize]));
                            } else {
                                frame.push(JavaValue::Float(0.0));
                            }
                        }
                        _ => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                    }
                }
                Instruction::DALoad => {
                    let index = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    if index < 0 {
                        return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                    }
                    match heap.get(arr_ref) {
                        Some(crate::heap::object::ObjectData::Array(arr)) => {
                            if (index as usize) >= arr.len() {
                                return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                            }
                            if let ArrayData::Double(v) = arr {
                                frame.push(JavaValue::Double(v[index as usize]));
                            } else {
                                frame.push(JavaValue::Double(0.0));
                            }
                        }
                        _ => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                    }
                }
                Instruction::AALoad => {
                    let index = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    if index < 0 {
                        return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                    }
                    match heap.get(arr_ref) {
                        Some(crate::heap::object::ObjectData::Array(arr)) => {
                            if (index as usize) >= arr.len() {
                                return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                            }
                            if let ArrayData::Reference(v) = arr {
                                frame.push(JavaValue::Object(v[index as usize]));
                            } else {
                                frame.push(JavaValue::Object(None));
                            }
                        }
                        _ => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                    }
                }

                // Stores
                Instruction::IStore(idx) => {
                    let v = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    frame.set_local(idx as usize, v);
                }
                Instruction::LStore(idx) => {
                    let v = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    frame.set_local(idx as usize, v);
                }
                Instruction::FStore(idx) => {
                    let v = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    frame.set_local(idx as usize, v);
                }
                Instruction::DStore(idx) => {
                    let v = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    frame.set_local(idx as usize, v);
                }
                Instruction::AStore(idx) => {
                    let v = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    frame.set_local(idx as usize, v);
                }

                Instruction::IAStore
                | Instruction::BAStore
                | Instruction::CAStore
                | Instruction::SAStore => {
                    let val = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let index = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    if index < 0 {
                        return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                    }
                    if let Some(crate::heap::object::ObjectData::Array(arr)) = heap.get_mut(arr_ref) {
                        let idx = index as usize;
                        if idx >= arr.len() {
                            return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                        }
                        match arr {
                            ArrayData::Int(v) => {
                                v[idx] = val;
                            }
                            ArrayData::Byte(v) => {
                                v[idx] = val as i8;
                            }
                            ArrayData::Boolean(v) => {
                                v[idx] = val != 0;
                            }
                            ArrayData::Char(v) => {
                                v[idx] = val as u16;
                            }
                            ArrayData::Short(v) => {
                                v[idx] = val as i16;
                            }
                            _ => {}
                        }
                    } else {
                        return Self::throw_npe_observed(thread, heap, class_loader, observer);
                    }
                }
                Instruction::LAStore => {
                    let val = match frame.pop_long() {
                        Ok(l) => l,
                        Err(e) => return StepResult::Error(e),
                    };
                    let index = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    if index < 0 {
                        return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                    }
                    if let Some(crate::heap::object::ObjectData::Array(ArrayData::Long(v))) =
                        heap.get_mut(arr_ref)
                    {
                        let idx = index as usize;
                        if idx >= v.len() {
                            return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                        }
                        v[idx] = val;
                    } else {
                        return Self::throw_npe_observed(thread, heap, class_loader, observer);
                    }
                }
                Instruction::FAStore => {
                    let val = match frame.pop_float() {
                        Ok(f) => f,
                        Err(e) => return StepResult::Error(e),
                    };
                    let index = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    if index < 0 {
                        return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                    }
                    if let Some(crate::heap::object::ObjectData::Array(ArrayData::Float(v))) =
                        heap.get_mut(arr_ref)
                    {
                        let idx = index as usize;
                        if idx >= v.len() {
                            return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                        }
                        v[idx] = val;
                    } else {
                        return Self::throw_npe_observed(thread, heap, class_loader, observer);
                    }
                }
                Instruction::DAStore => {
                    let val = match frame.pop_double() {
                        Ok(d) => d,
                        Err(e) => return StepResult::Error(e),
                    };
                    let index = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    if index < 0 {
                        return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                    }
                    if let Some(crate::heap::object::ObjectData::Array(ArrayData::Double(v))) =
                        heap.get_mut(arr_ref)
                    {
                        let idx = index as usize;
                        if idx >= v.len() {
                            return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                        }
                        v[idx] = val;
                    } else {
                        return Self::throw_npe_observed(thread, heap, class_loader, observer);
                    }
                }
                Instruction::AAStore => {
                    let val = match frame.pop_ref() {
                        Ok(r) => r,
                        Err(e) => return StepResult::Error(e),
                    };
                    let index = match frame.pop_int() {
                        Ok(i) => i,
                        Err(e) => return StepResult::Error(e),
                    };
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    if index < 0 {
                        return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                    }
                    if let Some(val_id) = val {
                        if let Some(arr_desc) = heap.get_array_descriptor(arr_ref) {
                            if let Some(comp_desc) = arr_desc.strip_prefix('[') {
                                let comp_cls = comp_desc
                                    .strip_prefix('L')
                                    .and_then(|s| s.strip_suffix(';'))
                                    .unwrap_or(comp_desc);
                                if !Self::check_object_is_instance(
                                    heap,
                                    class_loader,
                                    val_id,
                                    comp_cls,
                                ) {
                                    let exc =
                                        heap.alloc_instance("java/lang/ArrayStoreException");
                                    return Self::handle_athrow_observed(
                                        thread,
                                        heap,
                                        class_loader,
                                        exc,
                                        observer,
                                    );
                                }
                            }
                        }
                    }
                    if let Some(crate::heap::object::ObjectData::Array(ArrayData::Reference(v))) =
                        heap.get_mut(arr_ref)
                    {
                        let idx = index as usize;
                        if idx >= v.len() {
                            return Self::throw_aiobe_observed(thread, heap, class_loader, observer);
                        }
                        v[idx] = val;
                    } else {
                        return Self::throw_npe_observed(thread, heap, class_loader, observer);
                    }
                }

                // Stack ops
                Instruction::Pop => {
                    let _ = frame.pop();
                }
                Instruction::Pop2 => {
                    if let Ok(v1) = frame.pop() {
                        if !matches!(v1, JavaValue::Long(_) | JavaValue::Double(_)) {
                            let _ = frame.pop();
                        }
                    }
                }
                Instruction::Dup => {
                    let val = match frame.peek() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    frame.push(val);
                }
                Instruction::DupX1 => {
                    let v1 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let v2 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    frame.push(v1);
                    frame.push(v2);
                    frame.push(v1);
                }
                Instruction::DupX2 => {
                    let v1 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let v2 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if matches!(v2, JavaValue::Long(_) | JavaValue::Double(_)) {
                        // Form 1: v1 is Cat 1, v2 is Cat 2 -> ..., v1, v2, v1
                        frame.push(v1);
                        frame.push(v2);
                        frame.push(v1);
                    } else {
                        // Form 2: v1, v2, v3 are Cat 1 -> ..., v1, v3, v2, v1
                        let v3 = match frame.pop() {
                            Ok(v) => v,
                            Err(e) => return StepResult::Error(e),
                        };
                        frame.push(v1);
                        frame.push(v3);
                        frame.push(v2);
                        frame.push(v1);
                    }
                }
                Instruction::Dup2 => {
                    let v1 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if matches!(v1, JavaValue::Long(_) | JavaValue::Double(_)) {
                        // Form 1: v1 is Cat 2 -> ..., v1, v1
                        frame.push(v1);
                        frame.push(v1);
                    } else {
                        // Form 2: v1, v2 are Cat 1 -> ..., v2, v1, v2, v1
                        let v2 = match frame.pop() {
                            Ok(v) => v,
                            Err(e) => return StepResult::Error(e),
                        };
                        frame.push(v2);
                        frame.push(v1);
                        frame.push(v2);
                        frame.push(v1);
                    }
                }
                Instruction::Dup2X1 => {
                    let v1 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let v2 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if matches!(v1, JavaValue::Long(_) | JavaValue::Double(_)) {
                        // Form 1: v1 is Cat 2, v2 is Cat 1 -> ..., v1, v2, v1
                        frame.push(v1);
                        frame.push(v2);
                        frame.push(v1);
                    } else {
                        // Form 2: v1, v2, v3 are Cat 1 -> ..., v2, v1, v3, v2, v1
                        let v3 = match frame.pop() {
                            Ok(v) => v,
                            Err(e) => return StepResult::Error(e),
                        };
                        frame.push(v2);
                        frame.push(v1);
                        frame.push(v3);
                        frame.push(v2);
                        frame.push(v1);
                    }
                }
                Instruction::Dup2X2 => {
                    let v1 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let v2 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if matches!(v1, JavaValue::Long(_) | JavaValue::Double(_)) {
                        if matches!(v2, JavaValue::Long(_) | JavaValue::Double(_)) {
                            // Form 1: v1 is Cat 2, v2 is Cat 2 -> ..., v1, v2, v1
                            frame.push(v1);
                            frame.push(v2);
                            frame.push(v1);
                        } else {
                            // Form 2: v1 is Cat 2, v2 & v3 are Cat 1 -> ..., v1, v3, v2, v1
                            let v3 = match frame.pop() {
                                Ok(v) => v,
                                Err(e) => return StepResult::Error(e),
                            };
                            frame.push(v1);
                            frame.push(v3);
                            frame.push(v2);
                            frame.push(v1);
                        }
                    } else {
                        if matches!(v2, JavaValue::Long(_) | JavaValue::Double(_)) {
                            frame.push(v1);
                            frame.push(v2);
                            frame.push(v1);
                        } else {
                            let v3 = match frame.pop() {
                                Ok(v) => v,
                                Err(e) => return StepResult::Error(e),
                            };
                            if matches!(v3, JavaValue::Long(_) | JavaValue::Double(_)) {
                                // Form 3: v1 & v2 are Cat 1, v3 is Cat 2 -> ..., v2, v1, v3, v2, v1
                                frame.push(v2);
                                frame.push(v1);
                                frame.push(v3);
                                frame.push(v2);
                                frame.push(v1);
                            } else {
                                // Form 4: v1, v2, v3, v4 are Cat 1 -> ..., v2, v1, v4, v3, v2, v1
                                let v4 = match frame.pop() {
                                    Ok(v) => v,
                                    Err(e) => return StepResult::Error(e),
                                };
                                frame.push(v2);
                                frame.push(v1);
                                frame.push(v4);
                                frame.push(v3);
                                frame.push(v2);
                                frame.push(v1);
                            }
                        }
                    }
                }
                Instruction::Swap => {
                    let v1 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let v2 = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    frame.push(v1);
                    frame.push(v2);
                }

                // Arithmetic
                Instruction::IAdd => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a.wrapping_add(b)));
                }
                Instruction::LAdd => {
                    let b = pop_val!(frame.pop_long());
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Long(a.wrapping_add(b)));
                }
                Instruction::FAdd => {
                    let b = pop_val!(frame.pop_float());
                    let a = pop_val!(frame.pop_float());
                    frame.push(JavaValue::Float(a + b));
                }
                Instruction::DAdd => {
                    let b = pop_val!(frame.pop_double());
                    let a = pop_val!(frame.pop_double());
                    frame.push(JavaValue::Double(a + b));
                }

                Instruction::ISub => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a.wrapping_sub(b)));
                }
                Instruction::LSub => {
                    let b = pop_val!(frame.pop_long());
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Long(a.wrapping_sub(b)));
                }
                Instruction::FSub => {
                    let b = pop_val!(frame.pop_float());
                    let a = pop_val!(frame.pop_float());
                    frame.push(JavaValue::Float(a - b));
                }
                Instruction::DSub => {
                    let b = pop_val!(frame.pop_double());
                    let a = pop_val!(frame.pop_double());
                    frame.push(JavaValue::Double(a - b));
                }

                Instruction::IMul => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a.wrapping_mul(b)));
                }
                Instruction::LMul => {
                    let b = pop_val!(frame.pop_long());
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Long(a.wrapping_mul(b)));
                }
                Instruction::FMul => {
                    let b = pop_val!(frame.pop_float());
                    let a = pop_val!(frame.pop_float());
                    frame.push(JavaValue::Float(a * b));
                }
                Instruction::DMul => {
                    let b = pop_val!(frame.pop_double());
                    let a = pop_val!(frame.pop_double());
                    frame.push(JavaValue::Double(a * b));
                }

                Instruction::IDiv => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    if b == 0 {
                        return Self::throw_arithmetic_observed(thread, heap, class_loader, observer);
                    }
                    frame.push(JavaValue::Int(a.wrapping_div(b)));
                }
                Instruction::LDiv => {
                    let b = pop_val!(frame.pop_long());
                    let a = pop_val!(frame.pop_long());
                    if b == 0 {
                        return Self::throw_arithmetic_observed(thread, heap, class_loader, observer);
                    }
                    frame.push(JavaValue::Long(a.wrapping_div(b)));
                }
                Instruction::FDiv => {
                    let b = pop_val!(frame.pop_float());
                    let a = pop_val!(frame.pop_float());
                    frame.push(JavaValue::Float(a / b));
                }
                Instruction::DDiv => {
                    let b = pop_val!(frame.pop_double());
                    let a = pop_val!(frame.pop_double());
                    frame.push(JavaValue::Double(a / b));
                }

                Instruction::IRem => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    if b == 0 {
                        return Self::throw_arithmetic_observed(thread, heap, class_loader, observer);
                    }
                    frame.push(JavaValue::Int(a.wrapping_rem(b)));
                }
                Instruction::LRem => {
                    let b = pop_val!(frame.pop_long());
                    let a = pop_val!(frame.pop_long());
                    if b == 0 {
                        return Self::throw_arithmetic_observed(thread, heap, class_loader, observer);
                    }
                    frame.push(JavaValue::Long(a.wrapping_rem(b)));
                }
                Instruction::FRem => {
                    let b = pop_val!(frame.pop_float());
                    let a = pop_val!(frame.pop_float());
                    frame.push(JavaValue::Float(a % b));
                }
                Instruction::DRem => {
                    let b = pop_val!(frame.pop_double());
                    let a = pop_val!(frame.pop_double());
                    frame.push(JavaValue::Double(a % b));
                }

                Instruction::INeg => {
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a.wrapping_neg()));
                }
                Instruction::LNeg => {
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Long(a.wrapping_neg()));
                }
                Instruction::FNeg => {
                    let a = pop_val!(frame.pop_float());
                    frame.push(JavaValue::Float(-a));
                }
                Instruction::DNeg => {
                    let a = pop_val!(frame.pop_double());
                    frame.push(JavaValue::Double(-a));
                }

                // Shifts & Bitwise
                Instruction::IShl => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a << (b & 0x1F)));
                }
                Instruction::LShl => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Long(a << (b & 0x3F)));
                }
                Instruction::IShr => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a >> (b & 0x1F)));
                }
                Instruction::LShr => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Long(a >> (b & 0x3F)));
                }
                Instruction::IUShr => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(((a as u32) >> (b & 0x1F)) as i32));
                }
                Instruction::LUShr => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Long(((a as u64) >> (b & 0x3F)) as i64));
                }
                Instruction::IAnd => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a & b));
                }
                Instruction::LAnd => {
                    let b = pop_val!(frame.pop_long());
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Long(a & b));
                }
                Instruction::IOr => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a | b));
                }
                Instruction::LOr => {
                    let b = pop_val!(frame.pop_long());
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Long(a | b));
                }
                Instruction::IXor => {
                    let b = pop_val!(frame.pop_int());
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a ^ b));
                }
                Instruction::LXor => {
                    let b = pop_val!(frame.pop_long());
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Long(a ^ b));
                }
                Instruction::IInc { index, const_val } => {
                    let old = frame.get_local(index as usize).as_int().unwrap_or(0);
                    frame.set_local(index as usize, JavaValue::Int(old.wrapping_add(const_val)));
                }

                // Conversions
                Instruction::I2L => {
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Long(a as i64));
                }
                Instruction::I2F => {
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Float(a as f32));
                }
                Instruction::I2D => {
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Double(a as f64));
                }
                Instruction::L2I => {
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Int(a as i32));
                }
                Instruction::L2F => {
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Float(a as f32));
                }
                Instruction::L2D => {
                    let a = pop_val!(frame.pop_long());
                    frame.push(JavaValue::Double(a as f64));
                }
                Instruction::F2I => {
                    let a = pop_val!(frame.pop_float());
                    frame.push(JavaValue::Int(a as i32));
                }
                Instruction::F2L => {
                    let a = pop_val!(frame.pop_float());
                    frame.push(JavaValue::Long(a as i64));
                }
                Instruction::F2D => {
                    let a = pop_val!(frame.pop_float());
                    frame.push(JavaValue::Double(a as f64));
                }
                Instruction::D2I => {
                    let a = pop_val!(frame.pop_double());
                    frame.push(JavaValue::Int(a as i32));
                }
                Instruction::D2L => {
                    let a = pop_val!(frame.pop_double());
                    frame.push(JavaValue::Long(a as i64));
                }
                Instruction::D2F => {
                    let a = pop_val!(frame.pop_double());
                    frame.push(JavaValue::Float(a as f32));
                }
                Instruction::I2B => {
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a as i8 as i32));
                }
                Instruction::I2C => {
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a as u16 as i32));
                }
                Instruction::I2S => {
                    let a = pop_val!(frame.pop_int());
                    frame.push(JavaValue::Int(a as i16 as i32));
                }

                // Comparisons
                Instruction::LCmp => {
                    let b = pop_val!(frame.pop_long());
                    let a = pop_val!(frame.pop_long());
                    let res = if a > b {
                        1
                    } else if a < b {
                        -1
                    } else {
                        0
                    };
                    frame.push(JavaValue::Int(res));
                }
                Instruction::FCmpL => {
                    let b = pop_val!(frame.pop_float());
                    let a = pop_val!(frame.pop_float());
                    let res = if a.is_nan() || b.is_nan() {
                        -1
                    } else if a > b {
                        1
                    } else if a < b {
                        -1
                    } else {
                        0
                    };
                    frame.push(JavaValue::Int(res));
                }
                Instruction::FCmpG => {
                    let b = pop_val!(frame.pop_float());
                    let a = pop_val!(frame.pop_float());
                    let res = if a.is_nan() || b.is_nan() || a > b {
                        1
                    } else if a < b {
                        -1
                    } else {
                        0
                    };
                    frame.push(JavaValue::Int(res));
                }
                Instruction::DCmpL => {
                    let b = pop_val!(frame.pop_double());
                    let a = pop_val!(frame.pop_double());
                    let res = if a.is_nan() || b.is_nan() || a < b {
                        -1
                    } else if a > b {
                        1
                    } else {
                        0
                    };
                    frame.push(JavaValue::Int(res));
                }
                Instruction::DCmpG => {
                    let b = pop_val!(frame.pop_double());
                    let a = pop_val!(frame.pop_double());
                    let res = if a.is_nan() || b.is_nan() || a > b {
                        1
                    } else if a < b {
                        -1
                    } else {
                        0
                    };
                    frame.push(JavaValue::Int(res));
                }

                // Branches
                Instruction::IfEq(target) => {
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a == 0 {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfNe(target) => {
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a != 0 {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfLt(target) => {
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a < 0 {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfGe(target) => {
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a >= 0 {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfGt(target) => {
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a > 0 {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfLe(target) => {
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a <= 0 {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }

                Instruction::IfICmpEq(target) => {
                    let b = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a == b {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfICmpNe(target) => {
                    let b = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a != b {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfICmpLt(target) => {
                    let b = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a < b {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfICmpGe(target) => {
                    let b = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a >= b {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfICmpGt(target) => {
                    let b = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a > b {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfICmpLe(target) => {
                    let b = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let a = match frame.pop_int() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a <= b {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }

                Instruction::IfACmpEq(target) => {
                    let b = match frame.pop_ref() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let a = match frame.pop_ref() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a == b {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfACmpNe(target) => {
                    let b = match frame.pop_ref() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let a = match frame.pop_ref() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    if a != b {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }

                Instruction::Goto(target) => {
                    if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                        return res;
                    }
                }
                Instruction::Jsr(target) => {
                    let ret_pc = frame.pc;
                    frame.push(JavaValue::Int(ret_pc as i32));
                    frame.pc = target;
                }
                Instruction::Ret(idx) => {
                    let ret_pc = frame.get_local(idx as usize).as_int().unwrap_or(0);
                    frame.pc = ret_pc as usize;
                }

                Instruction::TableSwitch {
                    default_target,
                    low,
                    high,
                    ref targets,
                } => {
                    let val = pop_val!(frame.pop_int());
                    let target = if val >= low && val <= high {
                        let idx = (val as i64 - low as i64) as usize;
                        targets.get(idx).copied().unwrap_or(default_target)
                    } else {
                        default_target
                    };
                    if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                        return res;
                    }
                }
                Instruction::LookupSwitch {
                    default_target,
                    ref pairs,
                } => {
                    let val = pop_val!(frame.pop_int());
                    let mut target = default_target;
                    for &(k, t) in pairs {
                        if k == val {
                            target = t;
                            break;
                        }
                    }
                    if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                        return res;
                    }
                }

                // Returns
                Instruction::IReturn
                | Instruction::LReturn
                | Instruction::FReturn
                | Instruction::DReturn
                | Instruction::AReturn => {
                    let ret_val = frame.pop().unwrap_or(JavaValue::Int(0));
                    let sync_m = frame.sync_monitor;
                    if let Some(popped) = thread.call_stack.pop() {
                        thread.recycle_frame(popped);
                    }
                    if let Some(caller) = thread.call_stack.last_mut() {
                        caller.push(ret_val);
                        if let Some(m) = sync_m {
                            return StepResult::MonitorExit(m);
                        }
                    } else {
                        if let Some(m) = sync_m {
                            thread.pending_monitor_releases.push(m);
                        }
                        thread.state = ThreadState::Terminated;
                        return StepResult::ThreadFinished;
                    }
                }
                Instruction::Return => {
                    let sync_m = frame.sync_monitor;
                    if let Some(popped) = thread.call_stack.pop() {
                        if popped.method_name == "<clinit>" {
                            class_loader.mark_initialized(&popped.class_name);
                        }
                        thread.recycle_frame(popped);
                    }
                    if thread.call_stack.is_empty() {
                        if let Some(m) = sync_m {
                            thread.pending_monitor_releases.push(m);
                        }
                        thread.state = ThreadState::Terminated;
                        return StepResult::ThreadFinished;
                    }
                    if let Some(m) = sync_m {
                        return StepResult::MonitorExit(m);
                    }
                }

                // Fields
                Instruction::GetStatic {
                    ref class_name,
                    ref field_name,
                    ref descriptor,
                } => {
                    ensure_clinit!(class_name);
                    let Some(frame) = thread.call_stack.last_mut() else {
                        thread.state = ThreadState::Terminated;
                        return StepResult::ThreadFinished;
                    };
                    if O::ENABLED {
                        let cur_pc_u32 = pc as u32;
                        observer.on_edge(frame.method_id, frame.prev_pc, cur_pc_u32);
                        frame.prev_pc = cur_pc_u32;
                    }
                    let val =
                        class_loader.get_static_with_heap(heap, class_name, field_name, descriptor);
                    frame.push(val);
                }
                Instruction::PutStatic {
                    ref class_name,
                    ref field_name,
                    ref descriptor,
                } => {
                    ensure_clinit!(class_name);
                    let Some(frame) = thread.call_stack.last_mut() else {
                        thread.state = ThreadState::Terminated;
                        return StepResult::ThreadFinished;
                    };
                    if O::ENABLED {
                        let cur_pc_u32 = pc as u32;
                        observer.on_edge(frame.method_id, frame.prev_pc, cur_pc_u32);
                        frame.prev_pc = cur_pc_u32;
                    }
                    let val = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    class_loader.set_static(class_name, field_name, descriptor, val);
                }
                Instruction::GetField {
                    ref class_name,
                    ref field_name,
                    ref descriptor,
                } => {
                    let obj_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    let val = if let Some(slot) =
                        class_loader.resolve_field_slot(class_name, field_name, descriptor)
                    {
                        if let Some(v) = heap.get_field_slot(obj_ref, slot) {
                            v
                        } else {
                            let owner = class_loader.resolve_field_owner(
                                class_name,
                                field_name,
                                descriptor,
                            );
                            heap.get_field_typed(obj_ref, &owner, field_name, descriptor)
                        }
                    } else {
                        let owner =
                            class_loader.resolve_field_owner(class_name, field_name, descriptor);
                        heap.get_field_typed(obj_ref, &owner, field_name, descriptor)
                    };
                    frame.push(val);
                }
                Instruction::PutField {
                    ref class_name,
                    ref field_name,
                    ref descriptor,
                } => {
                    let val = match frame.pop() {
                        Ok(v) => v,
                        Err(e) => return StepResult::Error(e),
                    };
                    let obj_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    let stored_in_slot = class_loader
                        .resolve_field_slot(class_name, field_name, descriptor)
                        .is_some_and(|slot| heap.set_field_slot(obj_ref, slot, val));
                    if !stored_in_slot {
                        let owner =
                            class_loader.resolve_field_owner(class_name, field_name, descriptor);
                        heap.set_field_typed(obj_ref, &owner, field_name, descriptor, val);
                    }
                }

                // Invocations
                Instruction::InvokeStatic {
                    ref class_name,
                    ref method_name,
                    ref descriptor,
                } => {
                    if class_name == "java/lang/Math" {
                        let handled = match (method_name.as_str(), descriptor.as_str()) {
                            ("max", "(II)I") => {
                                let b = pop_val!(frame.pop_int());
                                let a = pop_val!(frame.pop_int());
                                frame.push(JavaValue::Int(a.max(b)));
                                true
                            }
                            ("min", "(II)I") => {
                                let b = pop_val!(frame.pop_int());
                                let a = pop_val!(frame.pop_int());
                                frame.push(JavaValue::Int(a.min(b)));
                                true
                            }
                            ("abs", "(I)I") => {
                                let a = pop_val!(frame.pop_int());
                                frame.push(JavaValue::Int(a.wrapping_abs()));
                                true
                            }
                            ("max", "(JJ)J") => {
                                let b = pop_val!(frame.pop_long());
                                let a = pop_val!(frame.pop_long());
                                frame.push(JavaValue::Long(a.max(b)));
                                true
                            }
                            ("min", "(JJ)J") => {
                                let b = pop_val!(frame.pop_long());
                                let a = pop_val!(frame.pop_long());
                                frame.push(JavaValue::Long(a.min(b)));
                                true
                            }
                            ("abs", "(J)J") => {
                                let a = pop_val!(frame.pop_long());
                                frame.push(JavaValue::Long(a.wrapping_abs()));
                                true
                            }
                            ("max", "(FF)F") => {
                                let b = pop_val!(frame.pop_float());
                                let a = pop_val!(frame.pop_float());
                                frame.push(JavaValue::Float(a.max(b)));
                                true
                            }
                            ("min", "(FF)F") => {
                                let b = pop_val!(frame.pop_float());
                                let a = pop_val!(frame.pop_float());
                                frame.push(JavaValue::Float(a.min(b)));
                                true
                            }
                            ("abs", "(F)F") => {
                                let a = pop_val!(frame.pop_float());
                                frame.push(JavaValue::Float(a.abs()));
                                true
                            }
                            ("max", "(DD)D") => {
                                let b = pop_val!(frame.pop_double());
                                let a = pop_val!(frame.pop_double());
                                frame.push(JavaValue::Double(a.max(b)));
                                true
                            }
                            ("min", "(DD)D") => {
                                let b = pop_val!(frame.pop_double());
                                let a = pop_val!(frame.pop_double());
                                frame.push(JavaValue::Double(a.min(b)));
                                true
                            }
                            ("abs", "(D)D") => {
                                let a = pop_val!(frame.pop_double());
                                frame.push(JavaValue::Double(a.abs()));
                                true
                            }
                            ("sin", "(D)D") => {
                                let a = pop_val!(frame.pop_double());
                                frame.push(JavaValue::Double(a.sin()));
                                true
                            }
                            ("cos", "(D)D") => {
                                let a = pop_val!(frame.pop_double());
                                frame.push(JavaValue::Double(a.cos()));
                                true
                            }
                            ("sqrt", "(D)D") => {
                                let a = pop_val!(frame.pop_double());
                                frame.push(JavaValue::Double(a.sqrt()));
                                true
                            }
                            ("floor", "(D)D") => {
                                let a = pop_val!(frame.pop_double());
                                frame.push(JavaValue::Double(a.floor()));
                                true
                            }
                            ("ceil", "(D)D") => {
                                let a = pop_val!(frame.pop_double());
                                frame.push(JavaValue::Double(a.ceil()));
                                true
                            }
                            _ => false,
                        };
                        if handled {
                            if O::ENABLED {
                                let cur_pc_u32 = pc as u32;
                                observer.on_edge(frame.method_id, frame.prev_pc, cur_pc_u32);
                                frame.prev_pc = cur_pc_u32;
                            }
                            continue;
                        }
                    }
                    ensure_clinit!(class_name);
                    let Some(frame) = thread.call_stack.last_mut() else {
                        thread.state = ThreadState::Terminated;
                        return StepResult::ThreadFinished;
                    };
                    if O::ENABLED {
                        let cur_pc_u32 = pc as u32;
                        observer.on_edge(frame.method_id, frame.prev_pc, cur_pc_u32);
                        frame.prev_pc = cur_pc_u32;
                    }
                    let param_count = parse_param_count(descriptor);
                    let mut small_args = [JavaValue::Int(0); 8];
                    let mut extra_args = Vec::new();
                    let args_slice: &mut [JavaValue] = if param_count <= 8 {
                        &mut small_args[..param_count]
                    } else {
                        extra_args.resize(param_count, JavaValue::Int(0));
                        &mut extra_args[..]
                    };
                    for i in (0..param_count).rev() {
                        args_slice[i] = match frame.pop() {
                            Ok(v) => v,
                            Err(e) => return StepResult::Error(e),
                        };
                    }

                    // Check for native / stdlib interceptor
                    if let Some(method) =
                        class_loader.find_method(class_name, method_name, descriptor)
                    {
                        if method.is_native() {
                            if N::ENABLED {
                                match native_handler.try_handle(
                                    &method.class_name,
                                    method_name,
                                    descriptor,
                                    None,
                                    args_slice,
                                    heap,
                                    class_loader,
                                ) {
                                    NativeDispatchResult::Continue(ret_opt) => {
                                        if let Some(ret) = ret_opt {
                                            if !descriptor.ends_with(")V") {
                                                frame.push(ret);
                                            }
                                        }
                                        continue;
                                    }
                                    NativeDispatchResult::Error(e) => return StepResult::Error(e),
                                    NativeDispatchResult::Fallback => {}
                                }
                            }
                            return StepResult::NativeCall {
                                class_name: method.class_name.clone(),
                                method_name: method_name.clone(),
                                descriptor: descriptor.clone(),
                                receiver: None,
                                args: args_slice.to_vec(),
                            };
                        }
                        // Spawn new Frame on thread call stack (recycled from pool when available)
                        let mut new_frame = thread.alloc_frame(
                            &method.class_name,
                            method_name,
                            descriptor,
                            Arc::clone(&method.instructions),
                            method.max_locals,
                            method.max_stack,
                            &method.exception_table,
                            Arc::clone(&method.pc_map),
                            method.method_id,
                        );
                        let mut local_idx = 0;
                        for &arg in args_slice.iter() {
                            let takes_two =
                                matches!(arg, JavaValue::Long(_) | JavaValue::Double(_));
                            new_frame.set_local(local_idx, arg);
                            local_idx += if takes_two { 2 } else { 1 };
                        }
                        let sync_monitor = if method.is_synchronized() {
                            Some(class_loader.get_or_create_class_object(heap, &method.class_name))
                        } else {
                            None
                        };
                        if thread.call_stack.len() >= 2048 {
                            let exc = heap.alloc_instance("java/lang/StackOverflowError");
                            return Self::handle_athrow_observed(
                                thread,
                                heap,
                                class_loader,
                                exc,
                                observer,
                            );
                        }
                        new_frame.sync_monitor = sync_monitor;
                        thread.call_stack.push(new_frame);
                        if let Some(m) = sync_monitor {
                            return StepResult::MonitorEnter(m);
                        }
                    } else {
                        if N::ENABLED {
                            match native_handler.try_handle(
                                class_name,
                                method_name,
                                descriptor,
                                None,
                                args_slice,
                                heap,
                                class_loader,
                            ) {
                                NativeDispatchResult::Continue(ret_opt) => {
                                    if let Some(ret) = ret_opt {
                                        if !descriptor.ends_with(")V") {
                                            frame.push(ret);
                                        }
                                    }
                                    continue;
                                }
                                NativeDispatchResult::Error(e) => return StepResult::Error(e),
                                NativeDispatchResult::Fallback => {}
                            }
                        }
                        // Native method not loaded via bytecode, dispatch to native bridge
                        return StepResult::NativeCall {
                            class_name: class_name.clone(),
                            method_name: method_name.clone(),
                            descriptor: descriptor.clone(),
                            receiver: None,
                            args: args_slice.to_vec(),
                        };
                    }
                }
                Instruction::InvokeSpecial {
                    ref class_name,
                    ref method_name,
                    ref descriptor,
                }
                | Instruction::InvokeVirtual {
                    ref class_name,
                    ref method_name,
                    ref descriptor,
                }
                | Instruction::InvokeInterface {
                    ref class_name,
                    ref method_name,
                    ref descriptor,
                    ..
                } => {
                    let param_count = parse_param_count(descriptor);
                    let mut small_args = [JavaValue::Int(0); 8];
                    let mut extra_args = Vec::new();
                    let args_slice: &mut [JavaValue] = if param_count <= 8 {
                        &mut small_args[..param_count]
                    } else {
                        extra_args.resize(param_count, JavaValue::Int(0));
                        &mut extra_args[..]
                    };
                    for i in (0..param_count).rev() {
                        args_slice[i] = match frame.pop() {
                            Ok(v) => v,
                            Err(e) => return StepResult::Error(e),
                        };
                    }

                    let receiver = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => {
                            if !thread.strict_mode
                                && (class_name == "javax/microedition/lcdui/Display"
                                    || class_name.ends_with("/Display"))
                            {
                                heap.alloc_instance("javax/microedition/lcdui/Display")
                            } else if !thread.strict_mode
                                && (class_name == "javax/microedition/lcdui/Image"
                                    || class_name.ends_with("/Image"))
                            {
                                heap.alloc_instance("javax/microedition/lcdui/Image")
                            } else {
                                return Self::throw_npe_observed(thread, heap, class_loader, observer);
                            }
                        }
                        Err(e) => return StepResult::Error(e),
                    };

                    // Dynamic dispatch if virtual / interface (zero-alloc Cow borrow from heap)
                    let target_class: std::borrow::Cow<'_, str> =
                        if matches!(instr, Instruction::InvokeSpecial { .. }) {
                            std::borrow::Cow::Borrowed(class_name.as_str())
                        } else {
                            match heap.get(receiver) {
                                Some(crate::heap::object::ObjectData::Instance(inst)) => {
                                    std::borrow::Cow::Borrowed(inst.class_name.as_str())
                                }
                                Some(crate::heap::object::ObjectData::String(_)) => {
                                    std::borrow::Cow::Borrowed("java/lang/String")
                                }
                                Some(crate::heap::object::ObjectData::Array(_)) => {
                                    std::borrow::Cow::Borrowed("java/lang/Object")
                                }
                                None => std::borrow::Cow::Borrowed(class_name.as_str()),
                            }
                        };

                    // JVMS §6.5 invokevirtual: private methods on the static target class are never overridden by subclasses.
                    let resolved_method = if !matches!(instr, Instruction::InvokeSpecial { .. })
                        && target_class.as_ref() != class_name.as_str()
                    {
                        let static_m = class_loader.find_method(class_name, method_name, descriptor);
                        if static_m.as_ref().is_some_and(|m| m.is_private()) {
                            static_m
                        } else {
                            class_loader.find_method(&target_class, method_name, descriptor)
                        }
                    } else {
                        class_loader.find_method(&target_class, method_name, descriptor)
                    };

                    if let Some(method) = resolved_method {
                        if method.is_native() {
                            if N::ENABLED {
                                match native_handler.try_handle(
                                    &method.class_name,
                                    method_name,
                                    descriptor,
                                    Some(receiver),
                                    args_slice,
                                    heap,
                                    class_loader,
                                ) {
                                    NativeDispatchResult::Continue(ret_opt) => {
                                        if let Some(ret) = ret_opt {
                                            if !descriptor.ends_with(")V") {
                                                frame.push(ret);
                                            }
                                        }
                                        continue;
                                    }
                                    NativeDispatchResult::Error(e) => return StepResult::Error(e),
                                    NativeDispatchResult::Fallback => {}
                                }
                            }
                            return StepResult::NativeCall {
                                class_name: method.class_name.clone(),
                                method_name: method_name.clone(),
                                descriptor: descriptor.clone(),
                                receiver: Some(receiver),
                                args: args_slice.to_vec(),
                            };
                        }
                        let mut new_frame = thread.alloc_frame(
                            &method.class_name,
                            method_name,
                            descriptor,
                            Arc::clone(&method.instructions),
                            method.max_locals,
                            method.max_stack,
                            &method.exception_table,
                            Arc::clone(&method.pc_map),
                            method.method_id,
                        );
                        new_frame.set_local(0, JavaValue::Object(Some(receiver)));
                        let mut local_idx = 1;
                        for &arg in args_slice.iter() {
                            let takes_two =
                                matches!(arg, JavaValue::Long(_) | JavaValue::Double(_));
                            new_frame.set_local(local_idx, arg);
                            local_idx += if takes_two { 2 } else { 1 };
                        }
                        let sync_monitor = if method.is_synchronized() {
                            if method.is_static() {
                                Some(
                                    class_loader
                                        .get_or_create_class_object(heap, &method.class_name),
                                )
                            } else {
                                Some(receiver)
                            }
                        } else {
                            None
                        };
                        if thread.call_stack.len() >= 2048 {
                            let exc = heap.alloc_instance("java/lang/StackOverflowError");
                            return Self::handle_athrow_observed(
                                thread,
                                heap,
                                class_loader,
                                exc,
                                observer,
                            );
                        }
                        new_frame.sync_monitor = sync_monitor;
                        thread.call_stack.push(new_frame);
                        if let Some(m) = sync_monitor {
                            return StepResult::MonitorEnter(m);
                        }
                    } else {
                        // Copy target_class onto the stack to release the immutable `heap` borrow
                        // before `native_handler.try_handle(&mut heap)` with zero heap allocation.
                        let mut stack_buf = [0u8; 96];
                        let (stack_len, fallback_owned) = if target_class.len() <= stack_buf.len() {
                            let len = target_class.len();
                            stack_buf[..len].copy_from_slice(target_class.as_bytes());
                            (len, None)
                        } else {
                            (0, Some(target_class.into_owned()))
                        };
                        let target_str: &str = match fallback_owned.as_deref() {
                            Some(s) => s,
                            None => std::str::from_utf8(&stack_buf[..stack_len]).unwrap_or(""),
                        };
                        if N::ENABLED {
                            match native_handler.try_handle(
                                target_str,
                                method_name,
                                descriptor,
                                Some(receiver),
                                args_slice,
                                heap,
                                class_loader,
                            ) {
                                NativeDispatchResult::Continue(ret_opt) => {
                                    if let Some(ret) = ret_opt {
                                        if !descriptor.ends_with(")V") {
                                            frame.push(ret);
                                        }
                                    }
                                    continue;
                                }
                                NativeDispatchResult::Error(e) => return StepResult::Error(e),
                                NativeDispatchResult::Fallback => {}
                            }
                        }
                        return StepResult::NativeCall {
                            class_name: fallback_owned.unwrap_or_else(|| {
                                std::str::from_utf8(&stack_buf[..stack_len])
                                    .unwrap_or("")
                                    .to_string()
                            }),
                            method_name: method_name.clone(),
                            descriptor: descriptor.clone(),
                            receiver: Some(receiver),
                            args: args_slice.to_vec(),
                        };
                    }
                }

                // Objects & Arrays
                Instruction::New(ref cls_name) => {
                    ensure_clinit!(cls_name);
                    let Some(frame) = thread.call_stack.last_mut() else {
                        thread.state = ThreadState::Terminated;
                        return StepResult::ThreadFinished;
                    };
                    if O::ENABLED {
                        let cur_pc_u32 = pc as u32;
                        observer.on_edge(frame.method_id, frame.prev_pc, cur_pc_u32);
                        frame.prev_pc = cur_pc_u32;
                    }
                    let layout = class_loader.get_instance_layout(cls_name);
                    let id = if layout.is_empty() {
                        heap.alloc_instance(cls_name)
                    } else {
                        heap.alloc_instance_with_layout(cls_name, &layout)
                    };
                    frame.push(JavaValue::Object(Some(id)));
                }
                Instruction::NewArray(atype) => {
                    let count = pop_val!(frame.pop_int());
                    if count < 0 {
                        let exc = heap.alloc_instance("java/lang/NegativeArraySizeException");
                        return Self::handle_athrow_observed(
                            thread,
                            heap,
                            class_loader,
                            exc,
                            observer,
                        );
                    }
                    let count = count as usize;
                    if count > 16 * 1024 * 1024 {
                        let exc = heap.alloc_instance("java/lang/OutOfMemoryError");
                        return Self::handle_athrow_observed(
                            thread,
                            heap,
                            class_loader,
                            exc,
                            observer,
                        );
                    }
                    let (arr_data, desc) = match atype {
                        4 => (ArrayData::Boolean(vec![false; count]), "[Z"),
                        5 => (ArrayData::Char(vec![0; count]), "[C"),
                        6 => (ArrayData::Float(vec![0.0; count]), "[F"),
                        7 => (ArrayData::Double(vec![0.0; count]), "[D"),
                        8 => (ArrayData::Byte(vec![0; count]), "[B"),
                        9 => (ArrayData::Short(vec![0; count]), "[S"),
                        10 => (ArrayData::Int(vec![0; count]), "[I"),
                        11 => (ArrayData::Long(vec![0; count]), "[J"),
                        _ => (ArrayData::Int(vec![0; count]), "[I"),
                    };
                    let id = heap.alloc_array_typed(arr_data, desc.to_string());
                    frame.push(JavaValue::Object(Some(id)));
                }
                Instruction::ANewArray(ref elem_cls) => {
                    let count = pop_val!(frame.pop_int());
                    if count < 0 {
                        let exc = heap.alloc_instance("java/lang/NegativeArraySizeException");
                        return Self::handle_athrow_observed(
                            thread,
                            heap,
                            class_loader,
                            exc,
                            observer,
                        );
                    }
                    let count = count as usize;
                    if count > 16 * 1024 * 1024 {
                        let exc = heap.alloc_instance("java/lang/OutOfMemoryError");
                        return Self::handle_athrow_observed(
                            thread,
                            heap,
                            class_loader,
                            exc,
                            observer,
                        );
                    }
                    let norm_elem = elem_cls.replace('.', "/");
                    let desc = if norm_elem.starts_with('[') {
                        format!("[{}", norm_elem)
                    } else {
                        format!("[L{};", norm_elem)
                    };
                    let id = heap.alloc_array_typed(ArrayData::Reference(vec![None; count]), desc);
                    frame.push(JavaValue::Object(Some(id)));
                }
                Instruction::ArrayLength => {
                    let arr_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    let len = match heap.get(arr_ref) {
                        Some(crate::heap::object::ObjectData::Array(arr)) => arr.len(),
                        _ => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                    };
                    frame.push(JavaValue::Int(len as i32));
                }
                Instruction::AThrow => {
                    let exc_ref = match frame.pop_ref() {
                        Ok(Some(id)) => id,
                        Ok(None) => return Self::throw_npe_observed(thread, heap, class_loader, observer),
                        Err(e) => return StepResult::Error(e),
                    };
                    return Self::handle_athrow_observed(
                        thread,
                        heap,
                        class_loader,
                        exc_ref,
                        observer,
                    );
                }
                Instruction::CheckCast(ref target_class) => {
                    let obj_ref = match frame.pop_ref() {
                        Ok(r) => r,
                        Err(e) => return StepResult::Error(e),
                    };
                    if let Some(id) = obj_ref {
                        if Self::check_object_is_instance(heap, class_loader, id, target_class) {
                            frame.push(JavaValue::Object(Some(id)));
                        } else {
                            let exc = heap.alloc_instance("java/lang/ClassCastException");
                            return Self::handle_athrow_observed(
                                thread,
                                heap,
                                class_loader,
                                exc,
                                observer,
                            );
                        }
                    } else {
                        frame.push(JavaValue::NULL);
                    }
                }
                Instruction::InstanceOf(ref target_class) => {
                    let obj_ref = pop_val!(frame.pop_ref());
                    let is_inst = obj_ref.is_some_and(|id| {
                        Self::check_object_is_instance(heap, class_loader, id, target_class)
                    });
                    frame.push(JavaValue::Int(if is_inst { 1 } else { 0 }));
                }
                Instruction::MonitorEnter => {
                    let r = match frame.pop_ref() {
                        Ok(r) => r,
                        Err(e) => return StepResult::Error(e),
                    };
                    if let Some(id) = r {
                        return StepResult::MonitorEnter(id);
                    } else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Self::handle_athrow_observed(
                            thread,
                            heap,
                            class_loader,
                            exc,
                            observer,
                        );
                    }
                }
                Instruction::MonitorExit => {
                    let r = match frame.pop_ref() {
                        Ok(r) => r,
                        Err(e) => return StepResult::Error(e),
                    };
                    if let Some(id) = r {
                        return StepResult::MonitorExit(id);
                    } else {
                        let exc = heap.alloc_instance("java/lang/NullPointerException");
                        return Self::handle_athrow_observed(
                            thread,
                            heap,
                            class_loader,
                            exc,
                            observer,
                        );
                    }
                }
                Instruction::MultiANewArray {
                    ref class_name,
                    dimensions,
                } => {
                    let mut counts = Vec::with_capacity(dimensions as usize);
                    let mut negative = false;
                    for _ in 0..dimensions {
                        let cnt = match frame.pop_int() {
                            Ok(c) => c,
                            Err(e) => return StepResult::Error(e),
                        };
                        if cnt < 0 {
                            negative = true;
                        }
                        counts.push(cnt.max(0) as usize);
                    }
                    if negative {
                        let exc = heap.alloc_instance("java/lang/NegativeArraySizeException");
                        return Self::handle_athrow_observed(
                            thread,
                            heap,
                            class_loader,
                            exc,
                            observer,
                        );
                    }
                    counts.reverse();
                    let id = Self::alloc_multi_array(heap, class_name, &counts);
                    frame.push(JavaValue::Object(Some(id)));
                }
                Instruction::IfNull(target) => {
                    let r = match frame.pop_ref() {
                        Ok(r) => r,
                        Err(e) => return StepResult::Error(e),
                    };
                    if r.is_none() {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::IfNonNull(target) => {
                    let r = match frame.pop_ref() {
                        Ok(r) => r,
                        Err(e) => return StepResult::Error(e),
                    };
                    if r.is_some() {
                        if let Some(res) = Self::branch_to(frame, cur_pc, target) {
                            return res;
                        }
                    }
                }
                Instruction::InvalidOpcode(op) => {
                    return StepResult::Error(format!(
                        "VerifyError: illegal bytecode opcode 0x{:02X}",
                        op
                    ));
                }
                Instruction::VerifyError(ref msg) => {
                    return StepResult::Error(format!("VerifyError: {}", msg));
                }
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

    fn alloc_multi_array(heap: &mut Heap, cls: &str, dims: &[usize]) -> ObjectId {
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

    fn check_and_trigger_clinit(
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

    fn throw_npe_observed<O: ExecutionObserver>(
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

    fn throw_aiobe_observed<O: ExecutionObserver>(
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

    fn throw_arithmetic_observed<O: ExecutionObserver>(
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
            if let Some(JavaValue::Int(v)) = stack.last().copied() {
                *stack.last_mut().unwrap() = JavaValue::Long(v as i64);
                return true;
            }
            false
        }
        Instruction::L2I => {
            if let Some(JavaValue::Long(v)) = stack.last().copied() {
                *stack.last_mut().unwrap() = JavaValue::Int(v as i32);
                return true;
            }
            false
        }
        Instruction::LNeg => {
            if let Some(JavaValue::Long(v)) = stack.last().copied() {
                *stack.last_mut().unwrap() = JavaValue::Long(v.wrapping_neg());
                return true;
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
