use super::instruction::Instruction;
use crate::classfile::attributes::ExceptionTableEntry;
use crate::heap::object::ObjectId;
use crate::heap::value::JavaValue;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Frame {
    pub class_name: String,
    pub method_name: String,
    pub descriptor: String,
    pub instructions: Arc<Vec<Instruction>>,
    pub pc: usize,
    pub locals: Vec<JavaValue>,
    pub stack: Vec<JavaValue>,
    pub exception_table: Vec<ExceptionTableEntry>,
    pub pc_map: Arc<HashMap<u16, usize>>,
    pub sync_monitor: Option<ObjectId>,
    pub last_loop_target: usize,
    pub loop_iteration_count: u32,
    pub method_id: u32,
    pub prev_pc: u32,
}

impl Frame {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        class_name: String,
        method_name: String,
        descriptor: String,
        instructions: Arc<Vec<Instruction>>,
        max_locals: usize,
        max_stack: usize,
        exception_table: Vec<ExceptionTableEntry>,
        pc_map: Arc<HashMap<u16, usize>>,
    ) -> Self {
        Self {
            class_name,
            method_name,
            descriptor,
            instructions,
            pc: 0,
            locals: vec![JavaValue::Int(0); max_locals],
            stack: Vec::with_capacity(max_stack),
            exception_table,
            pc_map,
            sync_monitor: None,
            last_loop_target: usize::MAX,
            loop_iteration_count: 0,
            method_id: 0,
            prev_pc: u32::MAX,
        }
    }

    #[inline]
    pub fn with_method_id(mut self, method_id: u32) -> Self {
        self.method_id = method_id;
        self
    }

    /// Re-initializes a recycled `Frame` in-place, preserving heap capacities of
    /// `class_name`, `method_name`, `descriptor`, `locals`, `stack`, and `exception_table`
    /// to eliminate per-call heap allocations in the bytecode interpreter.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn reuse(
        &mut self,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        instructions: Arc<Vec<Instruction>>,
        max_locals: usize,
        max_stack: usize,
        exception_table: &[ExceptionTableEntry],
        pc_map: Arc<HashMap<u16, usize>>,
        method_id: u32,
    ) {
        self.class_name.clear();
        self.class_name.push_str(class_name);
        self.method_name.clear();
        self.method_name.push_str(method_name);
        self.descriptor.clear();
        self.descriptor.push_str(descriptor);
        self.instructions = instructions;
        self.pc = 0;
        self.locals.clear();
        self.locals.resize(max_locals, JavaValue::Int(0));
        self.stack.clear();
        if self.stack.capacity() < max_stack {
            self.stack.reserve(max_stack - self.stack.len());
        }
        self.exception_table.clear();
        if !exception_table.is_empty() {
            self.exception_table.extend_from_slice(exception_table);
        }
        self.pc_map = pc_map;
        self.sync_monitor = None;
        self.last_loop_target = usize::MAX;
        self.loop_iteration_count = 0;
        self.method_id = method_id;
        self.prev_pc = u32::MAX;
    }

    #[inline(always)]
    pub fn push(&mut self, val: JavaValue) {
        self.stack.push(val);
    }

    #[inline(always)]
    pub fn pop(&mut self) -> Result<JavaValue, String> {
        self.stack
            .pop()
            .ok_or_else(|| "Operand stack underflow".to_string())
    }

    #[inline(always)]
    pub fn peek(&self) -> Result<JavaValue, String> {
        self.stack
            .last()
            .copied()
            .ok_or_else(|| "Operand stack empty".to_string())
    }

    #[inline(always)]
    pub fn pop_int(&mut self) -> Result<i32, String> {
        match self.pop()? {
            JavaValue::Int(v) => Ok(v),
            JavaValue::Object(None) => Ok(0),
            JavaValue::Object(Some(id)) => Ok(id.0 as i32),
            JavaValue::Long(v) => Ok(v as i32),
            JavaValue::Float(v) => Ok(v as i32),
            JavaValue::Double(v) => Ok(v as i32),
        }
    }

    #[inline(always)]
    pub fn pop_long(&mut self) -> Result<i64, String> {
        match self.pop()? {
            JavaValue::Long(v) => Ok(v),
            JavaValue::Int(v) => Ok(v as i64),
            JavaValue::Object(None) => Ok(0),
            JavaValue::Object(Some(id)) => Ok(id.0 as i64),
            JavaValue::Float(v) => Ok(v as i64),
            JavaValue::Double(v) => Ok(v as i64),
        }
    }

    #[inline(always)]
    pub fn pop_float(&mut self) -> Result<f32, String> {
        match self.pop()? {
            JavaValue::Float(v) => Ok(v),
            JavaValue::Int(v) => Ok(v as f32),
            JavaValue::Long(v) => Ok(v as f32),
            JavaValue::Double(v) => Ok(v as f32),
            JavaValue::Object(_) => Ok(0.0),
        }
    }

    #[inline(always)]
    pub fn pop_double(&mut self) -> Result<f64, String> {
        match self.pop()? {
            JavaValue::Double(v) => Ok(v),
            JavaValue::Int(v) => Ok(v as f64),
            JavaValue::Long(v) => Ok(v as f64),
            JavaValue::Float(v) => Ok(v as f64),
            JavaValue::Object(_) => Ok(0.0),
        }
    }

    #[inline(always)]
    pub fn pop_ref(&mut self) -> Result<Option<ObjectId>, String> {
        match self.pop()? {
            JavaValue::Object(v) => Ok(v),
            JavaValue::Int(0) => Ok(None),
            JavaValue::Int(v) => Ok(Some(ObjectId(v as u32))),
            JavaValue::Long(0) => Ok(None),
            JavaValue::Long(v) => Ok(Some(ObjectId(v as u32))),
            JavaValue::Float(_) | JavaValue::Double(_) => Ok(None),
        }
    }

    #[inline(always)]
    pub fn get_local(&self, index: usize) -> JavaValue {
        self.locals.get(index).copied().unwrap_or(JavaValue::Int(0))
    }

    #[inline(always)]
    pub fn set_local(&mut self, index: usize, val: JavaValue) {
        if index >= self.locals.len() {
            self.locals.resize(index + 1, JavaValue::Int(0));
        }
        self.locals[index] = val;
    }
}
