use crate::heap::value::JavaValue;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Interned identifier for JVM class names, field names, method names, and descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SymbolId(pub u32);

/// Direct O(1) slot index into `InstanceData::slots` for a resolved non-static JVM field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FieldSlot(pub u16);

/// Bidirectional string interning table for zero-allocation symbol comparisons on the VM hot path.
#[derive(Debug, Clone, Default)]
pub struct SymbolTable {
    map: HashMap<Box<str>, SymbolId>,
    entries: Vec<Box<str>>,
}

impl SymbolTable {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn intern(&mut self, s: &str) -> SymbolId {
        if let Some(&id) = self.map.get(s) {
            return id;
        }
        let id = SymbolId(self.entries.len() as u32);
        let boxed: Box<str> = s.into();
        self.entries.push(boxed.clone());
        self.map.insert(boxed, id);
        id
    }

    #[inline]
    pub fn get(&self, s: &str) -> Option<SymbolId> {
        self.map.get(s).copied()
    }

    #[inline]
    pub fn resolve(&self, id: SymbolId) -> Option<&str> {
        self.entries.get(id.0 as usize).map(|s| s.as_ref())
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Pre-computed flat field layout for a resolved JVM class (including inherited fields from superclasses).
#[derive(Debug, Clone, Default)]
pub struct InstanceLayout {
    /// Maps `(owner_class, field_name, descriptor)` to its contiguous `FieldSlot(u16)`.
    pub slots: HashMap<(String, String, String), FieldSlot>,
    /// Default initial values for each slot (cloned once on `New`).
    pub defaults: Vec<JavaValue>,
}

impl InstanceLayout {
    #[inline]
    pub fn len(&self) -> usize {
        self.defaults.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.defaults.is_empty()
    }
}
