//! Phase 1 Client-Side Tiered JVM-to-WASM JIT Compiler.
//!
//! Compiles hot, pure-integer J2ME methods (`CompactMethod` / `CompactCode`) into
//! standalone, 100% valid WebAssembly MVP binary modules (exporting `"run"`).
//!
//! Architecture:
//! - Static stack-depth dataflow analysis maps each JVM operand stack slot to a
//!   dedicated WASM `i32` local, guaranteeing an empty WASM operand stack across
//!   all basic-block boundaries.
//! - Arbitrary JVM control-flow graphs (`Goto`, `If*`, loops, diamonds) are emitted
//!   via a structured `loop` + nested `block` + `br_table` basic-block dispatcher.
//! - A lightweight thread-local profiler tracks hot method entries (`JIT_HOT_THRESHOLD`)
//!   and queues compiled `.wasm` modules for the host/browser to instantiate and bind
//!   back via `register_jit_slot`.

use super::class_loader::ClassLoader;
use super::compact_code::{CompactMethod, CompactOp};
use super::frame::Frame;
use crate::heap::value::JavaValue;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Alias for `CompactMethod` used by the JIT compiler API.
pub type CompactCode = CompactMethod;

/// Number of method entries before a method is evaluated for Tier-1 WASM JIT compilation.
pub const JIT_HOT_THRESHOLD: u32 = 64;

/// Maximum number of `CompactOp` instructions in a single JIT-compiled method.
const MAX_JIT_OPS: usize = 2048;

/// Maximum JVM operand stack depth supported by the Phase 1 WASM emitter.
const MAX_JIT_STACK: usize = 64;

/// Maximum JVM local variable index supported by the Phase 1 WASM emitter.
const MAX_JIT_LOCALS: usize = 128;

/// Host/browser callback invoked to execute a compiled WASM JIT slot.
pub type JitCallFn = fn(slot: i32, a0: i32, a1: i32, a2: i32, a3: i32) -> i32;

/// Parses a JVM method descriptor for Phase 1 JIT eligibility.
///
/// Accepts up to 4 integer-compatible parameters (`I`, `Z`, `B`, `C`, `S`) and
/// returns `Some((arg_count, returns_int))` where `returns_int` is `true` for
/// integer-compatible return types and `false` for `V` (void).
pub fn parse_jit_signature(descriptor: &str) -> Option<(usize, bool)> {
    let bytes = descriptor.as_bytes();
    if bytes.first() != Some(&b'(') {
        return None;
    }
    let mut i = 1;
    let mut arg_count = 0usize;
    while i < bytes.len() && bytes[i] != b')' {
        match bytes[i] {
            b'I' | b'Z' | b'B' | b'C' | b'S' => {
                arg_count += 1;
                if arg_count > 4 {
                    return None;
                }
                i += 1;
            }
            _ => return None,
        }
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
    Some((arg_count, returns_int))
}

#[inline]
fn op_step(op: CompactOp) -> usize {
    match op {
        CompactOp::ILoadAdd(_)
        | CompactOp::ILoadSub(_)
        | CompactOp::IAddConst(_)
        | CompactOp::ISubConst(_)
        | CompactOp::IAndConst(_)
        | CompactOp::IShrConst(_)
        | CompactOp::IShlConst(_)
        | CompactOp::IMove(_, _) => 2,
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
fn is_supported_op(op: CompactOp, ops_len: usize, returns_int: bool) -> bool {
    match op {
        CompactOp::Nop
        | CompactOp::IConst(_)
        | CompactOp::Pop
        | CompactOp::Dup
        | CompactOp::Swap
        | CompactOp::IAdd
        | CompactOp::ISub
        | CompactOp::IMul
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
        | CompactOp::IShlConst(_) => true,

        CompactOp::ILoad(idx)
        | CompactOp::IStore(idx)
        | CompactOp::IInc(idx, _)
        | CompactOp::ILoadAdd(idx)
        | CompactOp::ILoadSub(idx) => (idx as usize) < MAX_JIT_LOCALS,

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

        // IDiv/IRem are intentionally excluded in Phase 1 to avoid WASM traps on
        // division by zero or INT32_MIN / -1 (preserving exact JVM semantics).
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
        CompactOp::IConst(_) | CompactOp::ILoad(_) => (0, 1),
        CompactOp::IStore(_)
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
        | CompactOp::ILoadAdd(_)
        | CompactOp::ILoadSub(_)
        | CompactOp::IAddConst(_)
        | CompactOp::ISubConst(_)
        | CompactOp::IAndConst(_)
        | CompactOp::IShrConst(_)
        | CompactOp::IShlConst(_) => (1, 1),
        CompactOp::IAdd
        | CompactOp::ISub
        | CompactOp::IMul
        | CompactOp::IShl
        | CompactOp::IShr
        | CompactOp::IUShr
        | CompactOp::IAnd
        | CompactOp::IOr
        | CompactOp::IXor
        | CompactOp::MathMaxI
        | CompactOp::MathMinI => (2, 1),
        CompactOp::IfICmpEq(_)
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

/// Performs static CFG & stack-depth analysis. Returns `None` if the method is
/// not eligible or has any stack underflow / inconsistent merge depth.
fn analyze_method(code: &CompactCode, arg_count: usize, returns_int: bool) -> Option<AnalyzedMethod> {
    if arg_count > 4 || code.ops.is_empty() || code.ops.len() > MAX_JIT_OPS {
        return None;
    }
    let ops = code.ops.as_ref();
    let len = ops.len();

    let mut has_return = false;
    let mut max_locals = arg_count.max(4);
    for &op in ops {
        if !is_supported_op(op, len, returns_int) {
            return None;
        }
        match op {
            CompactOp::IReturn | CompactOp::Return => has_return = true,
            CompactOp::ILoad(i)
            | CompactOp::IStore(i)
            | CompactOp::IInc(i, _)
            | CompactOp::ILoadAdd(i)
            | CompactOp::ILoadSub(i) => {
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

/// Checks whether a `CompactCode` method is eligible for Phase 1 WASM JIT compilation.
pub fn is_jit_eligible(code: &CompactCode, arg_count: usize, returns_int: bool) -> bool {
    analyze_method(code, arg_count, returns_int).is_some()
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
fn emit_br(body: &mut Vec<u8>, depth: u32) {
    body.push(0x0C);
    write_uleb128(body, depth);
}

/// Emits a 100% valid WebAssembly MVP binary module exporting `"run"` with signature
/// `(param i32 i32 i32 i32) (result i32)`.
pub fn emit_wasm_module(
    code: &CompactCode,
    arg_count: usize,
    returns_int: bool,
) -> Option<Vec<u8>> {
    let analyzed = analyze_method(code, arg_count, returns_int)?;
    let ops = code.ops.as_ref();
    let len = ops.len();

    let num_jvm_locals = analyzed.max_locals as u32; // >= 4
    let stack_base = num_jvm_locals;
    let pc_local = stack_base + analyzed.max_stack as u32;
    let tmp_local = pc_local + 1;
    let total_locals = tmp_local + 1;
    let extra_locals = total_locals - 4; // params 0..4 are the first 4 locals

    let num_blocks = analyzed.blocks.len();

    // Build function body instructions.
    let mut expr = Vec::with_capacity(ops.len() * 8 + num_blocks * 12);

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

            match op {
                CompactOp::Nop => {}
                CompactOp::IConst(v) => {
                    emit_i32_const(&mut expr, v);
                    emit_local_set(&mut expr, s_slot(d));
                }
                CompactOp::ILoad(idx) => {
                    emit_local_get(&mut expr, idx as u32);
                    emit_local_set(&mut expr, s_slot(d));
                }
                CompactOp::IStore(idx) => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_set(&mut expr, idx as u32);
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
                    emit_local_get(&mut expr, idx as u32);
                    emit_i32_const(&mut expr, delta as i32);
                    expr.push(0x6A); // i32.add
                    emit_local_set(&mut expr, idx as u32);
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
                    emit_local_get(&mut expr, idx as u32);
                    expr.push(0x6A);
                    emit_local_set(&mut expr, s_slot(d - 1));
                }
                CompactOp::ILoadSub(idx) => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    emit_local_get(&mut expr, idx as u32);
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
                    emit_local_get(&mut expr, src as u32);
                    emit_local_set(&mut expr, dst as u32);
                }
                CompactOp::IReturn => {
                    emit_local_get(&mut expr, s_slot(d - 1));
                    expr.push(0x0F); // return
                    break;
                }
                CompactOp::Return => {
                    emit_i32_const(&mut expr, 0);
                    expr.push(0x0F); // return
                    break;
                }
                CompactOp::Goto(t) => {
                    let target_block = *analyzed.pc_to_block.get(&(t as usize))?;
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
                    // select(target_block, fall_block, cond)
                    emit_local_set(&mut expr, tmp_local);
                    emit_i32_const(&mut expr, target_block as i32);
                    emit_i32_const(&mut expr, fall_block as i32);
                    emit_local_get(&mut expr, tmp_local);
                    expr.push(0x1B); // select
                    emit_local_set(&mut expr, pc_local);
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
                    emit_local_set(&mut expr, tmp_local);
                    emit_i32_const(&mut expr, target_block as i32);
                    emit_i32_const(&mut expr, fall_block as i32);
                    emit_local_get(&mut expr, tmp_local);
                    expr.push(0x1B); // select
                    emit_local_set(&mut expr, pc_local);
                    emit_br(&mut expr, dispatch_depth);
                    break;
                }
                _ => return None,
            }

            let next_pc = pc + step;
            if next_pc >= len {
                emit_i32_const(&mut expr, 0);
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
    emit_i32_const(&mut expr, 0);
    // Close function body
    expr.push(0x0B);

    // Assemble complete WASM binary module.
    let mut wasm = Vec::with_capacity(64 + expr.len());
    // Magic + Version 1
    wasm.extend_from_slice(&[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);

    // Section 1: Type section -> 1 func type: (i32, i32, i32, i32) -> i32
    let type_sec = [
        0x01, // 1 type
        0x60, // func
        0x04, 0x7F, 0x7F, 0x7F, 0x7F, // 4 x i32 params
        0x01, 0x7F, // 1 x i32 result
    ];
    write_section(&mut wasm, 1, &type_sec);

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
        arg_count: usize,
        returns_int: bool,
    },
    Compiled {
        slot: i32,
        arg_count: usize,
        returns_int: bool,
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
        if let Some(JitEntryState::Pending {
            arg_count,
            returns_int,
            ..
        }) = r.entries.get(&key).copied()
        {
            r.entries.insert(
                key,
                JitEntryState::Compiled {
                    slot,
                    arg_count,
                    returns_int,
                },
            );
        }
    });
}

/// Hot-method entry hook called by the interpreter at `pc == 0`.
///
/// Returns `Some(Some(val))` if a compiled `i32`-returning JIT slot executed,
/// `Some(None)` if a compiled `void` JIT slot executed, or `None` to continue
/// interpreting normally.
#[inline]
pub fn try_execute_jit(frame: &Frame, class_loader: &ClassLoader) -> Option<Option<i32>> {
    let code_key = Arc::as_ptr(&frame.instructions) as usize;

    JIT_RUNTIME.with(|rt| {
        let mut r = rt.borrow_mut();
        // Fast bail-out if no host JIT caller is registered.
        let caller = r.caller?;

        match r.entries.get(&code_key).copied() {
            Some(JitEntryState::Compiled {
                slot,
                arg_count,
                returns_int,
            }) => {
                if frame.locals.len() < arg_count {
                    return None;
                }
                let mut args = [0i32; 4];
                for (i, dst) in args.iter_mut().enumerate().take(arg_count) {
                    match frame.locals[i] {
                        JavaValue::Int(v) => *dst = v,
                        _ => return None,
                    }
                }
                // Drop borrow before invoking external host function (re-entrancy safety).
                drop(r);
                let result = caller(slot, args[0], args[1], args[2], args[3]);
                Some(if returns_int { Some(result) } else { None })
            }
            Some(JitEntryState::Ineligible) | Some(JitEntryState::Pending { .. }) => None,
            Some(JitEntryState::Profiling { hits }) => {
                let next_hits = hits.saturating_add(1);
                if next_hits < JIT_HOT_THRESHOLD {
                    r.entries
                        .insert(code_key, JitEntryState::Profiling { hits: next_hits });
                    return None;
                }
                // Reached hot threshold: evaluate & compile once.
                let Some((arg_count, returns_int)) = parse_jit_signature(&frame.descriptor) else {
                    r.entries.insert(code_key, JitEntryState::Ineligible);
                    return None;
                };
                if frame.locals.len() < arg_count
                    || !frame.locals[..arg_count]
                        .iter()
                        .all(|v| matches!(v, JavaValue::Int(_)))
                {
                    r.entries.insert(code_key, JitEntryState::Ineligible);
                    return None;
                }
                let compact = class_loader.get_or_compile_compact(&frame.instructions);
                if let Some(wasm_bytes) = emit_wasm_module(&compact, arg_count, returns_int) {
                    r.next_method_id = r.next_method_id.saturating_add(1);
                    let method_id = r.next_method_id;
                    r.entries.insert(
                        code_key,
                        JitEntryState::Pending {
                            arg_count,
                            returns_int,
                        },
                    );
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
        assert_eq!(parse_jit_signature("()I"), Some((0, true)));
        assert_eq!(parse_jit_signature("(II)I"), Some((2, true)));
        assert_eq!(parse_jit_signature("(IIII)V"), Some((4, false)));
        assert_eq!(parse_jit_signature("(IIIII)I"), None);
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
        assert!(is_jit_eligible(&compact, 2, true));

        let wasm = emit_wasm_module(&compact, 2, true).expect("should emit valid wasm");
        assert_eq!(&wasm[0..8], &[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);
        // Export "run" must be present in binary
        assert!(wasm.windows(3).any(|w| w == b"run"));
    }

    #[test]
    fn test_emit_loop_sum_1_to_n() {
        let compact = make_sum_to_n();
        assert!(is_jit_eligible(&compact, 1, true));
        let wasm = emit_wasm_module(&compact, 1, true).expect("should emit loop wasm");
        assert_eq!(&wasm[0..8], &[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);
        assert!(wasm.len() > 40);
    }

    #[test]
    fn test_idiv_excluded_in_phase1() {
        let instrs = vec![
            Instruction::ILoad(0),
            Instruction::ILoad(1),
            Instruction::IDiv,
            Instruction::IReturn,
        ];
        let compact = compile_compact(&instrs);
        assert!(!is_jit_eligible(&compact, 2, true));
        assert!(emit_wasm_module(&compact, 2, true).is_none());
    }

    #[test]
    fn test_node_webassembly_validate_and_execute_if_available() {
        let compact = make_sum_to_n();
        let wasm = emit_wasm_module(&compact, 1, true).expect("should emit loop wasm");
        let bytes_csv: String = wasm
            .iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let script = format!(
            "const b = new Uint8Array([{}]); \
             if (!WebAssembly.validate(b)) process.exit(2); \
             const m = new WebAssembly.Module(b); \
             const i = new WebAssembly.Instance(m); \
             const r = i.exports.run(100, 0, 0, 0); \
             if (r !== 5050) {{ console.error('got', r); process.exit(3); }}",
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
}
