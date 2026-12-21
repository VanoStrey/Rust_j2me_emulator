//! Compact 8-byte `Copy` bytecode fast-path representation with inline field caching.
//!
//! `Instruction` is 80 bytes (non-`Copy`) because it embeds `String`/`Vec` payloads
//! for field/method/switch metadata. On budget ARM Cortex-A55 CPUs (32 KiB L1 D-cache),
//! scanning 80-byte instructions thrashes the cache.
//!
//! `CompactOp` packs the hottest register/stack/ALU/branch/array/field/math opcodes
//! into exactly **8 bytes** (`Copy`), giving **10× better L1 cache density**.
//! `GetField`/`PutField` use a monomorphic inline cache (`Cell<Option<FieldSlot>>`)
//! so repeated field accesses hit a flat O(1) `Vec` slot without hashing or leaving
//! the inner loop.

use super::instruction::Instruction;
use super::symbol::FieldSlot;
use std::cell::Cell;

#[derive(Debug, Clone)]
pub struct CompactFieldRef {
    pub class_name: String,
    pub field_name: String,
    pub descriptor: String,
    pub typed_key: String,
    /// Monomorphic inline cache storing the resolved flat `FieldSlot` on first hit.
    /// `u32::MAX` sentinel = unresolved; `u32::MAX - 1` = known non-slot (fallback);
    /// otherwise `FieldSlot(v)`.
    cached_slot: Cell<u32>,
    /// Set to `true` once the owning class has completed `<clinit>` (for `GetStatic`).
    pub clinit_done: Cell<bool>,
    /// Monomorphic inline cache for resolved flat `ClassLoader::static_slots` index (`SLOT_UNRESOLVED` = unresolved).
    cached_static_slot: Cell<u32>,
    /// Epoch-validated inline cache for `GetStatic` (0 = empty/invalid).
    cached_static_ver: Cell<u64>,
    cached_static_val: Cell<crate::heap::value::JavaValue>,
}

const SLOT_UNRESOLVED: u32 = u32::MAX;
const SLOT_NO_FLAT: u32 = u32::MAX - 1;

impl CompactFieldRef {
    pub fn new(class_name: String, field_name: String, descriptor: String) -> Self {
        let typed_key = format!("{}:{}", field_name, descriptor);
        Self {
            class_name,
            field_name,
            descriptor,
            typed_key,
            cached_slot: Cell::new(SLOT_UNRESOLVED),
            clinit_done: Cell::new(false),
            cached_static_slot: Cell::new(SLOT_UNRESOLVED),
            cached_static_ver: Cell::new(0),
            cached_static_val: Cell::new(crate::heap::value::JavaValue::Int(0)),
        }
    }

    #[inline(always)]
    pub fn cached_static_slot(&self) -> Option<u32> {
        let v = self.cached_static_slot.get();
        if v == SLOT_UNRESOLVED {
            None
        } else {
            Some(v)
        }
    }

    #[inline(always)]
    pub fn store_static_slot(&self, slot: u32) {
        self.cached_static_slot.set(slot);
    }

    #[inline(always)]
    pub fn cached_static(&self, version: u64) -> Option<crate::heap::value::JavaValue> {
        if version != 0 && self.cached_static_ver.get() == version {
            Some(self.cached_static_val.get())
        } else {
            None
        }
    }

    #[inline(always)]
    pub fn store_static(&self, version: u64, val: crate::heap::value::JavaValue) {
        if version != 0 {
            self.cached_static_val.set(val);
            self.cached_static_ver.set(version);
        }
    }

    #[inline(always)]
    pub fn cached_slot(&self) -> Option<Option<FieldSlot>> {
        match self.cached_slot.get() {
            SLOT_UNRESOLVED => None,
            SLOT_NO_FLAT => Some(None),
            v => Some(Some(FieldSlot(v as u16))),
        }
    }

    #[inline]
    pub fn store_slot(&self, slot: Option<FieldSlot>) {
        let encoded = match slot {
            Some(FieldSlot(i)) => i as u32,
            None => SLOT_NO_FLAT,
        };
        self.cached_slot.set(encoded);
    }
}

#[derive(Debug, Clone)]
pub struct CompactMethod {
    pub ops: Box<[CompactOp]>,
    pub field_refs: Box<[CompactFieldRef]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CompactOp {
    Fallback,
    Nop,
    AConstNull,
    IConst(i32),

    ILoad(u16),
    ALoad(u16),
    IStore(u16),
    AStore(u16),

    IALoad,
    BALoad,
    CALoad,
    SALoad,
    IAStore,
    BAStore,
    CAStore,
    SAStore,
    ArrayLength,

    Pop,
    Dup,
    DupX1,
    Swap,

    IAdd,
    ISub,
    IMul,
    IDiv,
    IRem,
    INeg,
    IShl,
    IShr,
    IUShr,
    IAnd,
    IOr,
    IXor,
    IInc(u16, i16),
    I2B,
    I2C,
    I2S,

    MathMaxI,
    MathMinI,
    MathAbsI,

    GetField(u32),
    PutField(u32),
    GetStatic(u32),
    PutStatic(u32),

    IfEq(u32),
    IfNe(u32),
    IfLt(u32),
    IfGe(u32),
    IfGt(u32),
    IfLe(u32),
    IfICmpEq(u32),
    IfICmpNe(u32),
    IfICmpLt(u32),
    IfICmpGe(u32),
    IfICmpGt(u32),
    IfICmpLe(u32),
    IfNull(u32),
    IfNonNull(u32),
    Goto(u32),
    IReturn,
    Return,

    // Super-instructions (fused 2- and 3-op hot sequences). Original tail ops remain intact
    // at pc+1/pc+2 so branches jumping into the middle execute identically without rewiring.
    BALoadU8,          // BALoad + IConst(255) + IAnd   (pc += 3, exec += 3)
    ILoadAdd(u16),     // ILoad(i) + IAdd               (pc += 2, exec += 2)
    ILoadSub(u16),     // ILoad(i) + ISub               (pc += 2, exec += 2)
    IAddConst(i32),    // IConst(k) + IAdd              (pc += 2, exec += 2)
    ISubConst(i32),    // IConst(k) + ISub              (pc += 2, exec += 2)
    IAndConst(i32),    // IConst(k) + IAnd              (pc += 2, exec += 2)
    IShrConst(i32),    // IConst(k) + IShr              (pc += 2, exec += 2)
    IShlConst(i32),    // IConst(k) + IShl              (pc += 2, exec += 2)
    IMove(u16, u16),   // ILoad(src) + IStore(dst)      (pc += 2, exec += 2)
    ALoad0GetField(u32), // ALoad(0) + GetField(fidx)   (pc += 2, exec += 2)
    ILoadIALoad(u16),  // ILoad(i) + IALoad             (pc += 2, exec += 2)
    ILoadBALoad(u16),  // ILoad(i) + BALoad             (pc += 2, exec += 2)
}

// Compile-time guarantee: 8 CompactOps fit inside a single 64-byte cache line (10× smaller than Instruction).
const _: () = assert!(std::mem::size_of::<CompactOp>() == 8);

#[inline]
fn to_u32_target(t: usize) -> Option<u32> {
    u32::try_from(t).ok()
}

pub fn compile_compact(instrs: &[Instruction]) -> CompactMethod {
    let mut ops = Vec::with_capacity(instrs.len());
    let mut field_refs: Vec<CompactFieldRef> = Vec::new();
    for ins in instrs {
        let op = match ins {
            Instruction::Nop => CompactOp::Nop,
            Instruction::AConstNull => CompactOp::AConstNull,
            Instruction::IConst(v) | Instruction::LdcInt(v) => CompactOp::IConst(*v),
            Instruction::BiPush(v) => CompactOp::IConst(*v as i32),
            Instruction::SiPush(v) => CompactOp::IConst(*v as i32),

            Instruction::ILoad(i) => CompactOp::ILoad(*i),
            Instruction::ALoad(i) => CompactOp::ALoad(*i),
            Instruction::IStore(i) => CompactOp::IStore(*i),
            Instruction::AStore(i) => CompactOp::AStore(*i),

            Instruction::IALoad => CompactOp::IALoad,
            Instruction::BALoad => CompactOp::BALoad,
            Instruction::CALoad => CompactOp::CALoad,
            Instruction::SALoad => CompactOp::SALoad,
            Instruction::IAStore => CompactOp::IAStore,
            Instruction::BAStore => CompactOp::BAStore,
            Instruction::CAStore => CompactOp::CAStore,
            Instruction::SAStore => CompactOp::SAStore,
            Instruction::ArrayLength => CompactOp::ArrayLength,

            Instruction::Pop => CompactOp::Pop,
            Instruction::Dup => CompactOp::Dup,
            Instruction::DupX1 => CompactOp::DupX1,
            Instruction::Swap => CompactOp::Swap,

            Instruction::IAdd => CompactOp::IAdd,
            Instruction::ISub => CompactOp::ISub,
            Instruction::IMul => CompactOp::IMul,
            Instruction::IDiv => CompactOp::IDiv,
            Instruction::IRem => CompactOp::IRem,
            Instruction::INeg => CompactOp::INeg,
            Instruction::IShl => CompactOp::IShl,
            Instruction::IShr => CompactOp::IShr,
            Instruction::IUShr => CompactOp::IUShr,
            Instruction::IAnd => CompactOp::IAnd,
            Instruction::IOr => CompactOp::IOr,
            Instruction::IXor => CompactOp::IXor,
            Instruction::IInc { index, const_val } => match i16::try_from(*const_val) {
                Ok(d) => CompactOp::IInc(*index, d),
                Err(_) => CompactOp::Fallback,
            },
            Instruction::I2B => CompactOp::I2B,
            Instruction::I2C => CompactOp::I2C,
            Instruction::I2S => CompactOp::I2S,

            Instruction::InvokeStatic {
                class_name,
                method_name,
                descriptor,
            } if class_name == "java/lang/Math" => {
                match (method_name.as_str(), descriptor.as_str()) {
                    ("max", "(II)I") => CompactOp::MathMaxI,
                    ("min", "(II)I") => CompactOp::MathMinI,
                    ("abs", "(I)I") => CompactOp::MathAbsI,
                    _ => CompactOp::Fallback,
                }
            }

            Instruction::GetStatic {
                class_name,
                field_name,
                descriptor,
            } => {
                if let Ok(idx) = u32::try_from(field_refs.len()) {
                    field_refs.push(CompactFieldRef::new(
                        class_name.clone(),
                        field_name.clone(),
                        descriptor.clone(),
                    ));
                    CompactOp::GetStatic(idx)
                } else {
                    CompactOp::Fallback
                }
            }
            Instruction::PutStatic {
                class_name,
                field_name,
                descriptor,
            } => {
                if let Ok(idx) = u32::try_from(field_refs.len()) {
                    field_refs.push(CompactFieldRef::new(
                        class_name.clone(),
                        field_name.clone(),
                        descriptor.clone(),
                    ));
                    CompactOp::PutStatic(idx)
                } else {
                    CompactOp::Fallback
                }
            }
            Instruction::GetField {
                class_name,
                field_name,
                descriptor,
            } => {
                if let Ok(idx) = u32::try_from(field_refs.len()) {
                    field_refs.push(CompactFieldRef::new(
                        class_name.clone(),
                        field_name.clone(),
                        descriptor.clone(),
                    ));
                    CompactOp::GetField(idx)
                } else {
                    CompactOp::Fallback
                }
            }
            Instruction::PutField {
                class_name,
                field_name,
                descriptor,
            } => {
                if let Ok(idx) = u32::try_from(field_refs.len()) {
                    field_refs.push(CompactFieldRef::new(
                        class_name.clone(),
                        field_name.clone(),
                        descriptor.clone(),
                    ));
                    CompactOp::PutField(idx)
                } else {
                    CompactOp::Fallback
                }
            }

            Instruction::IfEq(t) => to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfEq),
            Instruction::IfNe(t) => to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfNe),
            Instruction::IfLt(t) => to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfLt),
            Instruction::IfGe(t) => to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfGe),
            Instruction::IfGt(t) => to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfGt),
            Instruction::IfLe(t) => to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfLe),
            Instruction::IfICmpEq(t) => {
                to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfICmpEq)
            }
            Instruction::IfICmpNe(t) => {
                to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfICmpNe)
            }
            Instruction::IfICmpLt(t) => {
                to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfICmpLt)
            }
            Instruction::IfICmpGe(t) => {
                to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfICmpGe)
            }
            Instruction::IfICmpGt(t) => {
                to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfICmpGt)
            }
            Instruction::IfICmpLe(t) => {
                to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfICmpLe)
            }
            Instruction::IfNull(t) => {
                to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfNull)
            }
            Instruction::IfNonNull(t) => {
                to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::IfNonNull)
            }
            Instruction::Goto(t) => to_u32_target(*t).map_or(CompactOp::Fallback, CompactOp::Goto),
            Instruction::IReturn => CompactOp::IReturn,
            Instruction::Return => CompactOp::Return,

            _ => CompactOp::Fallback,
        };
        ops.push(op);
    }

    // Peephole fusion pass: replace head op of hot 2/3-instruction patterns in-place.
    // Tail ops stay untouched so any branch landing at i+1 or i+2 remains 100% valid.
    let len = ops.len();
    for i in 0..len {
        let op0 = ops[i];
        if i + 2 < len
            && matches!(
                (op0, ops[i + 1], ops[i + 2]),
                (CompactOp::BALoad, CompactOp::IConst(255), CompactOp::IAnd)
            )
        {
            ops[i] = CompactOp::BALoadU8;
            continue;
        }
        if i + 1 < len {
            let fused = match (op0, ops[i + 1]) {
                (CompactOp::ILoad(idx), CompactOp::IAdd) => Some(CompactOp::ILoadAdd(idx)),
                (CompactOp::ILoad(idx), CompactOp::ISub) => Some(CompactOp::ILoadSub(idx)),
                (CompactOp::IConst(k), CompactOp::IAdd) => Some(CompactOp::IAddConst(k)),
                (CompactOp::IConst(k), CompactOp::ISub) => Some(CompactOp::ISubConst(k)),
                (CompactOp::IConst(k), CompactOp::IAnd) => Some(CompactOp::IAndConst(k)),
                (CompactOp::IConst(k), CompactOp::IShr) => Some(CompactOp::IShrConst(k)),
                (CompactOp::IConst(k), CompactOp::IShl) => Some(CompactOp::IShlConst(k)),
                (CompactOp::ILoad(src), CompactOp::IStore(dst)) => Some(CompactOp::IMove(src, dst)),
                (CompactOp::ALoad(0), CompactOp::GetField(fidx)) => {
                    Some(CompactOp::ALoad0GetField(fidx))
                }
                (CompactOp::ILoad(idx), CompactOp::IALoad) => Some(CompactOp::ILoadIALoad(idx)),
                (CompactOp::ILoad(idx), CompactOp::BALoad)
                    if !(i + 3 < len
                        && ops[i + 2] == CompactOp::IConst(255)
                        && ops[i + 3] == CompactOp::IAnd) =>
                {
                    Some(CompactOp::ILoadBALoad(idx))
                }
                _ => None,
            };
            if let Some(f) = fused {
                ops[i] = f;
            }
        }
    }

    CompactMethod {
        ops: ops.into_boxed_slice(),
        field_refs: field_refs.into_boxed_slice(),
    }
}
