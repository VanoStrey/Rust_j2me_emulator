//! Slow-path JVM `Instruction` execution extracted from `interpreter.rs`.
//!
//! Marked `#[inline(never)]` so the ultra-hot 8-byte `CompactOp` inner loop in
//! `Interpreter::step_slice_inner` retains a minimal stack frame and fits comfortably
//! in mobile ARM L1 instruction cache (32 KB on Cortex-A53).

use super::class_loader::{parse_param_count, ClassLoader};
use super::instruction::Instruction;
use super::interpreter::{
    ClinitAction, ExecutionObserver, Interpreter, NativeCallHandler, NativeDispatchResult,
    StepResult,
};
use crate::heap::object::{ArrayData, Heap};
use crate::heap::value::JavaValue;
use crate::threads::green_thread::{GreenThread, ThreadState};
use std::sync::Arc;

impl Interpreter {
    #[cold]
    #[inline(never)]
    pub(super) fn step_slow_instruction<O: ExecutionObserver, N: NativeCallHandler>(
        thread: &mut GreenThread,
        class_loader: &mut ClassLoader,
        heap: &mut Heap,
        observer: &mut O,
        native_handler: &mut N,
        instr: &Instruction,
        cur_pc: usize,
    ) -> StepResult {
        macro_rules! pop_val {
            ($expr:expr) => {
                match $expr {
                    Ok(v) => v,
                    Err(e) => return StepResult::Error(e),
                }
            };
        }

        macro_rules! ensure_clinit {
            ($cls:expr) => {
                match Self::check_and_trigger_clinit(thread, class_loader, $cls) {
                    ClinitAction::Proceed => {}
                    ClinitAction::PushedFrames => {
                        return StepResult::Continue;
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

        let Some(frame) = thread.call_stack.last_mut() else {
            thread.state = ThreadState::Terminated;
            return StepResult::ThreadFinished;
        };

            if O::ENABLED
                && !matches!(
                    instr,
                    Instruction::New(_)
                        | Instruction::GetStatic { .. }
                        | Instruction::PutStatic { .. }
                        | Instruction::InvokeStatic { .. }
                )
            {
                let cur_pc_u32 = cur_pc as u32;
                observer.on_edge(frame.method_id, frame.prev_pc, cur_pc_u32);
                frame.prev_pc = cur_pc_u32;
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
                                v[idx] = (val & 1) != 0;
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
                        let cur_pc_u32 = cur_pc as u32;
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
                        let cur_pc_u32 = cur_pc as u32;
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
                                let cur_pc_u32 = cur_pc as u32;
                                observer.on_edge(frame.method_id, frame.prev_pc, cur_pc_u32);
                                frame.prev_pc = cur_pc_u32;
                            }
                            return StepResult::Continue;
                        }
                    }
                    ensure_clinit!(class_name);
                    let Some(frame) = thread.call_stack.last_mut() else {
                        thread.state = ThreadState::Terminated;
                        return StepResult::ThreadFinished;
                    };
                    if O::ENABLED {
                        let cur_pc_u32 = cur_pc as u32;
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
                                        return StepResult::Continue;
                                    }
                                    NativeDispatchResult::Error(e) => return StepResult::Error(e),
                                    NativeDispatchResult::Fallback => {}
                                }
                            }
                            return StepResult::NativeCall(Box::new(super::interpreter::NativeCallData {
                                class_name: method.class_name.clone(),
                                method_name: method_name.clone(),
                                descriptor: descriptor.clone(),
                                receiver: None,
                                args: args_slice.to_vec(),
                            }));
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
                                    return StepResult::Continue;
                                }
                                NativeDispatchResult::Error(e) => return StepResult::Error(e),
                                NativeDispatchResult::Fallback => {}
                            }
                        }
                        // Native method not loaded via bytecode, dispatch to native bridge
                        return StepResult::NativeCall(Box::new(super::interpreter::NativeCallData {
                            class_name: class_name.clone(),
                            method_name: method_name.clone(),
                            descriptor: descriptor.clone(),
                            receiver: None,
                            args: args_slice.to_vec(),
                        }));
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
                                        return StepResult::Continue;
                                    }
                                    NativeDispatchResult::Error(e) => return StepResult::Error(e),
                                    NativeDispatchResult::Fallback => {}
                                }
                            }
                            return StepResult::NativeCall(Box::new(super::interpreter::NativeCallData {
                                class_name: method.class_name.clone(),
                                method_name: method_name.clone(),
                                descriptor: descriptor.clone(),
                                receiver: Some(receiver),
                                args: args_slice.to_vec(),
                            }));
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
                                    return StepResult::Continue;
                                }
                                NativeDispatchResult::Error(e) => return StepResult::Error(e),
                                NativeDispatchResult::Fallback => {}
                            }
                        }
                        return StepResult::NativeCall(Box::new(super::interpreter::NativeCallData {
                            class_name: fallback_owned.unwrap_or_else(|| {
                                std::str::from_utf8(&stack_buf[..stack_len])
                                    .unwrap_or("")
                                    .to_string()
                            }),
                            method_name: method_name.clone(),
                            descriptor: descriptor.clone(),
                            receiver: Some(receiver),
                            args: args_slice.to_vec(),
                        }));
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
                        let cur_pc_u32 = cur_pc as u32;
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

        StepResult::Continue
    }
}
