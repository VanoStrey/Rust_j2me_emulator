use super::value::JavaValue;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ObjectId(pub u32);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ArrayData {
    Boolean(Vec<bool>),
    Byte(Vec<i8>),
    Char(Vec<u16>),
    Short(Vec<i16>),
    Int(Vec<i32>),
    Long(Vec<i64>),
    Float(Vec<f32>),
    Double(Vec<f64>),
    Reference(Vec<Option<ObjectId>>),
}

impl ArrayData {
    pub fn len(&self) -> usize {
        match self {
            ArrayData::Boolean(v) => v.len(),
            ArrayData::Byte(v) => v.len(),
            ArrayData::Char(v) => v.len(),
            ArrayData::Short(v) => v.len(),
            ArrayData::Int(v) => v.len(),
            ArrayData::Long(v) => v.len(),
            ArrayData::Float(v) => v.len(),
            ArrayData::Double(v) => v.len(),
            ArrayData::Reference(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn byte_size(&self) -> usize {
        match self {
            ArrayData::Boolean(v) => v.len(),
            ArrayData::Byte(v) => v.len(),
            ArrayData::Char(v) => v.len() * 2,
            ArrayData::Short(v) => v.len() * 2,
            ArrayData::Int(v) => v.len() * 4,
            ArrayData::Long(v) => v.len() * 8,
            ArrayData::Float(v) => v.len() * 4,
            ArrayData::Double(v) => v.len() * 8,
            ArrayData::Reference(v) => v.len() * 4,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceData {
    pub class_name: String,
    pub fields: HashMap<String, JavaValue>,
    /// Contiguous O(1) flat slot array for resolved JVM class fields (`FieldSlot(u16)`).
    #[serde(default)]
    pub slots: Vec<JavaValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ObjectData {
    Instance(InstanceData),
    Array(ArrayData),
    String(String),
}

impl ObjectData {
    pub fn as_string(&self) -> Option<&str> {
        match self {
            ObjectData::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_instance(&self) -> Option<&InstanceData> {
        match self {
            ObjectData::Instance(inst) => Some(inst),
            _ => None,
        }
    }

    pub fn as_instance_mut(&mut self) -> Option<&mut InstanceData> {
        match self {
            ObjectData::Instance(inst) => Some(inst),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&ArrayData> {
        match self {
            ObjectData::Array(arr) => Some(arr),
            _ => None,
        }
    }

    pub fn as_array_mut(&mut self) -> Option<&mut ArrayData> {
        match self {
            ObjectData::Array(arr) => Some(arr),
            _ => None,
        }
    }

    pub fn estimated_bytes(&self) -> usize {
        match self {
            ObjectData::Instance(inst) => {
                32 + inst.class_name.len() + inst.fields.len() * 24 + inst.slots.len() * 16
            }
            ObjectData::Array(arr) => 24 + arr.byte_size(),
            ObjectData::String(s) => 24 + s.len() * 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Heap {
    slots: Vec<Option<ObjectData>>,
    pub free_list: VecDeque<u32>,
    string_pool: HashMap<String, ObjectId>,
    array_types: HashMap<ObjectId, String>,
    pub total_allocations: u64,
}

impl Default for Heap {
    fn default() -> Self {
        Self::new()
    }
}

impl Heap {
    pub fn new() -> Self {
        // Reserve index 0 as sentinel
        Self {
            slots: vec![None],
            free_list: VecDeque::new(),
            string_pool: HashMap::new(),
            array_types: HashMap::new(),
            total_allocations: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn live_objects(&self) -> usize {
        self.slots
            .len()
            .saturating_sub(1)
            .saturating_sub(self.free_list.len())
    }

    pub fn alloc(&mut self, data: ObjectData) -> ObjectId {
        self.total_allocations += 1;
        if let Some(idx) = self.free_list.pop_front() {
            self.slots[idx as usize] = Some(data);
            ObjectId(idx)
        } else {
            let idx = self.slots.len() as u32;
            self.slots.push(Some(data));
            ObjectId(idx)
        }
    }

    pub fn alloc_instance(&mut self, class_name: &str) -> ObjectId {
        self.alloc(ObjectData::Instance(InstanceData {
            class_name: class_name.to_string(),
            fields: HashMap::new(),
            slots: Vec::new(),
        }))
    }

    pub fn alloc_instance_with_layout(
        &mut self,
        class_name: &str,
        layout: &crate::vm::symbol::InstanceLayout,
    ) -> ObjectId {
        self.alloc(ObjectData::Instance(InstanceData {
            class_name: class_name.to_string(),
            fields: HashMap::new(),
            slots: layout.defaults.clone(),
        }))
    }

    #[inline]
    pub fn get_field_slot(
        &self,
        id: ObjectId,
        slot: crate::vm::symbol::FieldSlot,
    ) -> Option<JavaValue> {
        if let Some(ObjectData::Instance(inst)) = self.get(id) {
            inst.slots.get(slot.0 as usize).copied()
        } else {
            None
        }
    }

    #[inline]
    pub fn set_field_slot(
        &mut self,
        id: ObjectId,
        slot: crate::vm::symbol::FieldSlot,
        val: JavaValue,
    ) -> bool {
        if let Some(ObjectData::Instance(inst)) = self.get_mut(id) {
            let idx = slot.0 as usize;
            if idx < inst.slots.len() {
                inst.slots[idx] = val;
                return true;
            }
        }
        false
    }

    pub fn alloc_string(&mut self, s: &str) -> ObjectId {
        self.alloc(ObjectData::String(s.to_string()))
    }

    pub fn intern_string(&mut self, s: &str) -> ObjectId {
        if let Some(&id) = self.string_pool.get(s) {
            if matches!(self.get(id), Some(ObjectData::String(existing)) if existing == s) {
                return id;
            }
        }
        let id = self.alloc_string(s);
        self.string_pool.insert(s.to_string(), id);
        id
    }

    /// JLS §3.10.5 `String.intern()`: returns the canonical pooled `ObjectId` if an equal live
    /// string is already pooled; otherwise registers `id` itself into `string_pool` and returns `id`.
    pub fn intern_existing_string(&mut self, id: ObjectId) -> ObjectId {
        let Some(s) = self.get_string_utf8(id) else {
            return id;
        };
        if let Some(&existing_id) = self.string_pool.get(&s) {
            if matches!(self.get(existing_id), Some(ObjectData::String(existing)) if existing == &s)
            {
                return existing_id;
            }
        }
        self.string_pool.insert(s, id);
        id
    }

    pub fn alloc_array(&mut self, data: ArrayData) -> ObjectId {
        let default_desc = match &data {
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
        let id = self.alloc(ObjectData::Array(data));
        self.array_types.insert(id, default_desc.to_string());
        id
    }

    pub fn alloc_array_typed(&mut self, data: ArrayData, array_descriptor: String) -> ObjectId {
        let id = self.alloc(ObjectData::Array(data));
        self.array_types.insert(id, array_descriptor);
        id
    }

    pub fn get_array_descriptor(&self, id: ObjectId) -> Option<&str> {
        self.array_types.get(&id).map(|s| s.as_str())
    }

    #[inline(always)]
    pub fn get(&self, id: ObjectId) -> Option<&ObjectData> {
        self.slots.get(id.0 as usize).and_then(|slot| slot.as_ref())
    }

    #[inline(always)]
    pub fn get_mut(&mut self, id: ObjectId) -> Option<&mut ObjectData> {
        self.slots
            .get_mut(id.0 as usize)
            .and_then(|slot| slot.as_mut())
    }

    /// Safely borrows two distinct heap objects simultaneously (`ro_id` shared, `rw_id` mutable)
    /// without allocating or copying buffers. Returns `None` if either is missing or `ro_id == rw_id`.
    #[inline]
    pub fn get_pair_ref_and_mut(
        &mut self,
        ro_id: ObjectId,
        rw_id: ObjectId,
    ) -> Option<(&ObjectData, &mut ObjectData)> {
        let a = ro_id.0 as usize;
        let b = rw_id.0 as usize;
        if a == b || a >= self.slots.len() || b >= self.slots.len() {
            return None;
        }
        if a < b {
            let (left, right) = self.slots.split_at_mut(b);
            Some((left[a].as_ref()?, right[0].as_mut()?))
        } else {
            let (left, right) = self.slots.split_at_mut(a);
            Some((right[0].as_ref()?, left[b].as_mut()?))
        }
    }

    #[doc(hidden)]
    pub fn free(&mut self, id: ObjectId) {
        if let Some(slot) = self.slots.get_mut(id.0 as usize) {
            if slot.is_some() {
                *slot = None;
                self.array_types.remove(&id);
                self.free_list.push_back(id.0);
            }
        }
    }

    pub fn get_field(&self, id: ObjectId, field_name: &str) -> JavaValue {
        if let Some(ObjectData::Instance(inst)) = self.get(id) {
            if let Some(val) = inst.fields.get(field_name) {
                return *val;
            }
            for (k, v) in &inst.fields {
                if let Some(rest) = k.strip_prefix(field_name) {
                    if rest.starts_with(':') {
                        return *v;
                    }
                }
            }
            for (k, v) in &inst.fields {
                if let Some((_, tail)) = k.rsplit_once('/') {
                    if tail == field_name
                        || tail
                            .strip_prefix(field_name)
                            .is_some_and(|r| r.starts_with(':'))
                    {
                        return *v;
                    }
                }
            }
            JavaValue::NULL
        } else {
            JavaValue::NULL
        }
    }

    pub fn set_field(&mut self, id: ObjectId, field_name: &str, val: JavaValue) {
        if let Some(ObjectData::Instance(inst)) = self.get_mut(id) {
            if let Some(existing) = inst.fields.get_mut(field_name) {
                *existing = val;
            } else {
                inst.fields.insert(field_name.to_string(), val);
            }
        }
    }

    pub fn get_field_typed(
        &self,
        id: ObjectId,
        owner_class: &str,
        field_name: &str,
        descriptor: &str,
    ) -> JavaValue {
        thread_local! {
            static FIELD_BUF: std::cell::RefCell<String> = std::cell::RefCell::new(String::with_capacity(128));
        }
        if let Some(ObjectData::Instance(inst)) = self.get(id) {
            FIELD_BUF.with(|buf| {
                let mut b = buf.borrow_mut();
                b.clear();
                b.push_str(owner_class);
                b.push('/');
                b.push_str(field_name);
                b.push(':');
                b.push_str(descriptor);
                if let Some(val) = inst.fields.get(&**b) {
                    return *val;
                }
                b.clear();
                b.push_str(field_name);
                b.push(':');
                b.push_str(descriptor);
                if let Some(val) = inst.fields.get(&**b) {
                    return *val;
                }
                inst.fields
                    .get(field_name)
                    .copied()
                    .unwrap_or_else(|| JavaValue::default_for_descriptor(descriptor))
            })
        } else {
            JavaValue::default_for_descriptor(descriptor)
        }
    }

    pub fn set_field_typed(
        &mut self,
        id: ObjectId,
        owner_class: &str,
        field_name: &str,
        descriptor: &str,
        val: JavaValue,
    ) {
        thread_local! {
            static SET_FIELD_BUF: std::cell::RefCell<String> = std::cell::RefCell::new(String::with_capacity(128));
        }
        if let Some(ObjectData::Instance(inst)) = self.get_mut(id) {
            SET_FIELD_BUF.with(|buf| {
                let mut b = buf.borrow_mut();
                b.clear();
                b.push_str(owner_class);
                b.push('/');
                b.push_str(field_name);
                b.push(':');
                b.push_str(descriptor);
                if let Some(existing) = inst.fields.get_mut(&**b) {
                    *existing = val;
                } else {
                    inst.fields.insert(b.clone(), val);
                }
            });
        }
    }

    pub fn get_string_utf8(&self, id: ObjectId) -> Option<String> {
        match self.get(id)? {
            ObjectData::String(s) => Some(s.clone()),
            ObjectData::Instance(inst) if inst.class_name == "java/lang/String" => {
                if let JavaValue::Object(Some(char_arr_id)) = self.get_field(id, "value") {
                    if let Some(ObjectData::Array(ArrayData::Char(chars))) = self.get(char_arr_id)
                    {
                        return Some(String::from_utf16_lossy(chars));
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn get_string_length(&self, id: ObjectId) -> Option<usize> {
        match self.get(id)? {
            ObjectData::String(s) => {
                if s.is_ascii() {
                    Some(s.len())
                } else {
                    Some(s.encode_utf16().count())
                }
            }
            ObjectData::Instance(inst) if inst.class_name == "java/lang/String" => {
                if let JavaValue::Object(Some(char_arr_id)) = self.get_field(id, "value") {
                    if let Some(ObjectData::Array(ArrayData::Char(chars))) = self.get(char_arr_id) {
                        return Some(chars.len());
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn get_string_char_at(&self, id: ObjectId, idx: usize) -> Option<u16> {
        match self.get(id)? {
            ObjectData::String(s) => {
                if s.is_ascii() {
                    s.as_bytes().get(idx).map(|&b| b as u16)
                } else {
                    s.encode_utf16().nth(idx)
                }
            }
            ObjectData::Instance(inst) if inst.class_name == "java/lang/String" => {
                if let JavaValue::Object(Some(char_arr_id)) = self.get_field(id, "value") {
                    if let Some(ObjectData::Array(ArrayData::Char(chars))) = self.get(char_arr_id) {
                        return chars.get(idx).copied();
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn set_string(&mut self, id: ObjectId, s: &str) {
        if id.0 == 0 {
            return;
        }
        if let Some(slot) = self.slots.get_mut(id.0 as usize) {
            *slot = Some(ObjectData::String(s.to_string()));
        }
    }

    /// Estimated live guest heap bytes across all non-free object slots.
    pub fn estimated_bytes(&self) -> usize {
        self.slots
            .iter()
            .skip(1)
            .filter_map(|s| s.as_ref())
            .map(ObjectData::estimated_bytes)
            .sum()
    }

    pub fn interned_string_count(&self) -> usize {
        self.string_pool.len()
    }

    /// Mark-and-sweep garbage collection from root ObjectIds
    pub fn collect_garbage(&mut self, roots: &[ObjectId]) -> usize {
        self.collect_garbage_with_edges(roots, &[])
    }

    /// Exact mark-and-sweep garbage collection with conditional native peer edges (`parent -> child`
    /// traversed iff `parent` is marked live) and weak `string_pool` pruning.
    pub fn collect_garbage_with_edges(
        &mut self,
        roots: &[ObjectId],
        native_edges: &[(ObjectId, ObjectId)],
    ) -> usize {
        let slot_count = self.slots.len();
        let mut marked = vec![false; slot_count];
        let mut edge_map: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
        for &(src, dst) in native_edges {
            if src.0 != 0 && dst.0 != 0 {
                edge_map.entry(src).or_default().push(dst);
            }
        }

        let mut queue: Vec<ObjectId> = roots.to_vec();

        while let Some(id) = queue.pop() {
            let idx = id.0 as usize;
            if idx == 0 || idx >= slot_count || marked[idx] {
                continue;
            }
            if self.slots[idx].is_none() {
                continue;
            }
            marked[idx] = true;

            if let Some(obj) = self.slots[idx].as_ref() {
                match obj {
                    ObjectData::Instance(inst) => {
                        for val in inst.fields.values() {
                            if let JavaValue::Object(Some(child_id)) = val {
                                let cidx = child_id.0 as usize;
                                if cidx > 0 && cidx < slot_count && !marked[cidx] {
                                    queue.push(*child_id);
                                }
                            }
                        }
                        for val in &inst.slots {
                            if let JavaValue::Object(Some(child_id)) = val {
                                let cidx = child_id.0 as usize;
                                if cidx > 0 && cidx < slot_count && !marked[cidx] {
                                    queue.push(*child_id);
                                }
                            }
                        }
                    }
                    ObjectData::Array(ArrayData::Reference(refs)) => {
                        for child in refs.iter().flatten() {
                            let cidx = child.0 as usize;
                            if cidx > 0 && cidx < slot_count && !marked[cidx] {
                                queue.push(*child);
                            }
                        }
                    }
                    _ => {}
                }
            }

            if let Some(children) = edge_map.get(&id) {
                for &child_id in children {
                    let cidx = child_id.0 as usize;
                    if cidx > 0 && cidx < slot_count && !marked[cidx] {
                        queue.push(child_id);
                    }
                }
            }
        }

        // Weak intern table sweep: drop unmarked interned strings before freeing slots
        self.string_pool.retain(|_, id| {
            let idx = id.0 as usize;
            idx > 0 && idx < slot_count && marked[idx]
        });

        let mut collected = 0;
        for (i, is_marked) in marked.iter().enumerate().skip(1) {
            if self.slots[i].is_some() && !*is_marked {
                let id = ObjectId(i as u32);
                self.slots[i] = None;
                self.array_types.remove(&id);
                self.free_list.push_back(id.0);
                collected += 1;
            }
        }

        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_list_uses_fifo_quarantine_order() {
        let mut heap = Heap::new();
        let a = heap.alloc_instance("A");
        let b = heap.alloc_instance("B");
        let c = heap.alloc_instance("C");

        heap.free(a);
        heap.free(b);
        heap.free(c);

        // FIFO order: oldest freed slot (`a`) is reused first, not most recently freed (`c`)
        assert_eq!(heap.alloc_instance("A2"), a);
        assert_eq!(heap.alloc_instance("B2"), b);
        assert_eq!(heap.alloc_instance("C2"), c);
    }

    #[test]
    fn gc_sweep_enqueues_fifo_and_reuses_oldest_slot_first() {
        let mut heap = Heap::new();
        let kept = heap.alloc_instance("Root");
        let g1 = heap.alloc_instance("G1");
        let g2 = heap.alloc_instance("G2");
        let g3 = heap.alloc_instance("G3");

        let collected = heap.collect_garbage(&[kept]);
        assert_eq!(collected, 3);
        assert_eq!(heap.free_list.len(), 3);

        assert_eq!(heap.alloc_instance("N1"), g1);
        assert_eq!(heap.alloc_instance("N2"), g2);
        assert_eq!(heap.alloc_instance("N3"), g3);
    }
}
