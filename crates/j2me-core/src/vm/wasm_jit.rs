//! Phase 2 Client-Side Tiered JVM-to-WASM JIT Compiler.
//!
//! Compiles hot integer & primitive-array J2ME methods (`CompactMethod` / `CompactCode`)
//! into standalone, 100% valid WebAssembly MVP binary modules (exporting `"run"` and
//! importing linear memory `("env", "memory")` for zero-copy array access).
//!
//! Architecture:
//! - Static stack-depth dataflow analysis maps each JVM operand stack slot to a
//!   dedicated WASM `i32` local, guaranteeing an empty WASM operand stack across
//!   all basic-block boundaries.
//! - Arbitrary JVM control-flow graphs (`Goto`, `If*`, loops, diamonds) are emitted
//!   via a structured `loop` + nested `block` + `br_table` basic-block dispatcher.
//! - Zero-trap safety: `IDiv`/`IRem` check for divisor `0` (and `INT32_MIN / -1`),
//!   read-only array loads check bounds (`u32 >= len`) and null/type guards, and
//!   CFG back-edges decrement a bounded fuel budget (`JIT_BACKEDGE_FUEL`), returning
//!   a deoptimization sentinel (`1i64 << 32`) instead of trapping or hanging so the
//!   interpreter can execute the method atomically and throw exact JVM exceptions.
//! - A lightweight thread-local profiler tracks hot method entries (`JIT_HOT_THRESHOLD`)
//!   and queues compiled `.wasm` modules for the host/browser to instantiate and bind
//!   back via `register_jit_slot`.

use super::class_loader::ClassLoader;
use super::compact_code::{CompactMethod, CompactOp};
use super::frame::Frame;
use super::symbol::FieldSlot;
use crate::heap::object::{ArrayData, ObjectData};
use crate::heap::value::JavaValue;
use crate::heap::Heap;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Fast lock-free guard so CLI/test/native runs skip TLS borrow on every method entry.
static JIT_CALLER_REGISTERED: AtomicBool = AtomicBool::new(false);

/// Maximum number of distinct `i32` instance fields accessed via `this` in a single JIT method.
pub const MAX_JIT_FIELDS: usize = 8;

/// Sentinel handle stored in `local[0]` for `this` inside instance JIT methods.
const THIS_REF_ID: i32 = -1;

/// Alias for `CompactMethod` used by the JIT compiler API.
pub type CompactCode = CompactMethod;

/// Number of method entries before a method is evaluated for Tier-1 WASM JIT compilation.
pub const JIT_HOT_THRESHOLD: u32 = 64;

/// Maximum number of `CompactOp` instructions in a single JIT-compiled method.
const MAX_JIT_OPS: usize = 2048;

/// Maximum JVM operand stack depth supported by the WASM emitter.
const MAX_JIT_STACK: usize = 64;

/// Maximum JVM local variable index supported by the WASM emitter.
const MAX_JIT_LOCALS: usize = 128;

/// Maximum number of WASM `i32` arguments passed to the exported `"run"` function.
/// Each `Int` parameter uses 1 slot; each primitive array (`[I`, `[B`, `[S`) uses 2 slots (`ptr`, `len`).
const MAX_WASM_ARGS: usize = 6;

/// Packed `i64` return sentinel indicating safe deoptimization back to the interpreter.
/// Upper 32 bits = `1` (deopt), lower 32 bits = `0`.
pub const JIT_DEOPT_SENTINEL: i64 = 1i64 << 32;

/// Maximum CFG back-edges executed per JIT invocation before safely deoptimizing back
/// to the interpreter so cooperative scheduling and infinite-loop yields stay responsive.
pub const JIT_BACKEDGE_FUEL: i32 = 262_144;

/// Maximum number of runtime deoptimizations before a compiled JIT method is
/// permanently marked `Ineligible` to prevent JIT/interpreter thrashing.
pub const MAX_JIT_DEOPTS: u8 = 8;

/// Host/browser callback invoked to execute a compiled WASM JIT slot.
///
/// Return encoding:
/// - Upper 32 bits == `0`: success, lower 32 bits hold the `i32` return value.
/// - Upper 32 bits != `0`: deoptimize (interpreter executes the method normally).
pub type JitCallFn =
    fn(slot: i32, a0: i32, a1: i32, a2: i32, a3: i32, a4: i32, a5: i32) -> i64;

/// Parameter kind supported by the Phase 2 WASM JIT ABI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JitParamKind {
    Int,
    IntArray,
    ByteArray,
    ShortArray,
}

impl JitParamKind {
    #[inline]
    pub fn is_array(self) -> bool {
        !matches!(self, JitParamKind::Int)
    }

    #[inline]
    pub fn wasm_slots(self) -> usize {
        if self.is_array() {
            2
        } else {
            1
        }
    }
}

/// Parsed JVM method signature eligible for Phase 2+ WASM JIT compilation.
///
/// Stored inline as `Copy` (zero heap allocations on hot JIT calls).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JitSignature {
    pub params: [JitParamKind; MAX_WASM_ARGS],
    pub param_len: u8,
    pub returns_int: bool,
    pub is_static: bool,
    pub field_slots: [u16; MAX_JIT_FIELDS],
    pub field_count: u8,
    pub writes_fields: bool,
}

impl JitSignature {
    /// Convenience constructor for static pure-integer signatures `(I..I)I` or `(I..I)V`.
    pub fn pure_int(arg_count: usize, returns_int: bool) -> Self {
        Self {
            params: [JitParamKind::Int; MAX_WASM_ARGS],
            param_len: arg_count.min(MAX_WASM_ARGS) as u8,
            returns_int,
            is_static: true,
            field_slots: [0; MAX_JIT_FIELDS],
            field_count: 0,
            writes_fields: false,
        }
    }

    #[inline]
    pub fn param_slice(&self) -> &[JitParamKind] {
        &self.params[..self.param_len as usize]
    }

    #[inline]
    pub fn wasm_arg_count(&self) -> usize {
        let this_slot = if self.is_static { 0 } else { 1 };
        this_slot + self.param_slice().iter().map(|p| p.wasm_slots()).sum::<usize>()
    }
}

/// Parses a static JVM method descriptor for Phase 2 JIT eligibility.
pub fn parse_jit_signature(descriptor: &str) -> Option<JitSignature> {
    parse_jit_signature_with_static(descriptor, true)
}

/// Parses a JVM method descriptor for Phase 2+ JIT eligibility (static or instance).
///
/// Accepts integer-compatible parameters (`I`, `Z`, `B`, `C`, `S`) and 1D primitive
/// arrays (`[I`, `[B`, `[S`) whose total flattened WASM argument count (including
/// 1 slot for `this` field-scratch pointer on instance methods) does not exceed
/// `MAX_WASM_ARGS` (6), returning `I`/`Z`/`B`/`C`/`S` or `V`.
pub fn parse_jit_signature_with_static(descriptor: &str, is_static: bool) -> Option<JitSignature> {
    let bytes = descriptor.as_bytes();
    if bytes.first() != Some(&b'(') {
        return None;
    }
    let mut i = 1;
    let mut params = [JitParamKind::Int; MAX_WASM_ARGS];
    let mut param_len = 0usize;
    let mut wasm_slots = if is_static { 0usize } else { 1usize };
    while i < bytes.len() && bytes[i] != b')' {
        let kind = match bytes[i] {
            b'I' | b'Z' | b'B' | b'C' | b'S' => {
                i += 1;
                JitParamKind::Int
            }
            b'[' => {
                i += 1;
                if i >= bytes.len() {
                    return None;
                }
                let arr_kind = match bytes[i] {
                    b'I' => JitParamKind::IntArray,
                    b'B' => JitParamKind::ByteArray,
                    b'S' => JitParamKind::ShortArray,
                    _ => return None,
                };
                i += 1;
                arr_kind
            }
            _ => return None,
        };
        wasm_slots += kind.wasm_slots();
        if wasm_slots > MAX_WASM_ARGS || param_len >= MAX_WASM_ARGS {
            return None;
        }
        params[param_len] = kind;
        param_len += 1;
    }
    if i >= bytes.len() || bytes[i] != b')' {
        return None;
    }
    i += 1;
    if i + 1 != bytes.len() {
        return None;
    }
    let returns_int = match bytes[i] {
        b'I' | b'Z' | b'B' | b'C' | b'S' => true,
        b'V' => false,
        _ => return None,
    };
    Some(JitSignature {
        params,
        param_len: param_len as u8,
        returns_int,
        is_static,
        field_slots: [0; MAX_JIT_FIELDS],
        field_count: 0,
        writes_fields: false,
    })
}

#[inline]
fn op_step(op: CompactOp) -> usize {
    match op {
        CompactOp::BALoadU8 => 3,
        CompactOp::ILoadAdd(_)
        | CompactOp::ILoadSub(_)
        | CompactOp::IAddConst(_)
        | CompactOp::ISubConst(_)
        | CompactOp::IAndConst(_)
        | CompactOp::IShrConst(_)
        | CompactOp::IShlConst(_)
        | CompactOp::IMove(_, _)
        | CompactOp::ALoad0GetField(_)
        | CompactOp::ILoadIALoad(_)
        | CompactOp::ILoadBALoad(_) => 2,
        _ => 1,
    }
}

#[inline]
fn branch_target(op: CompactOp) -> Option<usize> {
    match op {
        CompactOp::Goto(t)
        | CompactOp::IfEq(t)
        | CompactOp::IfNe(t)
        | CompactOp::IfLt(t)
        | CompactOp::IfGe(t)
        | CompactOp::IfGt(t)
        | CompactOp::IfLe(t)
        | CompactOp::IfICmpEq(t)
        | CompactOp::IfICmpNe(t)
        | CompactOp::IfICmpLt(t)
        | CompactOp::IfICmpGe(t)
        | CompactOp::IfICmpGt(t)
        | CompactOp::IfICmpLe(t) => Some(t as usize),
        _ => None,
    }
}

#[inline]
fn is_supported_op(
    op: CompactOp,
    ops_len: usize,
    returns_int: bool,
    allow_fields: bool,
    fidx_map: &[Option<u8>],
) -> bool {
    match op {
        CompactOp::Nop
        | CompactOp::IConst(_)
        | CompactOp::Pop
        | CompactOp::Dup
        | CompactOp::Swap
        | CompactOp::IAdd
        | CompactOp::ISub
        | CompactOp::IMul
        | CompactOp::IDiv
        | CompactOp::IRem
        | CompactOp::INeg
        | CompactOp::IShl
        | CompactOp::IShr
        | CompactOp::IUShr
        | CompactOp::IAnd
        | CompactOp::IOr
        | CompactOp::IXor
        | CompactOp::I2B
        | CompactOp::I2C
        | CompactOp::I2S
        | CompactOp::MathMaxI
        | CompactOp::MathMinI
        | CompactOp::MathAbsI
        | CompactOp::IAddConst(_)
        | CompactOp::ISubConst(_)
        | CompactOp::IAndConst(_)
        | CompactOp::IShrConst(_)
        | CompactOp::IShlConst(_)
        | CompactOp::ArrayLength
        | CompactOp::IALoad
        | CompactOp::BALoad
        | CompactOp::BALoadU8
        | CompactOp::SALoad => true,

        CompactOp::GetField(fidx)
        | CompactOp::PutField(fidx)
        | CompactOp::ALoad0GetField(fidx) => {
            allow_fields && fidx_map.get(fidx as usize).copied().flatten().is_some()
        }

        CompactOp::ILoad(idx)
        | CompactOp::IStore(idx)
        | CompactOp::ALoad(idx)
        | CompactOp::AStore(idx)
        | CompactOp::IInc(idx, _)
        | CompactOp::ILoadAdd(idx)
        | CompactOp::ILoadSub(idx)
        | CompactOp::ILoadIALoad(idx)
        | CompactOp::ILoadBALoad(idx) => (idx as usize) < MAX_JIT_LOCALS,

        CompactOp::IMove(src, dst) => {
            (src as usize) < MAX_JIT_LOCALS && (dst as usize) < MAX_JIT_LOCALS
        }

        CompactOp::Goto(t)
        | CompactOp::IfEq(t)
        | CompactOp::IfNe(t)
        | CompactOp::IfLt(t)
        | CompactOp::IfGe(t)
        | CompactOp::IfGt(t)
        | CompactOp::IfLe(t)
        | CompactOp::IfICmpEq(t)
        | CompactOp::IfICmpNe(t)
        | CompactOp::IfICmpLt(t)
        | CompactOp::IfICmpGe(t)
        | CompactOp::IfICmpGt(t)
        | CompactOp::IfICmpLe(t) => (t as usize) < ops_len,

        CompactOp::IReturn => returns_int,
        CompactOp::Return => !returns_int,

        _ => false,
    }
}

/// Returns `(pops, pushes)` for a supported `CompactOp`.
#[inline]
fn stack_effect(op: CompactOp) -> (usize, usize) {
    match op {
        CompactOp::Nop | CompactOp::IInc(_, _) | CompactOp::IMove(_, _) | CompactOp::Goto(_) => {
            (0, 0)
        }
        CompactOp::IConst(_)
        | CompactOp::ILoad(_)
        | CompactOp::ALoad(_)
        | CompactOp::ALoad0GetField(_) => (0, 1),
        CompactOp::IStore(_)
        | CompactOp::AStore(_)
        | CompactOp::Pop
        | CompactOp::IfEq(_)
        | CompactOp::IfNe(_)
        | CompactOp::IfLt(_)
        | CompactOp::IfGe(_)
        | CompactOp::IfGt(_)
        | CompactOp::IfLe(_)
        | CompactOp::IReturn => (1, 0),
        CompactOp::Return => (0, 0),
        CompactOp::Dup => (1, 2),
        CompactOp::Swap => (2, 2),
        CompactOp::INeg
        | CompactOp::I2B
        | CompactOp::I2C
        | CompactOp::I2S
        | CompactOp::MathAbsI
        | CompactOp::ArrayLength
        | CompactOp::GetField(_)
        | CompactOp::ILoadAdd(_)
        | CompactOp::ILoadSub(_)
        | CompactOp::ILoadIALoad(_)
        | CompactOp::ILoadBALoad(_)
        | CompactOp::IAddConst(_)
        | CompactOp::ISubConst(_)
        | CompactOp::IAndConst(_)
        | CompactOp::IShrConst(_)
        | CompactOp::IShlConst(_) => (1, 1),
        CompactOp::IAdd
        | CompactOp::ISub
        | CompactOp::IMul
        | CompactOp::IDiv
        | CompactOp::IRem
        | CompactOp::IShl
        | CompactOp::IShr
        | CompactOp::IUShr
        | CompactOp::IAnd
        | CompactOp::IOr
        | CompactOp::IXor
        | CompactOp::MathMaxI
        | CompactOp::MathMinI
        | CompactOp::IALoad
        | CompactOp::BALoad
        | CompactOp::BALoadU8
        | CompactOp::SALoad => (2, 1),
        CompactOp::PutField(_)
        | CompactOp::IfICmpEq(_)
        | CompactOp::IfICmpNe(_)
        | CompactOp::IfICmpLt(_)
        | CompactOp::IfICmpGe(_)
        | CompactOp::IfICmpGt(_)
        | CompactOp::IfICmpLe(_) => (2, 0),
        _ => (0, 0),
    }
}

struct AnalyzedMethod {
    depths: Vec<Option<usize>>,
    max_stack: usize,
    max_locals: usize,
    blocks: Vec<usize>,
    pc_to_block: HashMap<usize, u32>,
}

/// Resolves `GetField`/`PutField` ops in an instance method to a compact scratch mapping
/// (`fidx -> 0..MAX_JIT_FIELDS`) and populates `sig.field_slots` / `sig.field_count` / `sig.writes_fields`.
/// Returns `None` if any referenced field is non-integer, unresolved, or exceeds `MAX_JIT_FIELDS`.
fn collect_instance_fields(
    code: &CompactCode,
    sig: &mut JitSignature,
    class_loader: Option<&ClassLoader>,
) -> Option<Vec<Option<u8>>> {
    let mut fidx_map = vec![None; code.field_refs.len()];
    let mut field_slots = [0u16; MAX_JIT_FIELDS];
    let mut field_count = 0usize;
    let mut writes_fields = false;

    for &op in code.ops.as_ref() {
        match op {
            CompactOp::IAStore | CompactOp::BAStore | CompactOp::SAStore => {
                // Disallow in-place array stores to guarantee atomic deoptimization on bailout.
                return None;
            }
            CompactOp::GetField(fidx)
            | CompactOp::PutField(fidx)
            | CompactOp::ALoad0GetField(fidx) => {
                if sig.is_static {
                    return None;
                }
                if matches!(op, CompactOp::PutField(_)) {
                    writes_fields = true;
                }
                let fi = fidx as usize;
                let fref = code.field_refs.get(fi)?;
                if !matches!(fref.descriptor.as_str(), "I" | "Z" | "B" | "C" | "S") {
                    return None;
                }
                if fidx_map[fi].is_none() {
                    let slot = match fref.cached_slot() {
                        Some(Some(s)) => s,
                        Some(None) => return None,
                        None => {
                            let cl = class_loader?;
                            let s = cl.resolve_field_slot(
                                &fref.class_name,
                                &fref.field_name,
                                &fref.descriptor,
                            );
                            fref.store_slot(s);
                            s?
                        }
                    };
                    // Deduplicate if two field_refs point to the same FieldSlot.
                    if let Some(pos) = field_slots[..field_count]
                        .iter()
                        .position(|&existing| existing == slot.0)
                    {
                        fidx_map[fi] = Some(pos as u8);
                    } else {
                        if field_count >= MAX_JIT_FIELDS {
                            return None;
                        }
                        field_slots[field_count] = slot.0;
                        fidx_map[fi] = Some(field_count as u8);
                        field_count += 1;
                    }
                }
            }
            _ => {}
        }
    }

    sig.field_slots = field_slots;
    sig.field_count = field_count as u8;
    sig.writes_fields = writes_fields;
    Some(fidx_map)
}

/// Performs static CFG & stack-depth analysis. Returns `None` if the method is
/// not eligible or has any stack underflow / inconsistent merge depth.
fn analyze_method(
    code: &CompactCode,
    sig: &JitSignature,
    fidx_map: &[Option<u8>],
) -> Option<AnalyzedMethod> {
    if sig.wasm_arg_count() > MAX_WASM_ARGS || code.ops.is_empty() || code.ops.len() > MAX_JIT_OPS {
        return None;
    }
    let ops = code.ops.as_ref();
    let len = ops.len();
    let returns_int = sig.returns_int;
    let allow_fields = !sig.is_static;

    let mut has_return = false;
    let param_local_base = if sig.is_static { 0 } else { 1 };
    let mut max_locals = (param_local_base + sig.param_len as usize).max(1);
    for &op in ops {
        if !is_supported_op(op, len, returns_int, allow_fields, fidx_map) {
            return None;
        }
        match op {
            CompactOp::IReturn | CompactOp::Return => has_return = true,
            CompactOp::ILoad(i)
            | CompactOp::IStore(i)
            | CompactOp::ALoad(i)
            | CompactOp::AStore(i)
            | CompactOp::IInc(i, _)
            | CompactOp::ILoadAdd(i)
            | CompactOp::ILoadSub(i)
            | CompactOp::ILoadIALoad(i)
            | CompactOp::ILoadBALoad(i) => {
                max_locals = max_locals.max(i as usize + 1);
            }
            CompactOp::IMove(s, d) => {
                max_locals = max_locals.max(s as usize + 1).max(d as usize + 1);
            }
            _ => {}
        }
    }
    if !has_return {
        return None;
    }

    // BFS stack-depth verification from pc = 0.
    let mut depths: Vec<Option<usize>> = vec![None; len];
    let mut worklist = VecDeque::new();
    depths[0] = Some(0);
    worklist.push_back(0usize);
    let mut max_stack = 0usize;

    let mut leaders = vec![false; len];
    leaders[0] = true;

    while let Some(pc) = worklist.pop_front() {
        let d = depths[pc]?;
        let op = ops[pc];
        let (pops, pushes) = stack_effect(op);
        if d < pops {
            return None;
        }
        let next_d = d - pops + pushes;
        if next_d > MAX_JIT_STACK {
            return None;
        }
        max_stack = max_stack.max(d).max(next_d);

        let step = op_step(op);
        let fallthrough = pc + step;

        match op {
            CompactOp::IReturn | CompactOp::Return => {
                if fallthrough < len {
                    leaders[fallthrough] = true;
                }
            }
            CompactOp::Goto(t) => {
                let target = t as usize;
                leaders[target] = true;
                if fallthrough < len {
                    leaders[fallthrough] = true;
                }
                match depths[target] {
                    None => {
                        depths[target] = Some(next_d);
                        worklist.push_back(target);
                    }
                    Some(prev) if prev != next_d => return None,
                    _ => {}
                }
            }
            _ if branch_target(op).is_some() => {
                let target = branch_target(op)?;
                leaders[target] = true;
                if fallthrough >= len {
                    return None;
                }
                leaders[fallthrough] = true;
                for succ in [target, fallthrough] {
                    match depths[succ] {
                        None => {
                            depths[succ] = Some(next_d);
                            worklist.push_back(succ);
                        }
                        Some(prev) if prev != next_d => return None,
                        _ => {}
                    }
                }
            }
            _ => {
                if fallthrough >= len {
                    // Reached end of method without explicit return.
                    if returns_int {
                        return None;
                    }
                } else {
                    match depths[fallthrough] {
                        None => {
                            depths[fallthrough] = Some(next_d);
                            worklist.push_back(fallthrough);
                        }
                        Some(prev) if prev != next_d => return None,
                        _ => {}
                    }
                }
            }
        }
    }

    // Collect reachable basic-block leaders in ascending order.
    let mut blocks = Vec::new();
    let mut pc_to_block = HashMap::new();
    for (pc, &is_leader) in leaders.iter().enumerate() {
        if is_leader && depths[pc].is_some() {
            let idx = blocks.len() as u32;
            blocks.push(pc);
            pc_to_block.insert(pc, idx);
        }
    }
    if blocks.is_empty() {
        return None;
    }

    Some(AnalyzedMethod {
        depths,
        max_stack,
        max_locals,
        blocks,
        pc_to_block,
    })
}

/// Checks whether a `CompactCode` method is eligible for Phase 2 WASM JIT compilation.
pub fn is_jit_eligible(code: &CompactCode, sig: &JitSignature) -> bool {
    let mut sig_copy = *sig;
    let Some(fidx_map) = collect_instance_fields(code, &mut sig_copy, None) else {
        return false;
    };
    analyze_method(code, &sig_copy, &fidx_map).is_some()
}

// ---------------------------------------------------------------------------
// WebAssembly MVP Binary Emitter
// ---------------------------------------------------------------------------

fn write_uleb128(out: &mut Vec<u8>, mut val: u32) {
    loop {
        let mut byte = (val & 0x7F) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn write_sleb128(out: &mut Vec<u8>, mut val: i32) {
    loop {
        let mut byte = (val & 0x7F) as u8;
        val >>= 7;
        let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
        if !done {
            byte |= 0x80;
        }
        out.push(byte);
        if done {
            break;
        }
    }
}

fn write_sleb128_i64(out: &mut Vec<u8>, mut val: i64) {
    loop {
        let mut byte = (val & 0x7F) as u8;
        val >>= 7;
        let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
        if !done {
            byte |= 0x80;
        }
        out.push(byte);
        if done {
            break;
        }
    }
}

fn write_section(out: &mut Vec<u8>, section_id: u8, payload: &[u8]) {
    out.push(section_id);
    write_uleb128(out, payload.len() as u32);
    out.extend_from_slice(payload);
}

#[inline]
fn emit_local_get(body: &mut Vec<u8>, idx: u32) {
    body.push(0x20);
    write_uleb128(body, idx);
}

#[inline]
fn emit_local_set(body: &mut Vec<u8>, idx: u32) {
    body.push(0x21);
    write_uleb128(body, idx);
}

#[inline]
fn emit_i32_const(body: &mut Vec<u8>, val: i32) {
    body.push(0x41);
    write_sleb128(body, val);
}

#[inline]
fn emit_i64_const(body: &mut Vec<u8>, val: i64) {
    body.push(0x42);
    write_sleb128_i64(body, val);
}

#[inline]
fn emit_return_deopt(body: &mut Vec<u8>) {
    emit_i64_const(body, JIT_DEOPT_SENTINEL);
    body.push(0x0F); // return
}

#[inline]
fn emit_backedge_fuel_check(body: &mut Vec<u8>, fuel_local: u32) {
    // fuel = fuel - 1; if (fuel <= 0) return JIT_DEOPT_SENTINEL;
    emit_local_get(body, fuel_local);
    emit_i32_const(body, 1);
    body.push(0x6B); // i32.sub
    body.push(0x22); // local.tee
    write_uleb128(body, fuel_local);
    emit_i32_const(body, 0);
    body.push(0x4C); // i32.le_s
    body.push(0x04); // if (void)
    body.push(0x40);
    emit_return_deopt(body);
    body.push(0x0B); // end if
}

#[inline]
fn emit_br(body: &mut Vec<u8>, depth: u32) {
    body.push(0x0C);
    write_uleb128(body, depth);
}

/// Emits code that resolves `arr_id` (in `id_local`) against the active array parameters
/// matching `expected_kind` (or any array if `None`).
///
/// On match: sets `out_ptr_local` (if `Some`) and `out_len_local`.
/// On mismatch or null (`arr_id == 0`): returns `JIT_DEOPT_SENTINEL` immediately.
#[allow(clippy::too_many_arguments)]
fn emit_resolve_array(
    expr: &mut Vec<u8>,
    id_local: u32,
    arr_kinds: &[Option<JitParamKind>; 3],
    expected_kind: Option<JitParamKind>,
    arr_ptr_base: u32,
    arr_len_base: u32,
    out_ptr_local: Option<u32>,
    out_len_local: u32,
) {
    let mut matched_ids: [usize; 3] = [0; 3];
    let mut matched_count = 0usize;
    for (idx, kind_opt) in arr_kinds.iter().enumerate() {
        if let Some(k) = kind_opt {
            if expected_kind.is_none() || expected_kind == Some(*k) {
                matched_ids[matched_count] = idx;
                matched_count += 1;
            }
        }
    }
    if matched_count == 0 {
        emit_return_deopt(expr);
        return;
    }

    // Nested if/else chain checking arr_id == (idx + 1).
    for &arr_idx in &matched_ids[..matched_count] {
        emit_local_get(expr, id_local);
        emit_i32_const(expr, (arr_idx + 1) as i32);
        expr.push(0x46); // i32.eq
        expr.push(0x04); // if (void)
        expr.push(0x40);
        if let Some(ptr_dst) = out_ptr_local {
            emit_local_get(expr, arr_ptr_base + arr_idx as u32);
            emit_local_set(expr, ptr_dst);
        }
        emit_local_get(expr, arr_len_base + arr_idx as u32);
        emit_local_set(expr, out_len_local);
        expr.push(0x05); // else
    }
    // None of the valid array IDs matched (null or wrong type) -> deopt.
    emit_return_deopt(expr);
    for _ in 0..matched_count {
        expr.push(0x0B); // end if
    }
}

/// Emits a 100% valid WebAssembly MVP binary module importing `("env", "memory")` and
/// exporting `"run"` with signature `(param i32 i32 i32 i32 i32 i32) (result i64)`.
pub fn emit_wasm_module(code: &CompactCode, sig: &JitSignature) -> Option<Vec<u8>> {
    let mut sig_copy = *sig;
    emit_wasm_module_with_loader(code, &mut sig_copy, None)
}

/// Emits a WebAssembly MVP binary module while resolving any instance `GetField`/`PutField`
/// integer slots against `class_loader` and populating `sig.field_slots`.
pub fn emit_wasm_module_with_loader(
    code: &CompactCode,
    sig: &mut JitSignature,
    class_loader: Option<&ClassLoader>,
) -> Option<Vec<u8>> {
    let fidx_map = collect_instance_fields(code, sig, class_loader)?;
    let analyzed = analyze_method(code, sig, &fidx_map)?;
    let ops = code.ops.as_ref();
    let len = ops.len();

    let wasm_param_count = MAX_WASM_ARGS as u32; // 6
    let jvm_local_base = wasm_param_count;
    let num_jvm_locals = analyzed.max_locals as u32;
    let stack_base = jvm_local_base + num_jvm_locals;
    let pc_local = stack_base + analyzed.max_stack as u32;
    let tmp_local = pc_local + 1;
    let tmp2_local = pc_local + 2;
    let arr_ptr_base = pc_local + 3; // 3 slots for up to 3 array args
    let arr_len_base = arr_ptr_base + 3; // 3 slots for up to 3 array args
    let fields_ptr_local = arr_len_base + 3; // scratch [i32; 8] ptr for `this` fields
    let fuel_local = fields_ptr_local + 1; // CFG back-edge fuel counter
    let total_locals = fuel_local + 1;
    let extra_locals = total_locals - wasm_param_count;

    let num_blocks = analyzed.blocks.len();

    // Build function body instructions.
    let mut expr = Vec::with_capacity(ops.len() * 10 + num_blocks * 12);

    // Initialize CFG back-edge fuel budget so infinite or ultra-long loops safely deopt.
    emit_i32_const(&mut expr, JIT_BACKEDGE_FUEL);
    emit_local_set(&mut expr, fuel_local);

    // Prologue: unpack 6 WASM i32 params into JVM locals, `this` fields ptr, and array (ptr, len) registers.
    let mut arr_kinds: [Option<JitParamKind>; 3] = [None; 3];
    let mut wasm_p = 0u32;
    let mut jvm_param_base = 0usize;
    if !sig.is_static {
        // param[0] = pointer to #[repr(C)] [i32; MAX_JIT_FIELDS] scratch buffer in env.memory.
        emit_local_get(&mut expr, 0);
        emit_local_set(&mut expr, fields_ptr_local);
        // JVM local[0] = sentinel THIS_REF_ID (-1) representing `this`.
        emit_i32_const(&mut expr, THIS_REF_ID);
        emit_local_set(&mut expr, jvm_local_base);
        wasm_p = 1;
        jvm_param_base = 1;
    }
    let mut next_arr_idx = 0usize;
    for (p_idx, &kind) in sig.param_slice().iter().enumerate() {
        let dst_local = jvm_local_base + (jvm_param_base + p_idx) as u32;
        if kind.is_array() {
            let arr_idx = next_arr_idx;
            next_arr_idx += 1;
            arr_kinds[arr_idx] = Some(kind);
            // ptr = param[wasm_p], len = param[wasm_p + 1]
            emit_local_get(&mut expr, wasm_p);
            emit_local_set(&mut expr, arr_ptr_base + arr_idx as u32);
            emit_local_get(&mut expr, wasm_p + 1);
            emit_local_set(&mut expr, arr_len_base + arr_idx as u32);
            // Store 1-based array handle ID in the JVM local slot.
            emit_i32_const(&mut expr, (arr_idx + 1) as i32);
            emit_local_set(&mut expr, dst_local);
            wasm_p += 2;
        } else {
            emit_local_get(&mut expr, wasm_p);
            emit_local_set(&mut expr, dst_local);
            wasm_p += 1;
        }
    }

    // (loop $dispatch
    expr.push(0x03);
    expr.push(0x40);

    // Open N nested blocks: $b_{N-1} ... $b_0
    for _ in 0..num_blocks {
        expr.push(0x02);
        expr.push(0x40);
    }

    // Dispatch on $pc_local via br_table 0 1 ... (N-1) (default: N-1)
    emit_local_get(&mut expr, pc_local);
    expr.push(0x0E); // br_table
    write_uleb128(&mut expr, num_blocks as u32);
    for b_idx in 0..num_blocks {
        write_uleb128(&mut expr, b_idx as u32);
    }
    write_uleb128(&mut expr, (num_blocks - 1) as u32);

    // Emit each basic block body after closing its corresponding block label.
    for (b_idx, &start_pc) in analyzed.blocks.iter().enumerate() {
        // Close $b_{b_idx}
        expr.push(0x0B);

        // From here, $dispatch is at depth `num_blocks - 1 - b_idx`.
        let dispatch_depth = (num_blocks - 1 - b_idx) as u32;

        let mut pc = start_pc;
        loop {
            let d = analyzed.depths[pc]?;
            let op = ops[pc];
            let step = op_step(op);
            let s_slot = |offset: usize| stack_base + offset as u32;
            let j_loc = |idx: u16| jvm_local_base + idx as u32;

            match op {
                CompactOp::Nop => {}
                CompactOp::IConst(v) => {
                    emit_i32_const(&mut expr, v);
                    emit_local_set(&mut expr, s_slot(d));
                }
                CompactOp::ILoad(idx) | CompactOp::ALoad(idx) => {
                    emit_local_get(&mut expr, j_loc(idx));
                    emit_local_set(&mut expr, s_slot(d));
                }
                CompactOp::IStore(idx) | CompactOp::AStore(idx) => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_set(&mut expr, j_loc(idx));
                }
                CompactOp::Pop => {}
                CompactOp::Dup => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_set(&mut expr, s_slot(d));
                }
                CompactOp::Swap => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_set(&mut expr, tmp_local);
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_set(&mut expr, s_slot(d - 1));
                    emit_local_get(&mut expr, tmp_local);
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::IAdd => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x6A); // i32.add
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::ISub => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x6B); // i32.sub
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::IMul => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x6C); // i32.mul
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::IDiv => {
                    // Check divisor == 0 -> safe deopt (interpreter throws ArithmeticException).
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x45); // i32.eqz
                    expr.push(0x04); // if (void)
                    expr.push(0x40);
                    emit_return_deopt(&mut expr);
                    expr.push(0x0B); // end if

                    // Check INT32_MIN / -1 -> JVM returns INT32_MIN without trapping.
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_i32_const(&mut expr, i32::MIN);
                    expr.push(0x46); // i32.eq
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, -1);
                    expr.push(0x46); // i32.eq
                    expr.push(0x71); // i32.and
                    expr.push(0x04); // if (void)
                    expr.push(0x40);
                    emit_i32_const(&mut expr, i32::MIN);
                    emit_local_set(&mut expr, s_slot(d - 2));
                    expr.push(0x05); // else
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x6D); // i32.div_s
                    emit_local_set(&mut expr, s_slot(d - 2));
                    expr.push(0x0B); // end if
                }
                CompactOp::IRem => {
                    // Check divisor == 0 -> safe deopt. (WASM i32.rem_s(INT32_MIN, -1) == 0, no trap.)
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x45); // i32.eqz
                    expr.push(0x04); // if (void)
                    expr.push(0x40);
                    emit_return_deopt(&mut expr);
                    expr.push(0x0B); // end if

                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x6F); // i32.rem_s
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::INeg => {
                    emit_i32_const(&mut expr, 0);
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x6B); // i32.sub
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::IAnd => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x71); // i32.and
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::IOr => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x72); // i32.or
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::IXor => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x73); // i32.xor
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::IShl => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x74); // i32.shl
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::IShr => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x75); // i32.shr_s
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::IUShr => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x76); // i32.shr_u
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::IInc(idx, delta) => {
                    emit_local_get(&mut expr, j_loc(idx));
                    emit_i32_const(&mut expr, delta as i32);
                    expr.push(0x6A); // i32.add
                    emit_local_set(&mut expr, j_loc(idx));
                }
                CompactOp::I2B => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, 24);
                    expr.push(0x74); // i32.shl
                    emit_i32_const(&mut expr, 24);
                    expr.push(0x75); // i32.shr_s
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::I2C => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, 0xFFFF);
                    expr.push(0x71); // i32.and
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::I2S => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, 16);
                    expr.push(0x74); // i32.shl
                    emit_i32_const(&mut expr, 16);
                    expr.push(0x75); // i32.shr_s
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::MathMaxI => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x4A); // i32.gt_s
                    expr.push(0x1B); // select
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::MathMinI => {
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x48); // i32.lt_s
                    expr.push(0x1B); // select
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::MathAbsI => {
                    emit_i32_const(&mut expr, 0);
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x6B); // 0 - a
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, 0);
                    expr.push(0x48); // a < 0
                    expr.push(0x1B); // select
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::ILoadAdd(idx) => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_get(&mut expr, j_loc(idx));
                    expr.push(0x6A);
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::ILoadSub(idx) => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_get(&mut expr, j_loc(idx));
                    expr.push(0x6B);
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::IAddConst(k) => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, k);
                    expr.push(0x6A);
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::ISubConst(k) => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, k);
                    expr.push(0x6B);
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::IAndConst(k) => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, k);
                    expr.push(0x71);
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::IShrConst(k) => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, k);
                    expr.push(0x75);
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::IShlConst(k) => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, k);
                    expr.push(0x74);
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::IMove(src, dst) => {
                    emit_local_get(&mut expr, j_loc(src));
                    emit_local_set(&mut expr, j_loc(dst));
                }
                CompactOp::ArrayLength => {
                    // Stack: [..., arr_id] -> [..., len]
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_set(&mut expr, tmp_local);
                    emit_resolve_array(
                        &mut expr,
                        tmp_local,
                        &arr_kinds,
                        None,
                        arr_ptr_base,
                        arr_len_base,
                        None,
                        s_slot(d - 1),
                    );
                }
                CompactOp::IALoad
                | CompactOp::BALoad
                | CompactOp::BALoadU8
                | CompactOp::SALoad => {
                    // Stack: [..., arr_id, index] -> [..., val]
                    let (expected_kind, shift, load_op, align) = match op {
                        CompactOp::IALoad => (JitParamKind::IntArray, 2u8, 0x28u8, 2u8),
                        CompactOp::BALoad => (JitParamKind::ByteArray, 0u8, 0x2Cu8, 0u8),
                        CompactOp::BALoadU8 => (JitParamKind::ByteArray, 0u8, 0x2Du8, 0u8),
                        CompactOp::SALoad => (JitParamKind::ShortArray, 1u8, 0x2Eu8, 1u8),
                        _ => unreachable!(),
                    };
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_set(&mut expr, tmp_local);
                    emit_resolve_array(
                        &mut expr,
                        tmp_local,
                        &arr_kinds,
                        Some(expected_kind),
                        arr_ptr_base,
                        arr_len_base,
                        Some(tmp_local),
                        tmp2_local,
                    );
                    // Unsigned bounds check: (index as u32) >= (len as u32) -> deopt
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_get(&mut expr, tmp2_local);
                    expr.push(0x4F); // i32.ge_u
                    expr.push(0x04); // if (void)
                    expr.push(0x40);
                    emit_return_deopt(&mut expr);
                    expr.push(0x0B); // end if

                    // addr = ptr + (index << shift)
                    emit_local_get(&mut expr, tmp_local);
                    emit_local_get(&mut expr, s_slot(d - 1));
                    if shift > 0 {
                        emit_i32_const(&mut expr, shift as i32);
                        expr.push(0x74); // i32.shl
                    }
                    expr.push(0x6A); // i32.add
                    expr.push(load_op);
                    expr.push(align);
                    expr.push(0x00); // offset 0
                    emit_local_set(&mut expr, s_slot(d - 2));
                }
                CompactOp::ILoadIALoad(lidx) | CompactOp::ILoadBALoad(lidx) => {
                    // Stack: [..., arr_id] -> [..., val]; index comes from local `lidx`.
                    let (expected_kind, shift, load_op, align) = match op {
                        CompactOp::ILoadIALoad(_) => (JitParamKind::IntArray, 2u8, 0x28u8, 2u8),
                        CompactOp::ILoadBALoad(_) => (JitParamKind::ByteArray, 0u8, 0x2Cu8, 0u8),
                        _ => unreachable!(),
                    };
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_set(&mut expr, tmp_local);
                    emit_resolve_array(
                        &mut expr,
                        tmp_local,
                        &arr_kinds,
                        Some(expected_kind),
                        arr_ptr_base,
                        arr_len_base,
                        Some(tmp_local),
                        tmp2_local,
                    );
                    emit_local_get(&mut expr, j_loc(lidx));
                    emit_local_get(&mut expr, tmp2_local);
                    expr.push(0x4F); // i32.ge_u
                    expr.push(0x04); // if (void)
                    expr.push(0x40);
                    emit_return_deopt(&mut expr);
                    expr.push(0x0B); // end if

                    emit_local_get(&mut expr, tmp_local);
                    emit_local_get(&mut expr, j_loc(lidx));
                    if shift > 0 {
                        emit_i32_const(&mut expr, shift as i32);
                        expr.push(0x74); // i32.shl
                    }
                    expr.push(0x6A); // i32.add
                    expr.push(load_op);
                    expr.push(align);
                    expr.push(0x00);
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::ALoad0GetField(fidx) => {
                    let scratch_idx = fidx_map.get(fidx as usize).copied().flatten()? as u32;
                    emit_local_get(&mut expr, j_loc(0));
                    emit_i32_const(&mut expr, THIS_REF_ID);
                    expr.push(0x47); // i32.ne
                    expr.push(0x04); // if (void)
                    expr.push(0x40);
                    emit_return_deopt(&mut expr);
                    expr.push(0x0B); // end
                    emit_local_get(&mut expr, fields_ptr_local);
                    expr.push(0x28); // i32.load
                    write_uleb128(&mut expr, 2); // align = 4
                    write_uleb128(&mut expr, scratch_idx * 4);
                    emit_local_set(&mut expr, s_slot(d));
                }
                CompactOp::GetField(fidx) => {
                    let scratch_idx = fidx_map.get(fidx as usize).copied().flatten()? as u32;
                    // Guard: objref must be `this` (THIS_REF_ID); null or other object -> safe deopt.
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_i32_const(&mut expr, THIS_REF_ID);
                    expr.push(0x47); // i32.ne
                    expr.push(0x04); // if (void)
                    expr.push(0x40);
                    emit_return_deopt(&mut expr);
                    expr.push(0x0B); // end
                    // Load i32 from fields_ptr_local + scratch_idx * 4
                    emit_local_get(&mut expr, fields_ptr_local);
                    expr.push(0x28); // i32.load
                    write_uleb128(&mut expr, 2); // align = 4
                    write_uleb128(&mut expr, scratch_idx * 4);
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::PutField(fidx) => {
                    let scratch_idx = fidx_map.get(fidx as usize).copied().flatten()? as u32;
                    // Stack: [..., objref (d-2), val (d-1)]
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_i32_const(&mut expr, THIS_REF_ID);
                    expr.push(0x47); // i32.ne
                    expr.push(0x04); // if (void)
                    expr.push(0x40);
                    emit_return_deopt(&mut expr);
                    expr.push(0x0B); // end
                    emit_local_get(&mut expr, fields_ptr_local);
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x36); // i32.store
                    write_uleb128(&mut expr, 2); // align = 4
                    write_uleb128(&mut expr, scratch_idx * 4);
                }
                CompactOp::IReturn => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0xAD); // i64.extend_i32_u (upper 32 bits = 0 => OK)
                    expr.push(0x0F); // return
                    break;
                }
                CompactOp::Return => {
                    emit_i64_const(&mut expr, 0);
                    expr.push(0x0F); // return
                    break;
                }
                CompactOp::Goto(t) => {
                    let target_block = *analyzed.pc_to_block.get(&(t as usize))?;
                    if target_block <= b_idx as u32 {
                        emit_backedge_fuel_check(&mut expr, fuel_local);
                    }
                    emit_i32_const(&mut expr, target_block as i32);
                    emit_local_set(&mut expr, pc_local);
                    emit_br(&mut expr, dispatch_depth);
                    break;
                }
                CompactOp::IfEq(t)
                | CompactOp::IfNe(t)
                | CompactOp::IfLt(t)
                | CompactOp::IfGe(t)
                | CompactOp::IfGt(t)
                | CompactOp::IfLe(t) => {
                    let target_block = *analyzed.pc_to_block.get(&(t as usize))?;
                    let fall_block = *analyzed.pc_to_block.get(&(pc + step))?;
                    // Push condition: 1 if branch taken, 0 otherwise.
                    emit_local_get(&mut expr, s_slot(d - 1));
                    match op {
                        CompactOp::IfEq(_) => expr.push(0x45), // i32.eqz
                        CompactOp::IfNe(_) => {
                            emit_i32_const(&mut expr, 0);
                            expr.push(0x47); // i32.ne
                        }
                        CompactOp::IfLt(_) => {
                            emit_i32_const(&mut expr, 0);
                            expr.push(0x48); // i32.lt_s
                        }
                        CompactOp::IfGe(_) => {
                            emit_i32_const(&mut expr, 0);
                            expr.push(0x4E); // i32.ge_s
                        }
                        CompactOp::IfGt(_) => {
                            emit_i32_const(&mut expr, 0);
                            expr.push(0x4A); // i32.gt_s
                        }
                        CompactOp::IfLe(_) => {
                            emit_i32_const(&mut expr, 0);
                            expr.push(0x4C); // i32.le_s
                        }
                        _ => unreachable!(),
                    }
                    if target_block <= b_idx as u32 {
                        // Taken branch is a CFG back-edge: decrement fuel only on back-edge.
                        expr.push(0x04); // if (void)
                        expr.push(0x40);
                        emit_backedge_fuel_check(&mut expr, fuel_local);
                        emit_i32_const(&mut expr, target_block as i32);
                        emit_local_set(&mut expr, pc_local);
                        expr.push(0x05); // else
                        emit_i32_const(&mut expr, fall_block as i32);
                        emit_local_set(&mut expr, pc_local);
                        expr.push(0x0B); // end if
                    } else {
                        // select(target_block, fall_block, cond)
                        emit_local_set(&mut expr, tmp_local);
                        emit_i32_const(&mut expr, target_block as i32);
                        emit_i32_const(&mut expr, fall_block as i32);
                        emit_local_get(&mut expr, tmp_local);
                        expr.push(0x1B); // select
                        emit_local_set(&mut expr, pc_local);
                    }
                    emit_br(&mut expr, dispatch_depth);
                    break;
                }
                CompactOp::IfICmpEq(t)
                | CompactOp::IfICmpNe(t)
                | CompactOp::IfICmpLt(t)
                | CompactOp::IfICmpGe(t)
                | CompactOp::IfICmpGt(t)
                | CompactOp::IfICmpLe(t) => {
                    let target_block = *analyzed.pc_to_block.get(&(t as usize))?;
                    let fall_block = *analyzed.pc_to_block.get(&(pc + step))?;
                    emit_local_get(&mut expr, s_slot(d - 2));
                    emit_local_get(&mut expr, s_slot(d - 1));
                    match op {
                        CompactOp::IfICmpEq(_) => expr.push(0x46), // i32.eq
                        CompactOp::IfICmpNe(_) => expr.push(0x47), // i32.ne
                        CompactOp::IfICmpLt(_) => expr.push(0x48), // i32.lt_s
                        CompactOp::IfICmpGe(_) => expr.push(0x4E), // i32.ge_s
                        CompactOp::IfICmpGt(_) => expr.push(0x4A), // i32.gt_s
                        CompactOp::IfICmpLe(_) => expr.push(0x4C), // i32.le_s
                        _ => unreachable!(),
                    }
                    if target_block <= b_idx as u32 {
                        // Taken branch is a CFG back-edge: decrement fuel only on back-edge.
                        expr.push(0x04); // if (void)
                        expr.push(0x40);
                        emit_backedge_fuel_check(&mut expr, fuel_local);
                        emit_i32_const(&mut expr, target_block as i32);
                        emit_local_set(&mut expr, pc_local);
                        expr.push(0x05); // else
                        emit_i32_const(&mut expr, fall_block as i32);
                        emit_local_set(&mut expr, pc_local);
                        expr.push(0x0B); // end if
                    } else {
                        emit_local_set(&mut expr, tmp_local);
                        emit_i32_const(&mut expr, target_block as i32);
                        emit_i32_const(&mut expr, fall_block as i32);
                        emit_local_get(&mut expr, tmp_local);
                        expr.push(0x1B); // select
                        emit_local_set(&mut expr, pc_local);
                    }
                    emit_br(&mut expr, dispatch_depth);
                    break;
                }
                _ => return None,
            }

            let next_pc = pc + step;
            if next_pc >= len {
                emit_i64_const(&mut expr, 0);
                expr.push(0x0F); // return
                break;
            }
            if let Some(&next_block) = analyzed.pc_to_block.get(&next_pc) {
                emit_i32_const(&mut expr, next_block as i32);
                emit_local_set(&mut expr, pc_local);
                emit_br(&mut expr, dispatch_depth);
                break;
            }
            pc = next_pc;
        }
    }

    // Close $dispatch loop
    expr.push(0x0B);
    // Fallback return value (unreachable in practice, required by WASM validator)
    emit_i64_const(&mut expr, 0);
    // Close function body
    expr.push(0x0B);

    // Assemble complete WASM binary module.
    let mut wasm = Vec::with_capacity(96 + expr.len());
    // Magic + Version 1
    wasm.extend_from_slice(&[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);

    // Section 1: Type section -> 1 func type: (i32, i32, i32, i32, i32, i32) -> i64
    let type_sec = [
        0x01, // 1 type
        0x60, // func
        0x06, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, 0x7F, // 6 x i32 params
        0x01, 0x7E, // 1 x i64 result
    ];
    write_section(&mut wasm, 1, &type_sec);

    // Section 2: Import section -> ("env", "memory") memory min=0
    let import_sec = [
        0x01, // 1 import
        0x03, b'e', b'n', b'v', // module "env"
        0x06, b'm', b'e', b'm', b'o', b'r', b'y', // field "memory"
        0x02, // kind: memory
        0x00, 0x00, // limits: flags=0 (min only), min=0 pages
    ];
    write_section(&mut wasm, 2, &import_sec);

    // Section 3: Function section -> 1 function of type 0
    write_section(&mut wasm, 3, &[0x01, 0x00]);

    // Section 7: Export section -> export "run" as func 0
    let export_sec = [
        0x01, // 1 export
        0x03, b'r', b'u', b'n', // "run"
        0x00, // kind: func
        0x00, // func index 0
    ];
    write_section(&mut wasm, 7, &export_sec);

    // Section 10: Code section
    let mut func_body = Vec::with_capacity(8 + expr.len());
    if extra_locals > 0 {
        write_uleb128(&mut func_body, 1); // 1 local declaration group
        write_uleb128(&mut func_body, extra_locals);
        func_body.push(0x7F); // i32
    } else {
        write_uleb128(&mut func_body, 0);
    }
    func_body.extend_from_slice(&expr);

    let mut code_sec = Vec::with_capacity(8 + func_body.len());
    write_uleb128(&mut code_sec, 1); // 1 function body
    write_uleb128(&mut code_sec, func_body.len() as u32);
    code_sec.extend_from_slice(&func_body);
    write_section(&mut wasm, 10, &code_sec);

    Some(wasm)
}

// ---------------------------------------------------------------------------
// Lightweight Tiered JIT Profiler & Runtime Registry
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
enum JitEntryState {
    Profiling {
        hits: u32,
    },
    Pending {
        sig: JitSignature,
    },
    Compiled {
        slot: i32,
        sig: JitSignature,
        deopts: u8,
    },
    Ineligible,
}

#[derive(Default)]
struct JitRuntime {
    caller: Option<JitCallFn>,
    entries: HashMap<usize, JitEntryState>,
    method_id_to_key: HashMap<i32, usize>,
    pending_jobs: VecDeque<(i32, Vec<u8>)>,
    next_method_id: i32,
}

thread_local! {
    static JIT_RUNTIME: RefCell<JitRuntime> = RefCell::new(JitRuntime::default());
}

/// Registers the host/browser JIT execution callback (called once from `j2me-wasm`).
pub fn set_jit_caller(caller: Option<JitCallFn>) {
    JIT_CALLER_REGISTERED.store(caller.is_some(), Ordering::Relaxed);
    JIT_RUNTIME.with(|rt| {
        rt.borrow_mut().caller = caller;
    });
}

/// Resets all profiler counters, pending jobs, and compiled slot mappings.
pub fn reset_jit_runtime() {
    JIT_RUNTIME.with(|rt| {
        let mut r = rt.borrow_mut();
        r.entries.clear();
        r.method_id_to_key.clear();
        r.pending_jobs.clear();
        r.next_method_id = 0;
    });
}

/// Pops the next compiled `(method_id, wasm_bytes)` job ready for browser instantiation.
pub fn poll_jit_job() -> Option<(i32, Vec<u8>)> {
    JIT_RUNTIME.with(|rt| rt.borrow_mut().pending_jobs.pop_front())
}

/// Binds a browser-instantiated WASM module `slot` to `method_id`.
/// Passing `slot < 0` marks the method as ineligible so it will not be retried.
pub fn register_jit_slot(method_id: i32, slot: i32) {
    JIT_RUNTIME.with(|rt| {
        let mut r = rt.borrow_mut();
        let Some(&key) = r.method_id_to_key.get(&method_id) else {
            return;
        };
        if slot < 0 {
            r.entries.insert(key, JitEntryState::Ineligible);
            return;
        }
        if let Some(JitEntryState::Pending { sig }) = r.entries.get(&key).copied() {
            r.entries.insert(
                key,
                JitEntryState::Compiled {
                    slot,
                    sig,
                    deopts: 0,
                },
            );
        }
    });
}

/// Packs JVM `frame.locals` into 6 WASM `i32` arguments according to `sig`.
/// For instance methods, also validates `this` and populates `field_scratch` from `Heap`.
/// Returns `None` if any argument/field is null or has an incompatible runtime type
/// (safe fallback to interpreter).
#[inline]
fn pack_jit_args(
    frame: &Frame,
    sig: &JitSignature,
    heap: &Heap,
    field_scratch: &mut [i32; MAX_JIT_FIELDS],
) -> Option<([i32; MAX_WASM_ARGS], Option<crate::heap::object::ObjectId>)> {
    let param_local_base = if sig.is_static { 0 } else { 1 };
    let needed_locals = param_local_base + sig.param_len as usize;
    if frame.locals.len() < needed_locals {
        return None;
    }
    let mut args = [0i32; MAX_WASM_ARGS];
    let mut wp = 0usize;
    let mut this_id_out = None;

    if !sig.is_static {
        let this_id = match frame.locals[0] {
            JavaValue::Object(Some(id)) => id,
            _ => return None,
        };
        this_id_out = Some(this_id);
        let fc = sig.field_count as usize;
        if fc > 0 {
            for (k, dst) in field_scratch.iter_mut().enumerate().take(fc) {
                let val = heap.get_field_slot(this_id, FieldSlot(sig.field_slots[k]))?;
                match val {
                    JavaValue::Int(v) => *dst = v,
                    _ => return None,
                }
            }
            args[0] = field_scratch.as_mut_ptr() as usize as i32;
        }
        wp = 1;
    }

    for (i, &kind) in sig.param_slice().iter().enumerate() {
        let local_val = frame.locals[param_local_base + i];
        match kind {
            JitParamKind::Int => match local_val {
                JavaValue::Int(v) => {
                    args[wp] = v;
                    wp += 1;
                }
                _ => return None,
            },
            JitParamKind::IntArray | JitParamKind::ByteArray | JitParamKind::ShortArray => {
                let obj_id = match local_val {
                    JavaValue::Object(Some(id)) => id,
                    _ => return None,
                };
                let (ptr, len) = match (kind, heap.get(obj_id)?) {
                    (JitParamKind::IntArray, ObjectData::Array(ArrayData::Int(v))) => {
                        (v.as_ptr() as usize, v.len())
                    }
                    (JitParamKind::ByteArray, ObjectData::Array(ArrayData::Byte(v))) => {
                        (v.as_ptr() as usize, v.len())
                    }
                    (JitParamKind::ShortArray, ObjectData::Array(ArrayData::Short(v))) => {
                        (v.as_ptr() as usize, v.len())
                    }
                    _ => return None,
                };
                if len > i32::MAX as usize {
                    return None;
                }
                args[wp] = ptr as i32;
                args[wp + 1] = len as i32;
                wp += 2;
            }
        }
    }
    Some((args, this_id_out))
}

/// Hot-method entry hook called by the interpreter at `pc == 0`.
///
/// Returns `Some(Some(val))` if a compiled `i32`-returning JIT slot executed,
/// `Some(None)` if a compiled `void` JIT slot executed, or `None` to continue
/// interpreting normally (including on safe deoptimization).
#[inline]
pub fn try_execute_jit(
    frame: &Frame,
    class_loader: &ClassLoader,
    heap: &mut Heap,
) -> Option<Option<i32>> {
    // Lock-free fast bail-out when no host JIT caller is registered (CLI / native tests).
    if !JIT_CALLER_REGISTERED.load(Ordering::Relaxed) {
        return None;
    }
    let code_key = Arc::as_ptr(&frame.instructions) as usize;

    JIT_RUNTIME.with(|rt| {
        let mut r = rt.borrow_mut();
        let caller = r.caller?;

        match r.entries.get(&code_key).copied() {
            Some(JitEntryState::Compiled { slot, sig, deopts }) => {
                let mut field_scratch = [0i32; MAX_JIT_FIELDS];
                let Some((args, this_id_opt)) = pack_jit_args(frame, &sig, heap, &mut field_scratch)
                else {
                    let next_deopts = deopts.saturating_add(1);
                    if next_deopts >= MAX_JIT_DEOPTS {
                        r.entries.insert(code_key, JitEntryState::Ineligible);
                    } else {
                        r.entries.insert(
                            code_key,
                            JitEntryState::Compiled {
                                slot,
                                sig,
                                deopts: next_deopts,
                            },
                        );
                    }
                    return None;
                };
                // Drop borrow before invoking external host function (re-entrancy safety).
                drop(r);
                let packed = caller(slot, args[0], args[1], args[2], args[3], args[4], args[5]);
                let status = (packed >> 32) as i32;
                if status != 0 {
                    // Safe atomic deoptimization: skip field writeback, record deopt, and let interpreter run.
                    let mut r2 = rt.borrow_mut();
                    if let Some(JitEntryState::Compiled {
                        deopts: cur_deopts, ..
                    }) = r2.entries.get_mut(&code_key)
                    {
                        let updated = cur_deopts.saturating_add(1);
                        if updated >= MAX_JIT_DEOPTS {
                            r2.entries.insert(code_key, JitEntryState::Ineligible);
                        } else {
                            *cur_deopts = updated;
                        }
                    }
                    return None;
                }
                if sig.writes_fields {
                    if let Some(this_id) = this_id_opt {
                        for (k, &val) in field_scratch
                            .iter()
                            .enumerate()
                            .take(sig.field_count as usize)
                        {
                            heap.set_field_slot(
                                this_id,
                                FieldSlot(sig.field_slots[k]),
                                JavaValue::Int(val),
                            );
                        }
                    }
                }
                let result = packed as i32;
                Some(if sig.returns_int { Some(result) } else { None })
            }
            Some(JitEntryState::Ineligible) | Some(JitEntryState::Pending { .. }) => None,
            Some(JitEntryState::Profiling { hits }) => {
                let next_hits = hits.saturating_add(1);
                if next_hits < JIT_HOT_THRESHOLD {
                    r.entries
                        .insert(code_key, JitEntryState::Profiling { hits: next_hits });
                    return None;
                }
                // Reached hot threshold: verify static vs instance and compile once.
                let Some(method) = class_loader.find_method(
                    &frame.class_name,
                    &frame.method_name,
                    &frame.descriptor,
                ) else {
                    r.entries.insert(code_key, JitEntryState::Ineligible);
                    return None;
                };
                let is_static = method.is_static();
                let Some(mut sig) = parse_jit_signature_with_static(&frame.descriptor, is_static)
                else {
                    r.entries.insert(code_key, JitEntryState::Ineligible);
                    return None;
                };
                let needed_locals = (if is_static { 0 } else { 1 }) + sig.param_len as usize;
                if frame.locals.len() < needed_locals {
                    r.entries.insert(code_key, JitEntryState::Ineligible);
                    return None;
                }
                let compact = class_loader.get_or_compile_compact(&frame.instructions);
                if let Some(wasm_bytes) =
                    emit_wasm_module_with_loader(&compact, &mut sig, Some(class_loader))
                {
                    r.next_method_id = r.next_method_id.saturating_add(1);
                    let method_id = r.next_method_id;
                    r.entries.insert(code_key, JitEntryState::Pending { sig });
                    r.method_id_to_key.insert(method_id, code_key);
                    r.pending_jobs.push_back((method_id, wasm_bytes));
                } else {
                    r.entries.insert(code_key, JitEntryState::Ineligible);
                }
                None
            }
            None => {
                r.entries
                    .insert(code_key, JitEntryState::Profiling { hits: 1 });
                None
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::compact_code::compile_compact;
    use crate::vm::instruction::Instruction;

    fn make_sum_to_n() -> CompactCode {
        // int sum(int n) {
        //   int acc = 0; // local 1
        //   int i = 1;   // local 2
        //   while (i <= n) {
        //     acc += i;
        //     i++;
        //   }
        //   return acc;
        // }
        let instrs = vec![
            Instruction::IConst(0),                  // 0
            Instruction::IStore(1),                  // 1: acc = 0
            Instruction::IConst(1),                  // 2
            Instruction::IStore(2),                  // 3: i = 1
            Instruction::ILoad(2),                   // 4: loop header: load i
            Instruction::ILoad(0),                   // 5: load n
            Instruction::IfICmpGt(13),               // 6: if i > n goto 13
            Instruction::ILoad(1),                   // 7: load acc
            Instruction::ILoad(2),                   // 8: load i
            Instruction::IAdd,                       // 9: acc + i
            Instruction::IStore(1),                  // 10: acc = acc + i
            Instruction::IInc {
                index: 2,
                const_val: 1,
            }, // 11: i++
            Instruction::Goto(4),                    // 12: goto loop header
            Instruction::ILoad(1),                   // 13: load acc
            Instruction::IReturn,                    // 14: return acc
        ];
        compile_compact(&instrs)
    }

    #[test]
    fn test_parse_jit_signature() {
        assert_eq!(parse_jit_signature("()I"), Some(JitSignature::pure_int(0, true)));
        assert_eq!(parse_jit_signature("(II)I"), Some(JitSignature::pure_int(2, true)));
        assert_eq!(parse_jit_signature("(IIIIII)V"), Some(JitSignature::pure_int(6, false)));
        assert_eq!(parse_jit_signature("(IIIIIII)I"), None);
        let s1 = parse_jit_signature("([II)I").expect("([II)I");
        assert_eq!(s1.param_slice(), &[JitParamKind::IntArray, JitParamKind::Int]);
        assert!(s1.returns_int && s1.is_static);

        let s2 = parse_jit_signature("([B[S[I)V").expect("([B[S[I)V");
        assert_eq!(
            s2.param_slice(),
            &[JitParamKind::ByteArray, JitParamKind::ShortArray, JitParamKind::IntArray]
        );
        assert!(!s2.returns_int);

        // Instance method uses 1 WASM slot for `this` field-scratch pointer -> max 5 int args
        let inst_ok = parse_jit_signature_with_static("(IIIII)I", false).expect("5 ints + this");
        assert!(!inst_ok.is_static && inst_ok.wasm_arg_count() == 6);
        assert_eq!(parse_jit_signature_with_static("(IIIIII)I", false), None);

        // 3 arrays (6 slots) + 1 int = 7 slots -> rejected
        assert_eq!(parse_jit_signature("([I[I[II)V"), None);
        assert_eq!(parse_jit_signature("(Ljava/lang/String;)I"), None);
        assert_eq!(parse_jit_signature("(I)J"), None);
    }

    #[test]
    fn test_emit_arithmetic_wasm_valid_header_and_sections() {
        let instrs = vec![
            Instruction::ILoad(0),
            Instruction::ILoad(1),
            Instruction::IAdd,
            Instruction::IConst(3),
            Instruction::IMul,
            Instruction::IReturn,
        ];
        let compact = compile_compact(&instrs);
        let sig = JitSignature::pure_int(2, true);
        assert!(is_jit_eligible(&compact, &sig));

        let wasm = emit_wasm_module(&compact, &sig).expect("should emit valid wasm");
        assert_eq!(&wasm[0..8], &[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);
        // Export "run" and import "memory" must be present in binary
        assert!(wasm.windows(3).any(|w| w == b"run"));
        assert!(wasm.windows(6).any(|w| w == b"memory"));
    }

    #[test]
    fn test_emit_loop_sum_1_to_n() {
        let compact = make_sum_to_n();
        let sig = JitSignature::pure_int(1, true);
        assert!(is_jit_eligible(&compact, &sig));
        let wasm = emit_wasm_module(&compact, &sig).expect("should emit loop wasm");
        assert_eq!(&wasm[0..8], &[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);
        assert!(wasm.len() > 40);
    }

    #[test]
    fn test_node_webassembly_validate_and_execute_if_available() {
        let compact = make_sum_to_n();
        let sig = JitSignature::pure_int(1, true);
        let wasm = emit_wasm_module(&compact, &sig).expect("should emit loop wasm");
        let bytes_csv: String = wasm
            .iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let script = format!(
            "const b = new Uint8Array([{}]); \
             if (!WebAssembly.validate(b)) process.exit(2); \
             const mem = new WebAssembly.Memory({{ initial: 1 }}); \
             const m = new WebAssembly.Module(b); \
             const i = new WebAssembly.Instance(m, {{ env: {{ memory: mem }} }}); \
             const packed = i.exports.run(100, 0, 0, 0, 0, 0); \
             const status = Number(packed >> 32n); \
             const val = Number(BigInt.asIntN(32, packed)); \
             if (status !== 0 || val !== 5050) {{ console.error('got', status, val); process.exit(3); }}",
            bytes_csv
        );
        if let Ok(status) = std::process::Command::new("node")
            .arg("-e")
            .arg(&script)
            .status()
        {
            assert!(
                status.success(),
                "Node WebAssembly.validate/execute failed with {:?}",
                status
            );
        }
    }

    #[test]
    fn test_node_safe_idiv_and_irem_with_deopt() {
        // int div(int a, int b) { return a / b; }
        let div_compact = compile_compact(&[
            Instruction::ILoad(0),
            Instruction::ILoad(1),
            Instruction::IDiv,
            Instruction::IReturn,
        ]);
        // int rem(int a, int b) { return a % b; }
        let rem_compact = compile_compact(&[
            Instruction::ILoad(0),
            Instruction::ILoad(1),
            Instruction::IRem,
            Instruction::IReturn,
        ]);
        let sig = JitSignature::pure_int(2, true);
        let div_wasm = emit_wasm_module(&div_compact, &sig).expect("IDiv should compile");
        let rem_wasm = emit_wasm_module(&rem_compact, &sig).expect("IRem should compile");

        let div_csv: String = div_wasm.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(",");
        let rem_csv: String = rem_wasm.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(",");

        let script = format!(
            "const mem = new WebAssembly.Memory({{ initial: 1 }}); \
             const bDiv = new Uint8Array([{}]); \
             const bRem = new Uint8Array([{}]); \
             if (!WebAssembly.validate(bDiv) || !WebAssembly.validate(bRem)) process.exit(2); \
             const fDiv = new WebAssembly.Instance(new WebAssembly.Module(bDiv), {{ env: {{ memory: mem }} }}).exports.run; \
             const fRem = new WebAssembly.Instance(new WebAssembly.Module(bRem), {{ env: {{ memory: mem }} }}).exports.run; \
             const unpack = (p) => [Number(p >> 32n), Number(BigInt.asIntN(32, p))]; \
             // Normal division & remainder \
             let [s, v] = unpack(fDiv(42, 5, 0, 0, 0, 0)); \
             if (s !== 0 || v !== 8) process.exit(3); \
             [s, v] = unpack(fRem(42, 5, 0, 0, 0, 0)); \
             if (s !== 0 || v !== 2) process.exit(4); \
             // Division by zero -> deopt (status=1), NO trap \
             [s, v] = unpack(fDiv(42, 0, 0, 0, 0, 0)); \
             if (s !== 1) process.exit(5); \
             [s, v] = unpack(fRem(42, 0, 0, 0, 0, 0)); \
             if (s !== 1) process.exit(6); \
             // INT32_MIN / -1 -> INT32_MIN (status=0), NO trap \
             [s, v] = unpack(fDiv(-2147483648, -1, 0, 0, 0, 0)); \
             if (s !== 0 || v !== -2147483648) process.exit(7); \
             [s, v] = unpack(fRem(-2147483648, -1, 0, 0, 0, 0)); \
             if (s !== 0 || v !== 0) process.exit(8);",
            div_csv, rem_csv
        );
        if let Ok(status) = std::process::Command::new("node")
            .arg("-e")
            .arg(&script)
            .status()
        {
            assert!(
                status.success(),
                "Node safe IDiv/IRem test failed with {:?}",
                status
            );
        }
    }

    #[test]
    fn test_node_int_array_loop_and_bounds_deopt() {
        // Read-only array loop (atomic deopt safe — no in-place array stores):
        // int sumArray(int[] arr, int count) {
        //   int sum = 0; // local 2
        //   int i = 0;   // local 3
        //   while (i < count) {
        //     sum += arr[i];
        //     i++;
        //   }
        //   return sum + arr.length;
        // }
        let loop_instrs = vec![
            Instruction::IConst(0),                  // 0
            Instruction::IStore(2),                  // 1: sum = 0
            Instruction::IConst(0),                  // 2
            Instruction::IStore(3),                  // 3: i = 0
            Instruction::ILoad(3),                   // 4: loop: i
            Instruction::ILoad(1),                   // 5: count
            Instruction::IfICmpGe(15),               // 6: if i >= count goto 15
            Instruction::ILoad(2),                   // 7: sum
            Instruction::ALoad(0),                   // 8: arr
            Instruction::ILoad(3),                   // 9: i
            Instruction::IALoad,                     // 10: arr[i]
            Instruction::IAdd,                       // 11: sum + arr[i]
            Instruction::IStore(2),                  // 12: sum = sum + arr[i]
            Instruction::IInc {
                index: 3,
                const_val: 1,
            }, // 13: i++
            Instruction::Goto(4),                    // 14: goto loop
            Instruction::ILoad(2),                   // 15: sum
            Instruction::ALoad(0),                   // 16: arr
            Instruction::ArrayLength,                // 17: arr.length
            Instruction::IAdd,                       // 18: sum + arr.length
            Instruction::IReturn,                    // 19: return
        ];
        let compact = compile_compact(&loop_instrs);
        let sig = parse_jit_signature("([II)I").expect("([II)I should parse");
        assert!(is_jit_eligible(&compact, &sig));
        let wasm = emit_wasm_module(&compact, &sig).expect("read-only int[] loop should compile");
        let csv: String = wasm.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(",");

        let script = format!(
            "const b = new Uint8Array([{}]); \
             if (!WebAssembly.validate(b)) process.exit(2); \
             const mem = new WebAssembly.Memory({{ initial: 1 }}); \
             const view = new Int32Array(mem.buffer); \
             // Place int[4] = [10, 20, 30, 40] at byte offset 64 (index 16) \
             view[16] = 10; view[17] = 20; view[18] = 30; view[19] = 40; \
             const run = new WebAssembly.Instance(new WebAssembly.Module(b), {{ env: {{ memory: mem }} }}).exports.run; \
             const unpack = (p) => [Number(p >> 32n), Number(BigInt.asIntN(32, p))]; \
             let [s, v] = unpack(run(64, 4, 4, 0, 0, 0)); \
             if (s !== 0 || v !== 104) {{ console.error('bad sum', s, v); process.exit(3); }} \
             // Array remains untouched (read-only JIT) \
             if (view[16] !== 10 || view[17] !== 20 || view[18] !== 30 || view[19] !== 40) process.exit(4); \
             // Out-of-bounds count=5 -> safe deopt (status=1), NO trap \
             [s, v] = unpack(run(64, 4, 5, 0, 0, 0)); \
             if (s !== 1) {{ console.error('expected deopt', s, v); process.exit(5); }}",
            csv
        );
        if let Ok(status) = std::process::Command::new("node")
            .arg("-e")
            .arg(&script)
            .status()
        {
            assert!(
                status.success(),
                "Node int[] array loop & bounds deopt test failed with {:?}",
                status
            );
        }
    }

    #[test]
    fn test_jit_rejects_array_stores() {
        let cases: &[(&str, Instruction)] = &[
            ("([II)V", Instruction::IAStore),
            ("([BI)V", Instruction::BAStore),
            ("([SI)V", Instruction::SAStore),
        ];
        for (desc, store_op) in cases {
            let instrs = vec![
                Instruction::ALoad(0),
                Instruction::IConst(0),
                Instruction::ILoad(1),
                store_op.clone(),
                Instruction::Return,
            ];
            let compact = compile_compact(&instrs);
            let sig = parse_jit_signature(desc).expect("signature should parse");
            assert!(
                !is_jit_eligible(&compact, &sig),
                "JIT must reject {:?} to preserve atomic deopt",
                store_op
            );
            assert!(
                emit_wasm_module(&compact, &sig).is_none(),
                "emit_wasm_module must return None for {:?}",
                store_op
            );

            // Instance method variant must also be rejected
            let mut inst_sig = parse_jit_signature_with_static(desc, false)
                .expect("instance signature should parse");
            assert!(
                emit_wasm_module_with_loader(&compact, &mut inst_sig, None).is_none(),
                "instance emit_wasm_module_with_loader must reject {:?}",
                store_op
            );
        }
    }

    #[test]
    fn test_node_infinite_loop_fuel_deopt() {
        // 1. Unconditional Goto back-edge infinite loop:
        // int spin(int exitEarly) {
        //   if (exitEarly != 0) return 7;
        //   int i = 0;
        //   while (true) { i++; }
        // }
        let goto_spin = compile_compact(&[
            Instruction::ILoad(0),     // 0
            Instruction::IfEq(4),      // 1: if exitEarly == 0 enter infinite loop
            Instruction::IConst(7),    // 2
            Instruction::IReturn,      // 3
            Instruction::IConst(0),    // 4
            Instruction::IStore(1),    // 5: i = 0
            Instruction::IInc {
                index: 1,
                const_val: 1,
            }, // 6: loop header: i++
            Instruction::Goto(6),      // 7: unconditional back-edge
        ]);
        // 2. Conditional IfICmpLt back-edge loop (counts to n):
        // int countUp(int n) {
        //   int i = 0;
        //   do { i++; } while (i < n);
        //   return i;
        // }
        let cond_backedge = compile_compact(&[
            Instruction::IConst(0),    // 0
            Instruction::IStore(1),    // 1: i = 0
            Instruction::IInc {
                index: 1,
                const_val: 1,
            }, // 2: loop header: i++
            Instruction::ILoad(1),     // 3: i
            Instruction::ILoad(0),     // 4: n
            Instruction::IfICmpLt(2),  // 5: conditional back-edge if i < n
            Instruction::ILoad(1),     // 6
            Instruction::IReturn,      // 7
        ]);

        let sig = JitSignature::pure_int(1, true);
        let spin_wasm = emit_wasm_module(&goto_spin, &sig).expect("goto loop should compile");
        let cond_wasm =
            emit_wasm_module(&cond_backedge, &sig).expect("conditional back-edge loop should compile");
        // Verify fuel constant (262_144) is encoded via i32.const in SLEB128 ([0x41, 0x80, 0x80, 0x10])
        assert!(spin_wasm.windows(4).any(|w| w == [0x41, 0x80, 0x80, 0x10]));
        assert!(cond_wasm.windows(4).any(|w| w == [0x41, 0x80, 0x80, 0x10]));

        let spin_csv: String = spin_wasm
            .iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let cond_csv: String = cond_wasm
            .iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(",");

        let script = format!(
            "const mem = new WebAssembly.Memory({{ initial: 1 }}); \
             const bSpin = new Uint8Array([{}]); \
             const bCond = new Uint8Array([{}]); \
             if (!WebAssembly.validate(bSpin) || !WebAssembly.validate(bCond)) process.exit(2); \
             const fSpin = new WebAssembly.Instance(new WebAssembly.Module(bSpin), {{ env: {{ memory: mem }} }}).exports.run; \
             const fCond = new WebAssembly.Instance(new WebAssembly.Module(bCond), {{ env: {{ memory: mem }} }}).exports.run; \
             const unpack = (p) => [Number(p >> 32n), Number(BigInt.asIntN(32, p))]; \
             // Early exit without hitting back-edge -> normal return 7 \
             let [s, v] = unpack(fSpin(1, 0, 0, 0, 0, 0)); \
             if (s !== 0 || v !== 7) process.exit(3); \
             // Infinite Goto loop -> deopts once fuel (262144) expires \
             [s, v] = unpack(fSpin(0, 0, 0, 0, 0, 0)); \
             if (s !== 1) {{ console.error('expected fuel deopt for Goto loop', s, v); process.exit(4); }} \
             // Bounded conditional back-edge loop (100 < 262144) -> normal return 100 \
             [s, v] = unpack(fCond(100, 0, 0, 0, 0, 0)); \
             if (s !== 0 || v !== 100) {{ console.error('bad cond loop', s, v); process.exit(5); }} \
             // Ultra-long conditional back-edge loop (300000 > 262144) -> safe fuel deopt \
             [s, v] = unpack(fCond(300000, 0, 0, 0, 0, 0)); \
             if (s !== 1) {{ console.error('expected fuel deopt for cond loop', s, v); process.exit(6); }}",
            spin_csv, cond_csv
        );
        if let Ok(status) = std::process::Command::new("node")
            .arg("-e")
            .arg(&script)
            .status()
        {
            assert!(
                status.success(),
                "Node infinite loop fuel deopt test failed with {:?}",
                status
            );
        }
    }

    #[test]
    fn test_jit_deopt_thrash_marks_ineligible() {
        use std::sync::atomic::AtomicU32;

        static DEOPT_CALLS: AtomicU32 = AtomicU32::new(0);
        fn always_deopt_caller(
            _slot: i32,
            _a0: i32,
            _a1: i32,
            _a2: i32,
            _a3: i32,
            _a4: i32,
            _a5: i32,
        ) -> i64 {
            DEOPT_CALLS.fetch_add(1, Ordering::Relaxed);
            JIT_DEOPT_SENTINEL
        }

        struct JitTestGuard;
        impl Drop for JitTestGuard {
            fn drop(&mut self) {
                reset_jit_runtime();
                set_jit_caller(None);
            }
        }
        let _guard = JitTestGuard;

        DEOPT_CALLS.store(0, Ordering::Relaxed);
        reset_jit_runtime();
        set_jit_caller(Some(always_deopt_caller));

        let instrs = Arc::new(vec![Instruction::ILoad(0), Instruction::IReturn]);
        let mut class_loader = ClassLoader::new();
        class_loader.predecoded_methods.insert(
            (
                "com/test/Thrash".to_string(),
                "work".to_string(),
                "(I)I".to_string(),
            ),
            Arc::new(crate::vm::class_loader::PredecodedMethod {
                method_id: 1,
                class_name: "com/test/Thrash".to_string(),
                name: "work".to_string(),
                descriptor: "(I)I".to_string(),
                access_flags: crate::classfile::class_file::ACC_STATIC,
                max_locals: 1,
                max_stack: 1,
                instructions: Arc::clone(&instrs),
                pc_map: Arc::new(HashMap::new()),
                exception_table: Vec::new(),
            }),
        );

        let mut frame = Frame::new(
            "com/test/Thrash".to_string(),
            "work".to_string(),
            "(I)I".to_string(),
            Arc::clone(&instrs),
            1,
            1,
            Vec::new(),
            Arc::new(HashMap::new()),
        );
        frame.set_local(0, JavaValue::Int(42));
        let mut heap = Heap::new();

        // Warm up to JIT_HOT_THRESHOLD to enqueue compilation.
        for _ in 0..JIT_HOT_THRESHOLD {
            assert!(try_execute_jit(&frame, &class_loader, &mut heap).is_none());
        }
        let (method_id, wasm) = poll_jit_job().expect("hot method should queue JIT job");
        assert!(!wasm.is_empty());
        register_jit_slot(method_id, 0);

        // First MAX_JIT_DEOPTS (8) calls hit the compiled slot and deopt; subsequent calls
        // must bypass the host caller because the slot transitioned to Ineligible.
        for _ in 0..(MAX_JIT_DEOPTS as usize + 4) {
            assert!(try_execute_jit(&frame, &class_loader, &mut heap).is_none());
        }
        assert_eq!(DEOPT_CALLS.load(Ordering::Relaxed), MAX_JIT_DEOPTS as u32);

        let code_key = Arc::as_ptr(&frame.instructions) as usize;
        let is_ineligible = JIT_RUNTIME.with(|rt| {
            matches!(
                rt.borrow().entries.get(&code_key),
                Some(JitEntryState::Ineligible)
            )
        });
        assert!(
            is_ineligible,
            "method must transition to Ineligible after {} deopts",
            MAX_JIT_DEOPTS
        );
    }

    #[test]
    fn test_node_instance_getfield_putfield_and_atomic_deopt() {
        // Instance method:
        // int step(int dt) {
        //   this.x = this.x + this.vx * dt;
        //   return this.x / dt; // deopts cleanly if dt == 0
        // }
        let instrs = vec![
            Instruction::ALoad(0), // 0: this (for PutField)
            Instruction::ALoad(0), // 1: this
            Instruction::GetField {
                class_name: "Player".to_string(),
                field_name: "x".to_string(),
                descriptor: "I".to_string(),
            }, // 2
            Instruction::ALoad(0), // 3: this
            Instruction::GetField {
                class_name: "Player".to_string(),
                field_name: "vx".to_string(),
                descriptor: "I".to_string(),
            }, // 4
            Instruction::ILoad(1), // 5: dt
            Instruction::IMul,     // 6
            Instruction::IAdd,     // 7
            Instruction::PutField {
                class_name: "Player".to_string(),
                field_name: "x".to_string(),
                descriptor: "I".to_string(),
            }, // 8
            Instruction::ALoad(0), // 9: this
            Instruction::GetField {
                class_name: "Player".to_string(),
                field_name: "x".to_string(),
                descriptor: "I".to_string(),
            }, // 10
            Instruction::ILoad(1), // 11: dt
            Instruction::IDiv,     // 12
            Instruction::IReturn,  // 13
        ];
        let compact = compile_compact(&instrs);
        // Pre-populate cached FieldSlots on compact.field_refs (x -> slot 3, vx -> slot 7)
        for fref in compact.field_refs.iter() {
            let slot = if fref.field_name == "x" { FieldSlot(3) } else { FieldSlot(7) };
            fref.store_slot(Some(slot));
        }

        let mut sig =
            parse_jit_signature_with_static("(I)I", false).expect("instance (I)I should parse");
        let wasm = emit_wasm_module_with_loader(&compact, &mut sig, None)
            .expect("instance GetField/PutField method should compile");
        assert_eq!(sig.field_count, 2);
        assert_eq!(sig.field_slots[0], 3);
        assert_eq!(sig.field_slots[1], 7);
        assert!(sig.writes_fields);

        let csv: String = wasm.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(",");
        let script = format!(
            "const b = new Uint8Array([{}]); \
             if (!WebAssembly.validate(b)) process.exit(2); \
             const mem = new WebAssembly.Memory({{ initial: 1 }}); \
             const view = new Int32Array(mem.buffer); \
             // Scratch fields at byte offset 32 (index 8): x=100, vx=25 \
             view[8] = 100; view[9] = 25; \
             const run = new WebAssembly.Instance(new WebAssembly.Module(b), {{ env: {{ memory: mem }} }}).exports.run; \
             const unpack = (p) => [Number(p >> 32n), Number(BigInt.asIntN(32, p))]; \
             // dt = 4 => x = 100 + 25*4 = 200, return 200/4 = 50 \
             let [s, v] = unpack(run(32, 4, 0, 0, 0, 0)); \
             if (s !== 0 || v !== 50 || view[8] !== 200) {{ console.error('bad field step', s, v, view[8]); process.exit(3); }} \
             // dt = 0 => IDiv by 0 -> safe deopt (status=1) \
             [s, v] = unpack(run(32, 0, 0, 0, 0, 0)); \
             if (s !== 1) {{ console.error('expected deopt on dt=0', s, v); process.exit(4); }}",
            csv
        );
        if let Ok(status) = std::process::Command::new("node")
            .arg("-e")
            .arg(&script)
            .status()
        {
            assert!(
                status.success(),
                "Node instance GetField/PutField test failed with {:?}",
                status
            );
        }
    }
}
