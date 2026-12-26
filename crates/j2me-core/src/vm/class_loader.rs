use super::instruction::{Instruction, Predecoder};
use super::symbol::{FieldSlot, InstanceLayout};
use crate::classfile::attributes::ExceptionTableEntry;
use crate::classfile::class_file::ClassFile;
use crate::heap::object::{Heap, ObjectId};
use crate::heap::value::JavaValue;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct PredecodedMethod {
    pub method_id: u32,
    pub class_name: String,
    pub name: String,
    pub descriptor: String,
    pub access_flags: u16,
    pub max_locals: usize,
    pub max_stack: usize,
    pub instructions: Arc<Vec<Instruction>>,
    pub pc_map: Arc<HashMap<u16, usize>>,
    pub exception_table: Vec<ExceptionTableEntry>,
}

impl PredecodedMethod {
    pub fn is_static(&self) -> bool {
        self.access_flags & crate::classfile::class_file::ACC_STATIC != 0
    }

    pub fn is_native(&self) -> bool {
        self.access_flags & crate::classfile::class_file::ACC_NATIVE != 0
    }

    pub fn is_private(&self) -> bool {
        self.access_flags & crate::classfile::class_file::ACC_PRIVATE != 0
    }

    pub fn is_synchronized(&self) -> bool {
        self.access_flags & crate::classfile::class_file::ACC_SYNCHRONIZED != 0
    }
}

pub type MethodCacheEntry = (String, String, String, Option<Arc<PredecodedMethod>>);
pub type FieldSlotCacheEntry = (String, String, String, Option<FieldSlot>);

/// Zero-overhead `Hasher` for pre-hashed `u64` keys (e.g. `fast_hash2` / `fast_hash3`),
/// avoiding double-hashing with cryptographic SipHash on hot VM cache lookups.
#[derive(Default, Clone, Copy)]
pub struct IdentityHasher(u64);

impl std::hash::Hasher for IdentityHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.rotate_left(8) ^ (b as u64);
        }
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = i;
    }

    #[inline]
    fn finish(&self) -> u64 {
        // Fibonacci / SplitMix finalizer bit-mix to ensure uniform low bits for HashMap buckets
        let mut x = self.0;
        x ^= x >> 33;
        x = x.wrapping_mul(0xff51afd7ed558ccd);
        x ^= x >> 33;
        x
    }
}

pub type IdentityBuildHasher = std::hash::BuildHasherDefault<IdentityHasher>;
pub type FieldOwnerCache =
    std::cell::RefCell<HashMap<u64, (String, String, String, String), IdentityBuildHasher>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassInitState {
    Uninitialized,
    BeingInitialized(u32),
    Initialized,
    Erroneous,
}

pub type CompactCodeCacheEntry = (
    std::sync::Weak<Vec<crate::vm::instruction::Instruction>>,
    Arc<crate::vm::compact_code::CompactMethod>,
);

#[derive(Debug, Clone, Default)]
pub struct ClassLoader {
    pub classes: HashMap<String, Arc<ClassFile>>,
    pub predecoded_methods: HashMap<(String, String, String), Arc<PredecodedMethod>>,
    pub static_fields: HashMap<String, HashMap<String, JavaValue>>,
    /// Flat O(1) storage for resolved static fields accessed from `CompactOp::GetStatic`/`PutStatic`.
    pub static_slots: Vec<JavaValue>,
    /// Lookup `(owner_class -> (typed_key -> slot_index))` for zero-alloc coherence with `static_fields`.
    pub static_slot_map: HashMap<String, HashMap<String, u32>>,
    /// Reverse metadata `(owner_class, typed_key, field_name)` for savestate snapshot/restore.
    pub static_slot_keys: Vec<(String, String, String)>,
    /// Monotonic epoch bumped whenever `static_fields` is mutated so `CompactOp::GetStatic`
    /// inline caches stay 100% coherent with a single integer compare.
    pub static_version: u64,
    pub pending_string_constants: HashMap<(String, String), String>,
    pub initialized_classes: HashSet<String>,
    pub class_init_states: std::cell::RefCell<HashMap<String, ClassInitState>>,
    pub class_objects: HashMap<String, ObjectId>,
    pub method_cache: std::cell::RefCell<HashMap<u64, MethodCacheEntry, IdentityBuildHasher>>,
    pub field_owner_cache: FieldOwnerCache,
    pub field_slot_cache: std::cell::RefCell<HashMap<u64, FieldSlotCacheEntry, IdentityBuildHasher>>,
    pub compact_code_cache:
        std::cell::RefCell<HashMap<u64, CompactCodeCacheEntry, IdentityBuildHasher>>,
    pub instance_layouts: std::cell::RefCell<HashMap<String, Arc<InstanceLayout>>>,
    pub instance_of_cache:
        std::cell::RefCell<HashMap<u64, (String, String, bool), IdentityBuildHasher>>,
    pub builtin_non_obj_cache: std::cell::RefCell<HashMap<String, bool>>,
    pub builtin_super_cache: std::cell::RefCell<HashMap<String, Option<String>>>,
    pub method_cache_hits: std::cell::Cell<u64>,
    pub method_cache_misses: std::cell::Cell<u64>,
    pub field_cache_hits: std::cell::Cell<u64>,
    pub field_cache_misses: std::cell::Cell<u64>,
    pub cache_invalidations: std::cell::Cell<u64>,
    pub next_method_id: u32,
}

#[inline]
fn fnv1a_hash_str(mut hash: u64, s: &str) -> u64 {
    const FNV_PRIME: u64 = 0x100000001b3;
    for &byte in s.as_bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

#[inline]
fn fast_hash3(a: &str, b: &str, c: &str) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    let h1 = fnv1a_hash_str(FNV_OFFSET, a);
    let h2 = fnv1a_hash_str(h1 ^ 0x1f, b);
    fnv1a_hash_str(h2 ^ 0x2f, c)
}

#[inline]
fn fast_hash2(a: &str, b: &str) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    let h1 = fnv1a_hash_str(FNV_OFFSET, a);
    fnv1a_hash_str(h1 ^ 0x1f, b)
}

#[inline]
pub fn normalize_class_name(name: &str) -> std::borrow::Cow<'_, str> {
    if name.as_bytes().contains(&b'.') {
        std::borrow::Cow::Owned(name.replace('.', "/"))
    } else {
        std::borrow::Cow::Borrowed(name)
    }
}

/// Superclass chain for core platform classes that are never loaded from the
/// JAR (the VM synthesises their instances). Derived from the JVM / CLDC / MIDP
/// specifications, not from any particular application.
const BUILTIN_SUPERS: &[(&str, &str)] = &[
    ("java/lang/Throwable", "java/lang/Object"),
    ("java/lang/Exception", "java/lang/Throwable"),
    ("java/lang/Error", "java/lang/Throwable"),
    ("java/lang/RuntimeException", "java/lang/Exception"),
    (
        "java/lang/NullPointerException",
        "java/lang/RuntimeException",
    ),
    (
        "java/lang/ArithmeticException",
        "java/lang/RuntimeException",
    ),
    (
        "java/lang/IndexOutOfBoundsException",
        "java/lang/RuntimeException",
    ),
    (
        "java/lang/ArrayIndexOutOfBoundsException",
        "java/lang/IndexOutOfBoundsException",
    ),
    (
        "java/lang/StringIndexOutOfBoundsException",
        "java/lang/IndexOutOfBoundsException",
    ),
    (
        "java/lang/ArrayStoreException",
        "java/lang/RuntimeException",
    ),
    ("java/lang/ClassCastException", "java/lang/RuntimeException"),
    (
        "java/lang/IllegalArgumentException",
        "java/lang/RuntimeException",
    ),
    (
        "java/lang/IllegalStateException",
        "java/lang/RuntimeException",
    ),
    (
        "java/lang/IllegalThreadStateException",
        "java/lang/IllegalArgumentException",
    ),
    (
        "java/lang/NumberFormatException",
        "java/lang/IllegalArgumentException",
    ),
    (
        "java/lang/NegativeArraySizeException",
        "java/lang/RuntimeException",
    ),
    ("java/lang/SecurityException", "java/lang/RuntimeException"),
    ("java/lang/InterruptedException", "java/lang/Exception"),
    ("java/lang/InstantiationException", "java/lang/Exception"),
    ("java/lang/IllegalAccessException", "java/lang/Exception"),
    ("java/lang/ClassNotFoundException", "java/lang/Exception"),
    ("java/lang/OutOfMemoryError", "java/lang/Error"),
    ("java/lang/StackOverflowError", "java/lang/Error"),
    ("java/lang/NoClassDefFoundError", "java/lang/Error"),
    ("java/lang/VirtualMachineError", "java/lang/Error"),
    ("java/io/IOException", "java/lang/Exception"),
    ("java/io/EOFException", "java/io/IOException"),
    ("java/io/InterruptedIOException", "java/io/IOException"),
    (
        "java/io/UnsupportedEncodingException",
        "java/io/IOException",
    ),
    ("java/io/UTFDataFormatException", "java/io/IOException"),
    (
        "java/lang/IllegalMonitorStateException",
        "java/lang/RuntimeException",
    ),
    (
        "javax/microedition/rms/RecordStoreException",
        "java/lang/Exception",
    ),
    (
        "javax/microedition/rms/RecordStoreNotFoundException",
        "javax/microedition/rms/RecordStoreException",
    ),
    (
        "javax/microedition/rms/RecordStoreFullException",
        "javax/microedition/rms/RecordStoreException",
    ),
    (
        "javax/microedition/rms/RecordStoreNotOpenException",
        "javax/microedition/rms/RecordStoreException",
    ),
    (
        "javax/microedition/rms/InvalidRecordIDException",
        "javax/microedition/rms/RecordStoreException",
    ),
    (
        "javax/microedition/io/ConnectionNotFoundException",
        "java/io/IOException",
    ),
    (
        "javax/microedition/media/MediaException",
        "java/lang/Exception",
    ),
    ("javax/wireless/messaging/Message", "java/lang/Object"),
    (
        "javax/wireless/messaging/TextMessage",
        "javax/wireless/messaging/Message",
    ),
    (
        "javax/wireless/messaging/BinaryMessage",
        "javax/wireless/messaging/Message",
    ),
    (
        "javax/wireless/messaging/MultipartMessage",
        "javax/wireless/messaging/Message",
    ),
    (
        "javax/wireless/messaging/MessageConnection",
        "java/lang/Object",
    ),
    ("java/util/Stack", "java/util/Vector"),
    (
        "java/util/EmptyStackException",
        "java/lang/RuntimeException",
    ),
    (
        "java/util/NoSuchElementException",
        "java/lang/RuntimeException",
    ),
    ("java/io/Reader", "java/lang/Object"),
    ("java/io/InputStreamReader", "java/io/Reader"),
    // M3G (JSR-184) class hierarchy
    ("javax/microedition/m3g/Object3D", "java/lang/Object"),
    (
        "javax/microedition/m3g/Transformable",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/Node",
        "javax/microedition/m3g/Transformable",
    ),
    (
        "javax/microedition/m3g/Group",
        "javax/microedition/m3g/Node",
    ),
    (
        "javax/microedition/m3g/World",
        "javax/microedition/m3g/Group",
    ),
    (
        "javax/microedition/m3g/Camera",
        "javax/microedition/m3g/Node",
    ),
    (
        "javax/microedition/m3g/Light",
        "javax/microedition/m3g/Node",
    ),
    ("javax/microedition/m3g/Mesh", "javax/microedition/m3g/Node"),
    (
        "javax/microedition/m3g/SkinnedMesh",
        "javax/microedition/m3g/Mesh",
    ),
    (
        "javax/microedition/m3g/MorphingMesh",
        "javax/microedition/m3g/Mesh",
    ),
    (
        "javax/microedition/m3g/Sprite3D",
        "javax/microedition/m3g/Node",
    ),
    (
        "javax/microedition/m3g/Texture2D",
        "javax/microedition/m3g/Transformable",
    ),
    (
        "javax/microedition/m3g/Background",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/Appearance",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/Material",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/CompositingMode",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/PolygonMode",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/Fog",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/AnimationTrack",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/AnimationController",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/KeyframeSequence",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/VertexArray",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/VertexBuffer",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/IndexBuffer",
        "javax/microedition/m3g/Object3D",
    ),
    (
        "javax/microedition/m3g/TriangleStripArray",
        "javax/microedition/m3g/IndexBuffer",
    ),
    ("javax/microedition/io/PushRegistry", "java/lang/Object"),
    ("javax/microedition/location/Criteria", "java/lang/Object"),
    ("org/xml/sax/helpers/DefaultHandler", "java/lang/Object"),
    ("javax/microedition/m3g/Image2D", "javax/microedition/m3g/Object3D"),
    ("javax/microedition/m3g/RayIntersection", "java/lang/Object"),
    ("javax/microedition/m3g/Graphics3D", "java/lang/Object"),
    ("javax/microedition/m3g/Loader", "java/lang/Object"),
    (
        "javax/microedition/lcdui/game/Sprite",
        "javax/microedition/lcdui/game/Layer",
    ),
    (
        "javax/microedition/lcdui/game/TiledLayer",
        "javax/microedition/lcdui/game/Layer",
    ),
    ("javax/microedition/lcdui/game/Layer", "java/lang/Object"),
    (
        "javax/microedition/lcdui/game/LayerManager",
        "java/lang/Object",
    ),
    (
        "javax/microedition/lcdui/StringItem",
        "javax/microedition/lcdui/Item",
    ),
    (
        "javax/microedition/lcdui/ImageItem",
        "javax/microedition/lcdui/Item",
    ),
    (
        "javax/microedition/lcdui/Gauge",
        "javax/microedition/lcdui/Item",
    ),
    (
        "javax/microedition/lcdui/TextField",
        "javax/microedition/lcdui/Item",
    ),
    (
        "javax/microedition/lcdui/ChoiceGroup",
        "javax/microedition/lcdui/Item",
    ),
    (
        "javax/microedition/lcdui/DateField",
        "javax/microedition/lcdui/Item",
    ),
    (
        "javax/microedition/lcdui/Spacer",
        "javax/microedition/lcdui/Item",
    ),
    (
        "javax/microedition/lcdui/CustomItem",
        "javax/microedition/lcdui/Item",
    ),
    ("javax/microedition/lcdui/Item", "java/lang/Object"),
];

/// Superclass of a synthesised platform class, if it is known.
fn builtin_super(class_name: &str) -> Option<&'static str> {
    BUILTIN_SUPERS
        .iter()
        .find(|(name, _)| *name == class_name)
        .map(|(_, sup)| *sup)
}

impl ClassLoader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn define_class(&mut self, class_file: ClassFile) -> Arc<ClassFile> {
        let name = class_file.this_class.clone();

        // Pre-decode all methods with bytecode
        for m in &class_file.methods {
            if let Some(code_attr) = m.code() {
                let (instructions, pc_map) =
                    Predecoder::decode_method_code(&code_attr.code, &class_file.constant_pool);
                self.next_method_id = self.next_method_id.wrapping_add(1);
                if self.next_method_id == 0 {
                    self.next_method_id = 1;
                }
                let predec = PredecodedMethod {
                    method_id: self.next_method_id,
                    class_name: name.clone(),
                    name: m.name.clone(),
                    descriptor: m.descriptor.clone(),
                    access_flags: m.access_flags,
                    max_locals: code_attr.max_locals as usize,
                    max_stack: code_attr.max_stack as usize,
                    instructions: Arc::new(instructions),
                    pc_map: Arc::new(pc_map),
                    exception_table: code_attr.exception_table.clone(),
                };
                self.predecoded_methods.insert(
                    (name.clone(), m.name.clone(), m.descriptor.clone()),
                    Arc::new(predec),
                );
            }
        }

        // Initialize static fields to defaults or ConstantValue
        let mut statics = HashMap::new();
        for f in &class_file.fields {
            if f.access_flags & crate::classfile::class_file::ACC_STATIC != 0 {
                let mut initial_val = JavaValue::default_for_descriptor(&f.descriptor);
                let mut string_const = None;
                for attr in &f.attributes {
                    if let crate::classfile::attributes::AttributeInfo::ConstantValue(idx) = attr {
                        match class_file.constant_pool.entries.get(*idx as usize) {
                            Some(crate::classfile::constant_pool::ConstantPoolEntry::Integer(
                                v,
                            )) => initial_val = JavaValue::Int(*v),
                            Some(crate::classfile::constant_pool::ConstantPoolEntry::Long(v)) => {
                                initial_val = JavaValue::Long(*v)
                            }
                            Some(crate::classfile::constant_pool::ConstantPoolEntry::Float(v)) => {
                                initial_val = JavaValue::Float(*v)
                            }
                            Some(crate::classfile::constant_pool::ConstantPoolEntry::Double(v)) => {
                                initial_val = JavaValue::Double(*v)
                            }
                            Some(crate::classfile::constant_pool::ConstantPoolEntry::StringRef {
                                string_index,
                            }) => {
                                if let Some(s) = class_file.constant_pool.get_utf8(*string_index) {
                                    string_const = Some(s.to_string());
                                }
                            }
                            Some(crate::classfile::constant_pool::ConstantPoolEntry::Utf8(s)) => {
                                string_const = Some(s.clone());
                            }
                            _ => {}
                        }
                    }
                }
                let typed_key = format!("{}:{}", f.name, f.descriptor);
                if let Some(s) = string_const {
                    self.pending_string_constants
                        .insert((name.clone(), typed_key.clone()), s);
                }
                if let Some(&slot) = self
                    .static_slot_map
                    .get(&name)
                    .and_then(|m| m.get(&typed_key))
                {
                    if let Some(cell) = self.static_slots.get_mut(slot as usize) {
                        *cell = initial_val;
                    }
                } else {
                    statics.insert(typed_key, initial_val);
                }
            }
        }
        self.static_fields.insert(name.clone(), statics);
        self.static_version = self.static_version.wrapping_add(1).max(1);

        let arc = Arc::new(class_file);
        self.classes.insert(name.clone(), Arc::clone(&arc));

        // Incremental cache invalidation: retain unrelated positive entries instead of wiping all caches
        self.method_cache
            .borrow_mut()
            .retain(|_, (c, _, _, res)| res.is_some() && c != &name);
        self.field_owner_cache
            .borrow_mut()
            .retain(|_, (c, _, _, owner)| c != &name && owner != &name);
        self.field_slot_cache
            .borrow_mut()
            .retain(|_, (c, _, _, slot)| slot.is_some() && c != &name);
        self.instance_layouts.borrow_mut().remove(&name);
        self.instance_of_cache
            .borrow_mut()
            .retain(|_, (c1, c2, cached)| *cached && c1 != &name && c2 != &name);
        self.builtin_non_obj_cache.borrow_mut().clear();
        self.cache_invalidations
            .set(self.cache_invalidations.get() + 1);
        arc
    }

    /// Computes (and caches) the deterministic single-inheritance prefix `InstanceLayout`
    /// for `class_name`: superclass non-static fields always occupy identical `FieldSlot(u16)`
    /// offsets across all subclasses.
    pub fn get_instance_layout(&self, class_name: &str) -> Arc<InstanceLayout> {
        let norm = normalize_class_name(class_name);
        if let Some(existing) = self.instance_layouts.borrow().get(norm.as_ref()) {
            return Arc::clone(existing);
        }

        // Build base-first superclass chain with cycle guard
        let mut chain = Vec::new();
        let mut visited = HashSet::new();
        let mut cur = Some(norm.to_string());
        while let Some(c) = cur {
            if !visited.insert(c.clone()) {
                break;
            }
            if let Some(cf) = self.get_class(&c) {
                chain.push(cf.clone());
                cur = cf.super_class.clone();
            } else {
                break;
            }
        }
        chain.reverse();

        let mut layout = InstanceLayout::default();
        for cf in chain {
            for f in &cf.fields {
                if f.access_flags & crate::classfile::class_file::ACC_STATIC != 0 {
                    continue;
                }
                if layout.defaults.len() >= u16::MAX as usize {
                    break;
                }
                let slot = FieldSlot(layout.defaults.len() as u16);
                layout.slots.insert(
                    (cf.this_class.clone(), f.name.clone(), f.descriptor.clone()),
                    slot,
                );
                layout
                    .defaults
                    .push(JavaValue::default_for_descriptor(&f.descriptor));
            }
        }

        let arc = Arc::new(layout);
        self.instance_layouts
            .borrow_mut()
            .insert(norm.into_owned(), Arc::clone(&arc));
        arc
    }

    /// Resolves `(class_name, field_name, descriptor)` to its O(1) flat `FieldSlot(u16)` if declared
    /// in loaded `.class` metadata, using a fast FNV-1a cache.
    pub fn resolve_field_slot(
        &self,
        class_name: &str,
        field_name: &str,
        descriptor: &str,
    ) -> Option<FieldSlot> {
        let norm = normalize_class_name(class_name);
        let h = fast_hash3(norm.as_ref(), field_name, descriptor);
        if let Some((c, f, d, cached)) = self.field_slot_cache.borrow().get(&h) {
            if c == norm.as_ref() && f == field_name && d == descriptor {
                return *cached;
            }
        }

        let owner = self.resolve_field_owner(norm.as_ref(), field_name, descriptor);
        let layout = self.get_instance_layout(norm.as_ref());
        let slot = layout
            .slots
            .get(&(owner, field_name.to_string(), descriptor.to_string()))
            .copied();
        self.field_slot_cache.borrow_mut().insert(
            h,
            (
                norm.into_owned(),
                field_name.to_string(),
                descriptor.to_string(),
                slot,
            ),
        );
        slot
    }

    #[inline]
    pub fn get_or_compile_compact(
        &self,
        instrs: &Arc<Vec<crate::vm::instruction::Instruction>>,
    ) -> Arc<crate::vm::compact_code::CompactMethod> {
        let ptr = Arc::as_ptr(instrs);
        let key = ptr as usize as u64;
        if let Some((weak, compact)) = self.compact_code_cache.borrow().get(&key) {
            if std::ptr::eq(weak.as_ptr(), ptr) && weak.strong_count() > 0 {
                return Arc::clone(compact);
            }
        }
        #[allow(clippy::arc_with_non_send_sync)]
        let compiled = Arc::new(crate::vm::compact_code::compile_compact(instrs.as_slice()));
        self.compact_code_cache
            .borrow_mut()
            .insert(key, (Arc::downgrade(instrs), Arc::clone(&compiled)));
        compiled
    }

    pub fn is_initialized(&self, class_name: &str) -> bool {
        matches!(self.get_init_state(class_name), ClassInitState::Initialized)
    }

    pub fn has_known_class(&self, class_name: &str) -> bool {
        let normalized = normalize_class_name(class_name);
        let norm = normalized.as_ref();
        !norm.is_empty()
            && (self.classes.contains_key(norm)
                || self.predecoded_methods.keys().any(|(c, _, _)| c == norm))
    }

    pub fn get_init_state(&self, class_name: &str) -> ClassInitState {
        let normalized = normalize_class_name(class_name);
        if let Some(&state) = self.class_init_states.borrow().get(normalized.as_ref()) {
            return state;
        }
        if self.initialized_classes.contains(normalized.as_ref()) {
            ClassInitState::Initialized
        } else {
            ClassInitState::Uninitialized
        }
    }

    pub fn mark_being_initialized(&mut self, class_name: &str, owner_tid: u32) {
        let normalized = normalize_class_name(class_name).into_owned();
        self.initialized_classes.remove(&normalized);
        self.class_init_states
            .borrow_mut()
            .insert(normalized, ClassInitState::BeingInitialized(owner_tid));
    }

    pub fn mark_initialized(&mut self, class_name: &str) {
        let normalized = normalize_class_name(class_name).into_owned();
        self.initialized_classes.insert(normalized.clone());
        self.class_init_states
            .borrow_mut()
            .insert(normalized, ClassInitState::Initialized);
    }

    pub fn mark_erroneous(&mut self, class_name: &str) {
        let normalized = normalize_class_name(class_name).into_owned();
        self.initialized_classes.remove(&normalized);
        self.class_init_states
            .borrow_mut()
            .insert(normalized, ClassInitState::Erroneous);
    }

    /// Returns `true` iff `class_name` is a standard/supported platform class or array descriptor
    /// implemented by this J2ME runtime (Sony Ericsson JP-8 / Nokia S40/S60 profile).
    /// Unimplemented exotic vendor classes (e.g., `com.motorola.funlight.*`, `com.samsung.*`,
    /// `com.vodafone.*`, `javax.microedition.location.*`) return `false` so `Class.forName`
    /// honestly throws `ClassNotFoundException` and activates the MIDlet's standard fallback.
    pub fn is_supported_platform_class(class_name: &str) -> bool {
        let norm = normalize_class_name(class_name);
        let s = norm.as_ref();
        if s.is_empty() {
            return false;
        }
        if s.starts_with('[') {
            let elem = s.trim_start_matches('[');
            return match elem {
                "Z" | "B" | "C" | "S" | "I" | "J" | "F" | "D" => true,
                _ if elem.starts_with('L') && elem.ends_with(';') => {
                    Self::is_supported_platform_class(&elem[1..elem.len() - 1])
                }
                _ => false,
            };
        }
        if builtin_super(s).is_some() {
            return true;
        }
        s.starts_with("java/lang/")
            || s.starts_with("java/io/")
            || s.starts_with("java/util/")
            || s == "java/security/MessageDigest"
            || s.starts_with("javax/microedition/midlet/")
            || s.starts_with("javax/microedition/lcdui/")
            || s.starts_with("javax/microedition/rms/")
            || s.starts_with("javax/microedition/media/")
            || s.starts_with("javax/microedition/m3g/")
            || matches!(
                s,
                "javax/microedition/io/Connector"
                    | "javax/microedition/io/Connection"
                    | "javax/microedition/io/InputConnection"
                    | "javax/microedition/io/OutputConnection"
                    | "javax/microedition/io/StreamConnection"
                    | "javax/microedition/io/ContentConnection"
                    | "javax/microedition/io/HttpConnection"
                    | "javax/microedition/io/SocketConnection"
                    | "javax/microedition/io/DatagramConnection"
                    | "javax/microedition/io/Datagram"
            )
            || s.starts_with("com/nokia/mid/ui/")
            || s.starts_with("com/nokia/mid/sound/")
            || s.starts_with("com/mascotcapsule/micro3d/v3/")
            || s.starts_with("javax/bluetooth/")
    }

    pub fn get_class(&self, name: &str) -> Option<Arc<ClassFile>> {
        let normalized = normalize_class_name(name);
        self.classes.get(normalized.as_ref()).cloned()
    }

    pub fn get_or_create_class_object(&mut self, heap: &mut Heap, class_name: &str) -> ObjectId {
        let norm = normalize_class_name(class_name).into_owned();
        if let Some(&id) = self.class_objects.get(&norm) {
            return id;
        }
        let cls_obj = heap.alloc_instance("java/lang/Class");
        let binary_name = norm.replace('/', ".");
        let internal_name = norm.clone();
        let name_id = heap.alloc_string(&binary_name);
        let target_id = heap.alloc_string(&internal_name);
        heap.set_field(cls_obj, "name", JavaValue::Object(Some(name_id)));
        heap.set_field(cls_obj, "target_class", JavaValue::Object(Some(target_id)));
        self.class_objects.insert(norm, cls_obj);
        cls_obj
    }

    pub fn find_method(
        &self,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
    ) -> Option<Arc<PredecodedMethod>> {
        let normalized = normalize_class_name(class_name);
        let h = fast_hash3(normalized.as_ref(), method_name, descriptor);

        if let Some((c, m, d, cached)) = self.method_cache.borrow().get(&h) {
            if c == normalized.as_ref() && m == method_name && d == descriptor {
                self.method_cache_hits.set(self.method_cache_hits.get() + 1);
                return cached.clone();
            }
        }
        self.method_cache_misses
            .set(self.method_cache_misses.get() + 1);

        let key = (
            normalized.to_string(),
            method_name.to_string(),
            descriptor.to_string(),
        );

        // 1. Direct match on class
        if let Some(m) = self.predecoded_methods.get(&key) {
            let res = Some(Arc::clone(m));
            self.method_cache
                .borrow_mut()
                .insert(h, (key.0, key.1, key.2, res.clone()));
            return res;
        }

        // 2. Hierarchy traversal (super classes, with cycle guard)
        let mut curr_class = self.get_class(&normalized);
        let mut depth = 0usize;
        while let Some(cls) = curr_class {
            depth += 1;
            if depth > 64 {
                break;
            }
            if let Some(super_name) = &cls.super_class {
                let super_key = (
                    super_name.clone(),
                    method_name.to_string(),
                    descriptor.to_string(),
                );
                if let Some(m) = self.predecoded_methods.get(&super_key) {
                    let res = Some(Arc::clone(m));
                    self.method_cache
                        .borrow_mut()
                        .insert(h, (key.0, key.1, key.2, res.clone()));
                    return res;
                }
                curr_class = self.get_class(super_name);
            } else {
                break;
            }
        }

        self.method_cache
            .borrow_mut()
            .insert(h, (key.0, key.1, key.2, None));
        None
    }

    fn has_synthetic_static_field(
        &self,
        cls_name: &str,
        field_name: &str,
        descriptor: &str,
        typed_key: &str,
    ) -> bool {
        if let Some(slot_map) = self.static_slot_map.get(cls_name) {
            if !descriptor.is_empty() {
                if slot_map.contains_key(typed_key) {
                    return true;
                }
            } else if slot_map
                .keys()
                .any(|k| k.split_once(':').is_some_and(|(name, _)| name == field_name))
            {
                return true;
            }
        }
        if let Some(fields) = self.static_fields.get(cls_name) {
            if !descriptor.is_empty() {
                if fields.contains_key(typed_key) {
                    return true;
                }
            } else if fields.contains_key(field_name)
                || fields
                    .keys()
                    .any(|k| k.split_once(':').is_some_and(|(name, _)| name == field_name))
            {
                return true;
            }
        }
        false
    }

    fn resolve_field_in_interfaces(
        &self,
        interfaces: &[String],
        field_name: &str,
        descriptor: &str,
        typed_key: &str,
        visited: &mut HashSet<String>,
        depth: usize,
    ) -> Option<String> {
        if depth > 64 {
            return None;
        }
        for iface in interfaces {
            let norm_iface = normalize_class_name(iface);
            if !visited.insert(norm_iface.to_string()) {
                continue;
            }
            if let Some(iface_cls) = self.get_class(norm_iface.as_ref()) {
                if iface_cls.find_field(field_name, descriptor).is_some() {
                    return Some(norm_iface.into_owned());
                }
                if !iface_cls.interfaces.is_empty() {
                    if let Some(found) = self.resolve_field_in_interfaces(
                        &iface_cls.interfaces,
                        field_name,
                        descriptor,
                        typed_key,
                        visited,
                        depth + 1,
                    ) {
                        return Some(found);
                    }
                }
            } else if self.has_synthetic_static_field(
                norm_iface.as_ref(),
                field_name,
                descriptor,
                typed_key,
            ) {
                return Some(norm_iface.into_owned());
            }
        }
        None
    }

    pub fn resolve_field_owner(
        &self,
        class_name: &str,
        field_name: &str,
        descriptor: &str,
    ) -> String {
        let normalized = normalize_class_name(class_name);
        let h = fast_hash3(normalized.as_ref(), field_name, descriptor);

        if let Some((c, f, d, cached)) = self.field_owner_cache.borrow().get(&h) {
            if c == normalized.as_ref() && f == field_name && d == descriptor {
                self.field_cache_hits.set(self.field_cache_hits.get() + 1);
                return cached.clone();
            }
        }
        self.field_cache_misses
            .set(self.field_cache_misses.get() + 1);

        let typed_key = format!("{}:{}", field_name, descriptor);
        let mut curr_name = Some(normalized.to_string());
        let mut visited_classes = HashSet::new();
        let mut visited_interfaces = HashSet::new();
        let mut depth = 0usize;
        while let Some(cls_name) = curr_name {
            depth += 1;
            if depth > 64 || !visited_classes.insert(cls_name.clone()) {
                break;
            }
            if let Some(cls) = self.get_class(&cls_name) {
                if cls.find_field(field_name, descriptor).is_some() {
                    self.field_owner_cache.borrow_mut().insert(
                        h,
                        (
                            normalized.to_string(),
                            field_name.to_string(),
                            descriptor.to_string(),
                            cls_name.clone(),
                        ),
                    );
                    return cls_name;
                }
                // JVMS §5.4.3.2: recursively search direct superinterfaces before superclass.
                if !cls.interfaces.is_empty() {
                    if let Some(iface_owner) = self.resolve_field_in_interfaces(
                        &cls.interfaces,
                        field_name,
                        descriptor,
                        &typed_key,
                        &mut visited_interfaces,
                        depth,
                    ) {
                        self.field_owner_cache.borrow_mut().insert(
                            h,
                            (
                                normalized.to_string(),
                                field_name.to_string(),
                                descriptor.to_string(),
                                iface_owner.clone(),
                            ),
                        );
                        return iface_owner;
                    }
                }
                curr_name = cls.super_class.clone();
            } else {
                if self.has_synthetic_static_field(&cls_name, field_name, descriptor, &typed_key) {
                    self.field_owner_cache.borrow_mut().insert(
                        h,
                        (
                            normalized.to_string(),
                            field_name.to_string(),
                            descriptor.to_string(),
                            cls_name.clone(),
                        ),
                    );
                    return cls_name;
                }
                curr_name = builtin_super(&cls_name).map(|s| s.to_string());
            }
        }

        let fallback = normalized.to_string();
        self.field_owner_cache.borrow_mut().insert(
            h,
            (
                normalized.to_string(),
                field_name.to_string(),
                descriptor.to_string(),
                fallback.clone(),
            ),
        );
        fallback
    }

    fn with_typed_key<R>(field_name: &str, descriptor: &str, f: impl FnOnce(&str) -> R) -> R {
        thread_local! {
            static TYPED_KEY_BUF: std::cell::RefCell<String> =
                std::cell::RefCell::new(String::with_capacity(64));
        }
        TYPED_KEY_BUF.with(|buf| {
            let mut b = buf.borrow_mut();
            b.clear();
            b.push_str(field_name);
            b.push(':');
            b.push_str(descriptor);
            f(b.as_str())
        })
    }

    fn with_resolved_field_owner<R>(
        &self,
        class_name: &str,
        field_name: &str,
        descriptor: &str,
        f: impl FnOnce(&str) -> R,
    ) -> R {
        let normalized = normalize_class_name(class_name);
        let h = fast_hash3(normalized.as_ref(), field_name, descriptor);
        {
            let cache = self.field_owner_cache.borrow();
            if let Some((c, key_f, key_d, cached)) = cache.get(&h) {
                if c == normalized.as_ref() && key_f == field_name && key_d == descriptor {
                    self.field_cache_hits.set(self.field_cache_hits.get() + 1);
                    return f(cached.as_str());
                }
            }
        }
        let owner = self.resolve_field_owner(class_name, field_name, descriptor);
        f(&owner)
    }

    #[inline(always)]
    pub fn get_static_slot(&self, slot: u32) -> Option<JavaValue> {
        self.static_slots.get(slot as usize).copied()
    }

    #[inline(always)]
    pub fn set_static_slot(&mut self, slot: u32, val: JavaValue) -> bool {
        if let Some(cell) = self.static_slots.get_mut(slot as usize) {
            *cell = val;
            true
        } else {
            false
        }
    }

    /// Resolve a static field to a flat O(1) slot index once its declaring class is initialized.
    ///
    /// Maintains the disjoint storage invariant (`static_slots ∩ static_fields = ∅`):
    /// migrating a field into `static_slots` moves its value out of `static_fields`.
    pub fn resolve_static_slot(
        &mut self,
        class_name: &str,
        field_name: &str,
        descriptor: &str,
    ) -> Option<u32> {
        if descriptor.is_empty() || field_name == "SELECT_COMMAND" {
            return None;
        }
        let owner = self.resolve_field_owner(class_name, field_name, descriptor);
        if !self.initialized_classes.contains(&owner) {
            return None;
        }
        let typed_key = format!("{}:{}", field_name, descriptor);
        if descriptor == "Ljava/lang/String;"
            && self
                .pending_string_constants
                .contains_key(&(owner.clone(), typed_key.clone()))
        {
            return None;
        }
        if let Some(&slot) = self
            .static_slot_map
            .get(&owner)
            .and_then(|m| m.get(&typed_key))
        {
            return Some(slot);
        }
        let init_val = self
            .static_fields
            .get_mut(&owner)
            .and_then(|f| f.remove(&typed_key))
            .unwrap_or_else(|| JavaValue::default_for_descriptor(descriptor));
        let slot = u32::try_from(self.static_slots.len()).ok()?;
        self.static_slots.push(init_val);
        self.static_slot_keys
            .push((owner.clone(), typed_key.clone(), field_name.to_string()));
        self.static_slot_map
            .entry(owner)
            .or_default()
            .insert(typed_key, slot);
        Some(slot)
    }

    /// Build a complete `static_fields` snapshot with all `static_slots` overlaid (for J2SS v1 savestates).
    pub fn static_fields_snapshot(&self) -> HashMap<String, HashMap<String, JavaValue>> {
        let mut out = self.static_fields.clone();
        for (idx, (owner, typed_key, field_name)) in self.static_slot_keys.iter().enumerate() {
            if let Some(&val) = self.static_slots.get(idx) {
                let entry = out.entry(owner.clone()).or_default();
                entry.insert(typed_key.clone(), val);
                entry.insert(field_name.clone(), val);
            }
        }
        out
    }

    #[inline]
    fn value_matches_descriptor(val: JavaValue, desc: &str) -> bool {
        match desc.as_bytes().first().copied() {
            Some(b'Z' | b'B' | b'C' | b'S' | b'I') => matches!(val, JavaValue::Int(_)),
            Some(b'J') => matches!(val, JavaValue::Long(_)),
            Some(b'F') => matches!(val, JavaValue::Float(_)),
            Some(b'D') => matches!(val, JavaValue::Double(_)),
            Some(b'L' | b'[') => matches!(val, JavaValue::Object(_)),
            _ => true,
        }
    }

    /// Refresh all existing `static_slots` from `static_fields` after restoring a savestate,
    /// preserving the disjoint invariant (`static_slots ∩ static_fields = ∅`) and stripping
    /// legacy bare `field_name` aliases from older v1 savestates whenever a typed key exists.
    pub fn sync_static_fields_to_slots(&mut self) {
        let mut slotted_aliases_to_remove: Vec<(String, String)> = Vec::new();
        for (idx, (owner, typed_key, field_name)) in self.static_slot_keys.iter().enumerate() {
            let desc = typed_key.split_once(':').map(|(_, d)| d).unwrap_or("");
            let val = if let Some(fields) = self.static_fields.get_mut(owner) {
                if let Some(v) = fields.remove(typed_key) {
                    slotted_aliases_to_remove.push((owner.clone(), field_name.clone()));
                    v
                } else if fields
                    .get(field_name)
                    .copied()
                    .is_some_and(|v| Self::value_matches_descriptor(v, desc))
                {
                    fields
                        .remove(field_name)
                        .unwrap_or_else(|| JavaValue::default_for_descriptor(desc))
                } else {
                    JavaValue::default_for_descriptor(desc)
                }
            } else {
                JavaValue::default_for_descriptor(desc)
            };
            if let Some(cell) = self.static_slots.get_mut(idx) {
                *cell = val;
            }
        }
        for (owner, field_name) in slotted_aliases_to_remove {
            if let Some(fields) = self.static_fields.get_mut(&owner) {
                fields.remove(&field_name);
            }
        }
        // Clean legacy bare `field_name` aliases for unslotted fields whenever a `name:desc` key exists.
        for fields in self.static_fields.values_mut() {
            let legacy_names: Vec<String> = fields
                .keys()
                .filter_map(|k| k.split_once(':').map(|(name, _)| name.to_string()))
                .filter(|name| fields.contains_key(name))
                .collect();
            for name in legacy_names {
                fields.remove(&name);
            }
        }
    }

    fn lookup_static_on_owner(
        &self,
        owner: &str,
        field_name: &str,
        descriptor: &str,
    ) -> Option<JavaValue> {
        if !self.static_slot_map.is_empty() {
            if let Some(slot_map) = self.static_slot_map.get(owner) {
                let slot_hit = if !descriptor.is_empty() {
                    Self::with_typed_key(field_name, descriptor, |typed_key| {
                        slot_map.get(typed_key).copied()
                    })
                } else {
                    slot_map
                        .iter()
                        .find(|(k, _)| {
                            k.split_once(':').is_some_and(|(name, _)| name == field_name)
                        })
                        .map(|(_, &slot)| slot)
                };
                if let Some(slot) = slot_hit {
                    if let Some(&val) = self.static_slots.get(slot as usize) {
                        return Some(val);
                    }
                }
            }
        }
        if let Some(fields) = self.static_fields.get(owner) {
            if !descriptor.is_empty() {
                let hit = Self::with_typed_key(field_name, descriptor, |typed_key| {
                    fields.get(typed_key).copied()
                });
                if let Some(val) = hit {
                    return Some(val);
                }
            } else {
                if let Some((_, &val)) = fields
                    .iter()
                    .find(|(k, _)| k.split_once(':').is_some_and(|(name, _)| name == field_name))
                {
                    return Some(val);
                }
                if let Some(&val) = fields.get(field_name) {
                    return Some(val);
                }
            }
        }
        None
    }

    pub fn get_static(&self, class_name: &str, field_name: &str, descriptor: &str) -> JavaValue {
        self.with_resolved_field_owner(class_name, field_name, descriptor, |owner| {
            self.lookup_static_on_owner(owner, field_name, descriptor)
                .unwrap_or_else(|| JavaValue::default_for_descriptor(descriptor))
        })
    }

    pub fn get_static_with_heap(
        &mut self,
        heap: &mut Heap,
        class_name: &str,
        field_name: &str,
        descriptor: &str,
    ) -> JavaValue {
        if descriptor == "Ljava/lang/String;" && !self.pending_string_constants.is_empty() {
            let owner = self.resolve_field_owner(class_name, field_name, descriptor);
            let typed_key = format!("{}:{}", field_name, descriptor);
            if let Some(s) = self
                .pending_string_constants
                .remove(&(owner.clone(), typed_key.clone()))
            {
                self.pending_string_constants
                    .remove(&(owner.clone(), field_name.to_string()));
                let str_id = heap.intern_string(&s);
                let val = JavaValue::Object(Some(str_id));
                if let Some(&slot) = self
                    .static_slot_map
                    .get(&owner)
                    .and_then(|m| m.get(&typed_key))
                {
                    if let Some(cell) = self.static_slots.get_mut(slot as usize) {
                        *cell = val;
                    }
                } else {
                    let entry = self.static_fields.entry(owner).or_default();
                    entry.insert(typed_key, val);
                }
                self.static_version = self.static_version.wrapping_add(1).max(1);
                return val;
            }
        }
        let fast_val = self.with_resolved_field_owner(class_name, field_name, descriptor, |owner| {
            self.lookup_static_on_owner(owner, field_name, descriptor)
        });
        if let Some(v) = fast_val {
            return v;
        }
        if field_name == "SELECT_COMMAND" {
            let owner = self.resolve_field_owner(class_name, field_name, descriptor);
            if owner == "javax/microedition/lcdui/List"
                || self.is_instance_of(&owner, "javax/microedition/lcdui/List")
            {
                const LIST_CLS: &str = "javax/microedition/lcdui/List";
                const CMD_KEY: &str = "SELECT_COMMAND:Ljavax/microedition/lcdui/Command;";
                if let Some(val) = self
                    .static_fields
                    .get(LIST_CLS)
                    .and_then(|f| f.get(CMD_KEY).or_else(|| f.get("SELECT_COMMAND")))
                {
                    return *val;
                }
                let cmd = heap.alloc_instance("javax/microedition/lcdui/Command");
                let label = heap.alloc_string("");
                heap.set_field(cmd, "label", JavaValue::Object(Some(label)));
                heap.set_field(cmd, "commandType", JavaValue::Int(1)); // Command.SCREEN
                heap.set_field(cmd, "priority", JavaValue::Int(0));
                let val = JavaValue::Object(Some(cmd));
                let entry = self.static_fields.entry(LIST_CLS.to_string()).or_default();
                entry.insert(CMD_KEY.to_string(), val);
                self.static_version = self.static_version.wrapping_add(1).max(1);
                return val;
            }
        }
        JavaValue::default_for_descriptor(descriptor)
    }

    pub fn set_static(
        &mut self,
        class_name: &str,
        field_name: &str,
        descriptor: &str,
        val: JavaValue,
    ) {
        let is_string_pending =
            descriptor == "Ljava/lang/String;" && !self.pending_string_constants.is_empty();
        if !is_string_pending && !descriptor.is_empty() {
            // Zero-allocation hot path: resolve owner from cache and update existing slot or map entry in-place.
            let normalized = normalize_class_name(class_name);
            let h = fast_hash3(normalized.as_ref(), field_name, descriptor);
            let updated_in_place = {
                let cache = self.field_owner_cache.borrow();
                if let Some((c, f, d, owner)) = cache.get(&h) {
                    if c == normalized.as_ref() && f == field_name && d == descriptor {
                        // 1. Check `static_slot_map` FIRST -> write ONLY to `static_slots[slot]`.
                        let slot_opt = if !self.static_slot_map.is_empty() {
                            self.static_slot_map.get(owner.as_str()).and_then(|slot_map| {
                                Self::with_typed_key(field_name, descriptor, |typed_key| {
                                    slot_map.get(typed_key).copied()
                                })
                            })
                        } else {
                            None
                        };
                        if let Some(s) = slot_opt {
                            if let Some(cell) = self.static_slots.get_mut(s as usize) {
                                *cell = val;
                                true
                            } else {
                                false
                            }
                        } else if let Some(entry) = self.static_fields.get_mut(owner.as_str()) {
                            Self::with_typed_key(field_name, descriptor, |typed_key| {
                                if let Some(slot) = entry.get_mut(typed_key) {
                                    *slot = val;
                                    true
                                } else {
                                    false
                                }
                            })
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if updated_in_place {
                self.static_version = self.static_version.wrapping_add(1).max(1);
                return;
            }
        }

        let owner = self.resolve_field_owner(class_name, field_name, descriptor);
        if is_string_pending {
            let typed_key = format!("{}:{}", field_name, descriptor);
            self.pending_string_constants
                .remove(&(owner.clone(), typed_key));
            self.pending_string_constants
                .remove(&(owner.clone(), field_name.to_string()));
        }

        // 1. Check `static_slot_map` FIRST -> write ONLY to `static_slots[slot]` and return
        // (never re-insert migrated fields back into `static_fields`).
        if !self.static_slot_map.is_empty() {
            let slot_opt = self.static_slot_map.get(&owner).and_then(|slot_map| {
                if !descriptor.is_empty() {
                    Self::with_typed_key(field_name, descriptor, |typed_key| {
                        slot_map.get(typed_key).copied()
                    })
                } else {
                    slot_map
                        .iter()
                        .find(|(k, _)| {
                            k.split_once(':').is_some_and(|(name, _)| name == field_name)
                        })
                        .map(|(_, &slot)| slot)
                }
            });
            if let Some(slot) = slot_opt {
                if let Some(cell) = self.static_slots.get_mut(slot as usize) {
                    *cell = val;
                    self.static_version = self.static_version.wrapping_add(1).max(1);
                    return;
                }
            }
        }

        // 2. Not in `static_slots`: update or insert ONLY `typed_key` in `static_fields`.
        if !descriptor.is_empty() {
            if let Some(entry) = self.static_fields.get_mut(&owner) {
                let updated_existing = Self::with_typed_key(field_name, descriptor, |typed_key| {
                    if let Some(slot) = entry.get_mut(typed_key) {
                        *slot = val;
                        true
                    } else {
                        false
                    }
                });
                if updated_existing {
                    self.static_version = self.static_version.wrapping_add(1).max(1);
                    return;
                }
            }
            let typed_key = format!("{}:{}", field_name, descriptor);
            let entry = self.static_fields.entry(owner).or_default();
            entry.insert(typed_key, val);
        } else {
            let entry = self.static_fields.entry(owner).or_default();
            if let Some((_, slot)) = entry
                .iter_mut()
                .find(|(k, _)| k.split_once(':').is_some_and(|(name, _)| name == field_name))
            {
                *slot = val;
            } else if let Some(slot) = entry.get_mut(field_name) {
                *slot = val;
            } else {
                entry.insert(format!("{}:", field_name), val);
            }
        }
        self.static_version = self.static_version.wrapping_add(1).max(1);
    }

    pub fn is_array_assignable_to(&self, src_desc: &str, tgt_desc: &str) -> bool {
        let src = normalize_class_name(src_desc);
        let tgt = normalize_class_name(tgt_desc);
        if src == tgt
            || tgt == "java/lang/Object"
            || tgt == "Ljava/lang/Object;"
            || tgt == "java/lang/Cloneable"
            || tgt == "Ljava/lang/Cloneable;"
            || tgt == "java/io/Serializable"
            || tgt == "Ljava/io/Serializable;"
        {
            return true;
        }
        let src_dims = src.bytes().take_while(|&b| b == b'[').count();
        let tgt_dims = tgt.bytes().take_while(|&b| b == b'[').count();
        if src_dims == 0 || tgt_dims == 0 || src_dims < tgt_dims {
            return false;
        }
        if src_dims > tgt_dims {
            let tgt_comp = &tgt[tgt_dims..];
            return tgt_comp == "Ljava/lang/Object;"
                || tgt_comp == "java/lang/Object"
                || tgt_comp == "Ljava/lang/Cloneable;"
                || tgt_comp == "java/lang/Cloneable"
                || tgt_comp == "Ljava/io/Serializable;"
                || tgt_comp == "java/io/Serializable";
        }
        let src_elem = &src[src_dims..];
        let tgt_elem = &tgt[tgt_dims..];
        if src_elem.len() == 1 && tgt_elem.len() == 1 {
            return src_elem == tgt_elem;
        }
        fn strip_l(s: &str) -> &str {
            s.strip_prefix('L')
                .and_then(|r| r.strip_suffix(';'))
                .unwrap_or(s)
        }
        if (src_elem.starts_with('L') || src_elem.contains('/'))
            && (tgt_elem.starts_with('L') || tgt_elem.contains('/'))
        {
            return self.is_instance_of(strip_l(src_elem), strip_l(tgt_elem));
        }
        false
    }

    /// Returns `true` if `class_name` is a built-in class or an application class
    /// that inherits from or implements any built-in class/interface other than `java/lang/Object`.
    pub fn has_builtin_non_object_super(&self, class_name: &str) -> bool {
        let norm = normalize_class_name(class_name);
        if let Some(&cached) = self.builtin_non_obj_cache.borrow().get(norm.as_ref()) {
            return cached;
        }
        if !self.classes.contains_key(norm.as_ref()) {
            let res = norm.as_ref() != "java/lang/Object";
            self.builtin_non_obj_cache
                .borrow_mut()
                .insert(norm.into_owned(), res);
            return res;
        }
        let mut res = false;
        let mut visited = HashSet::new();
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(norm.to_string());
        while let Some(c) = queue.pop_front() {
            if !visited.insert(c.clone()) {
                continue;
            }
            if let Some(cf) = self.get_class(&c) {
                if let Some(ref sup) = cf.super_class {
                    if sup != "java/lang/Object" {
                        queue.push_back(sup.clone());
                    }
                }
                for iface in &cf.interfaces {
                    if iface != "java/lang/Object" {
                        queue.push_back(iface.clone());
                    }
                }
            } else if c != "java/lang/Object" {
                res = true;
                break;
            }
        }
        self.builtin_non_obj_cache
            .borrow_mut()
            .insert(norm.into_owned(), res);
        res
    }

    /// Returns the nearest non-app, non-`java/lang/Object` superclass in the class chain of `class_name`,
    /// cached for O(1) routing of app subclass calls in `NativeBridge::dispatch`.
    pub fn nearest_builtin_super(&self, class_name: &str) -> Option<String> {
        let norm = normalize_class_name(class_name);
        if let Some(cached) = self.builtin_super_cache.borrow().get(norm.as_ref()) {
            return cached.clone();
        }
        let mut cur = norm.to_string();
        let mut depth = 0usize;
        let mut result = None;
        while depth < 32 {
            depth += 1;
            if let Some(cf) = self.get_class(&cur) {
                match &cf.super_class {
                    Some(sup) => cur = sup.clone(),
                    None => break,
                }
            } else {
                if cur != "java/lang/Object" {
                    result = Some(cur);
                }
                break;
            }
        }
        self.builtin_super_cache
            .borrow_mut()
            .insert(norm.into_owned(), result.clone());
        result
    }

    pub fn is_instance_of(&self, actual_class: &str, target_class: &str) -> bool {
        if actual_class == target_class || target_class == "java/lang/Object" {
            return true;
        }
        let act = normalize_class_name(actual_class);
        let tgt = normalize_class_name(target_class);
        if act == tgt || tgt == "java/lang/Object" {
            return true;
        }

        let h = fast_hash2(act.as_ref(), tgt.as_ref());
        if let Some((c1, c2, cached)) = self.instance_of_cache.borrow().get(&h) {
            if c1 == act.as_ref() && c2 == tgt.as_ref() {
                return *cached;
            }
        }

        let mut visited = HashSet::new();
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(act.to_string());

        let mut result = false;
        while let Some(cls_name) = queue.pop_front() {
            if !visited.insert(cls_name.clone()) {
                continue;
            }
            if cls_name == tgt.as_ref() {
                result = true;
                break;
            }
            match cls_name.as_str() {
                "java/io/DataInputStream" => queue.push_back("java/io/DataInput".to_string()),
                "java/io/DataOutputStream" => queue.push_back("java/io/DataOutput".to_string()),
                "javax/microedition/media/Player" => {
                    queue.push_back("javax/microedition/media/Controllable".to_string())
                }
                _ => {}
            }
            if let Some(cls) = self.get_class(&cls_name) {
                if let Some(ref sup) = cls.super_class {
                    queue.push_back(sup.clone());
                }
                for iface in &cls.interfaces {
                    queue.push_back(iface.clone());
                }
            } else if let Some(sup) = builtin_super(&cls_name) {
                queue.push_back(sup.to_string());
            } else {
                let builtin_sup = match cls_name.as_str() {
                    "com/nokia/mid/ui/FullCanvas" => Some("javax/microedition/lcdui/Canvas"),
                    "javax/microedition/lcdui/game/GameCanvas" => {
                        Some("javax/microedition/lcdui/Canvas")
                    }
                    "javax/microedition/lcdui/Canvas" => {
                        Some("javax/microedition/lcdui/Displayable")
                    }
                    "javax/microedition/lcdui/Screen" => {
                        Some("javax/microedition/lcdui/Displayable")
                    }
                    "javax/microedition/lcdui/Form" => Some("javax/microedition/lcdui/Screen"),
                    "javax/microedition/lcdui/List" => Some("javax/microedition/lcdui/Screen"),
                    "javax/microedition/lcdui/TextBox" => Some("javax/microedition/lcdui/Screen"),
                    "javax/microedition/lcdui/Alert" => Some("javax/microedition/lcdui/Screen"),
                    "javax/microedition/lcdui/Displayable" => Some("java/lang/Object"),
                    "javax/microedition/midlet/MIDlet" => Some("java/lang/Object"),
                    "java/io/ByteArrayInputStream" | "java/io/DataInputStream" => {
                        Some("java/io/InputStream")
                    }
                    "java/io/ByteArrayOutputStream" | "java/io/DataOutputStream" => {
                        Some("java/io/OutputStream")
                    }
                    "java/io/InputStream" | "java/io/OutputStream" => Some("java/lang/Object"),
                    _ => None,
                };
                if let Some(sup) = builtin_sup {
                    queue.push_back(sup.to_string());
                }
            }
        }
        self.instance_of_cache
            .borrow_mut()
            .insert(h, (act.to_string(), tgt.to_string(), result));
        result
    }
}

/// Parse parameter descriptors: returns count of parameters
pub fn parse_param_count(descriptor: &str) -> usize {
    let mut count = 0;
    if let Some(start) = descriptor.find('(') {
        if let Some(end) = descriptor.find(')') {
            let params = &descriptor[start + 1..end];
            let mut chars = params.chars();
            while let Some(c) = chars.next() {
                match c {
                    'Z' | 'B' | 'C' | 'S' | 'I' | 'J' | 'F' | 'D' => count += 1,
                    'L' => {
                        count += 1;
                        for ch in chars.by_ref() {
                            if ch == ';' {
                                break;
                            }
                        }
                    }
                    '[' => {
                        // Skip array dimensions
                        while let Some(&next_c) = chars.clone().peekable().peek() {
                            if next_c == '[' {
                                chars.next();
                            } else {
                                break;
                            }
                        }
                        if let Some(next_c) = chars.next() {
                            if next_c == 'L' {
                                for ch in chars.by_ref() {
                                    if ch == ';' {
                                        break;
                                    }
                                }
                            }
                        }
                        count += 1;
                    }
                    _ => {}
                }
            }
        }
    }
    count
}

#[cfg(test)]
mod exception_hierarchy_tests {
    use super::*;

    #[test]
    fn catch_by_superclass_matches_subclass() {
        let loader = ClassLoader::new();
        // Every thrown runtime exception must be catchable as Exception, which
        // is what almost every J2ME `catch (Exception e)` block relies on.
        for leaf in [
            "java/lang/NullPointerException",
            "java/lang/ArithmeticException",
            "java/lang/ArrayIndexOutOfBoundsException",
            "java/lang/NumberFormatException",
            "java/lang/ClassCastException",
        ] {
            assert!(
                loader.is_instance_of(leaf, "java/lang/Exception"),
                "{leaf} must be catchable as java/lang/Exception"
            );
            assert!(
                loader.is_instance_of(leaf, "java/lang/Throwable"),
                "{leaf} must be catchable as java/lang/Throwable"
            );
        }
    }

    #[test]
    fn unrelated_exception_is_not_caught() {
        let loader = ClassLoader::new();
        assert!(!loader.is_instance_of("java/lang/NullPointerException", "java/io/IOException"));
        assert!(!loader.is_instance_of("java/io/IOException", "java/lang/RuntimeException"));
    }

    #[test]
    fn rms_exceptions_are_catchable_as_exception() {
        let loader = ClassLoader::new();
        assert!(loader.is_instance_of(
            "javax/microedition/rms/RecordStoreNotFoundException",
            "java/lang/Exception"
        ));
        assert!(loader.is_instance_of(
            "javax/microedition/rms/RecordStoreNotFoundException",
            "javax/microedition/rms/RecordStoreException"
        ));
    }
}

#[cfg(test)]
mod static_fields_resolution_tests {
    use super::*;
    use crate::classfile::class_file::{ClassFile, FieldInfo};

    fn make_test_class(name: &str, super_name: Option<&str>, fields: &[(&str, &str)]) -> ClassFile {
        let mut cf = ClassFile {
            magic: 0xCAFEBABE,
            minor_version: 0,
            major_version: 45,
            constant_pool: crate::classfile::constant_pool::ConstantPool {
                entries: Vec::new(),
            },
            access_flags: 0x0001,
            this_class: name.to_string(),
            super_class: super_name.map(|s| s.to_string()),
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            attributes: Vec::new(),
        };
        for &(fname, fdesc) in fields {
            cf.fields.push(FieldInfo {
                access_flags: 0x0008, // ACC_STATIC
                name: fname.to_string(),
                descriptor: fdesc.to_string(),
                attributes: Vec::new(),
            });
        }
        cf
    }

    #[test]
    fn static_field_inheritance() {
        let mut loader = ClassLoader::new();
        // Base class has static field "SHARED_FLAG:I"
        let base = make_test_class(
            "com/test/Base",
            Some("java/lang/Object"),
            &[("SHARED_FLAG", "I")],
        );
        // Derived class inherits without redeclaring
        let derived = make_test_class("com/test/Derived", Some("com/test/Base"), &[]);
        loader.define_class(base);
        loader.define_class(derived);

        // Put static via Base
        loader.set_static("com/test/Base", "SHARED_FLAG", "I", JavaValue::Int(42));
        // Get static via Derived resolves to Base
        assert_eq!(
            loader.get_static("com/test/Derived", "SHARED_FLAG", "I"),
            JavaValue::Int(42)
        );
        // Put static via Derived resolves to Base
        loader.set_static("com/test/Derived", "SHARED_FLAG", "I", JavaValue::Int(100));
        assert_eq!(
            loader.get_static("com/test/Base", "SHARED_FLAG", "I"),
            JavaValue::Int(100)
        );
    }

    #[test]
    fn static_field_hiding_same_signature() {
        let mut loader = ClassLoader::new();
        // Base has "ID:I"
        let base = make_test_class("com/test/Base", Some("java/lang/Object"), &[("ID", "I")]);
        // Child also defines "ID:I" (hiding)
        let child = make_test_class("com/test/Child", Some("com/test/Base"), &[("ID", "I")]);
        loader.define_class(base);
        loader.define_class(child);

        loader.set_static("com/test/Base", "ID", "I", JavaValue::Int(10));
        loader.set_static("com/test/Child", "ID", "I", JavaValue::Int(20));

        // Child.ID must not overwrite Base.ID!
        assert_eq!(
            loader.get_static("com/test/Base", "ID", "I"),
            JavaValue::Int(10)
        );
        assert_eq!(
            loader.get_static("com/test/Child", "ID", "I"),
            JavaValue::Int(20)
        );
    }

    #[test]
    fn static_fields_same_name_different_descriptors() {
        let mut loader = ClassLoader::new();
        // A single class declaring "val:I" and "val:Ljava/lang/String;"
        let cls = make_test_class(
            "com/test/Multi",
            Some("java/lang/Object"),
            &[("val", "I"), ("val", "Ljava/lang/String;")],
        );
        loader.define_class(cls);

        loader.set_static("com/test/Multi", "val", "I", JavaValue::Int(777));
        loader.set_static(
            "com/test/Multi",
            "val",
            "Ljava/lang/String;",
            JavaValue::Object(Some(crate::heap::object::ObjectId(5))),
        );

        assert_eq!(
            loader.get_static("com/test/Multi", "val", "I"),
            JavaValue::Int(777)
        );
        assert_eq!(
            loader.get_static("com/test/Multi", "val", "Ljava/lang/String;"),
            JavaValue::Object(Some(crate::heap::object::ObjectId(5)))
        );
    }

    #[test]
    fn cache_hit_and_miss_metrics() {
        let mut loader = ClassLoader::new();
        let cls = make_test_class(
            "com/test/CacheSubject",
            Some("java/lang/Object"),
            &[("fieldA", "I")],
        );
        loader.define_class(cls);

        assert_eq!(loader.field_cache_hits.get(), 0);
        assert_eq!(loader.field_cache_misses.get(), 0);

        // First resolution: cache miss
        let owner1 = loader.resolve_field_owner("com/test/CacheSubject", "fieldA", "I");
        assert_eq!(owner1, "com/test/CacheSubject");
        assert_eq!(loader.field_cache_misses.get(), 1);
        assert_eq!(loader.field_cache_hits.get(), 0);

        // Second resolution: cache hit
        let owner2 = loader.resolve_field_owner("com/test/CacheSubject", "fieldA", "I");
        assert_eq!(owner2, "com/test/CacheSubject");
        assert_eq!(loader.field_cache_hits.get(), 1);
        assert_eq!(loader.field_cache_misses.get(), 1);

        // Defining an unrelated class preserves positive cache entries for CacheSubject (incremental)
        let inv_before = loader.cache_invalidations.get();
        let another = make_test_class("com/test/Another", Some("java/lang/Object"), &[]);
        loader.define_class(another);
        assert_eq!(loader.cache_invalidations.get(), inv_before + 1);
        loader.resolve_field_owner("com/test/CacheSubject", "fieldA", "I");
        assert_eq!(loader.field_cache_hits.get(), 2);
        assert_eq!(loader.field_cache_misses.get(), 1);

        // Redefining CacheSubject itself invalidates its cached entry -> miss
        let redefined = make_test_class(
            "com/test/CacheSubject",
            Some("java/lang/Object"),
            &[("fieldA", "I")],
        );
        loader.define_class(redefined);
        loader.resolve_field_owner("com/test/CacheSubject", "fieldA", "I");
        assert_eq!(loader.field_cache_misses.get(), 2);
    }

    #[test]
    fn clinit_tracking_exactly_once() {
        let mut loader = ClassLoader::new();
        assert!(!loader.is_initialized("com.test.ClinitCls"));
        loader.mark_initialized("com.test.ClinitCls");
        assert!(loader.is_initialized("com/test/ClinitCls"));
        assert!(loader.is_initialized("com.test.ClinitCls"));
    }

    #[test]
    fn disjoint_partition_put_static_leaves_no_stale_entry_in_static_fields() {
        let mut loader = ClassLoader::new();
        let cls = make_test_class(
            "com/test/Disjoint",
            Some("java/lang/Object"),
            &[("REF", "Ljava/lang/Object;"), ("COUNT", "I")],
        );
        loader.define_class(cls);
        loader.mark_initialized("com/test/Disjoint");

        // define_class must store only typed_key, never bare field_name
        {
            let map = loader.static_fields.get("com/test/Disjoint").expect("class map");
            assert!(map.contains_key("REF:Ljava/lang/Object;"));
            assert!(!map.contains_key("REF"));
            assert!(map.contains_key("COUNT:I"));
            assert!(!map.contains_key("COUNT"));
        }

        // Write initial value before slot migration
        let obj1 = JavaValue::Object(Some(ObjectId(11)));
        loader.set_static("com/test/Disjoint", "REF", "Ljava/lang/Object;", obj1);
        assert!(
            !loader
                .static_fields
                .get("com/test/Disjoint")
                .is_some_and(|m| m.contains_key("REF"))
        );

        // Migrate REF to static_slots: value must MOVE out of static_fields
        let slot = loader
            .resolve_static_slot("com/test/Disjoint", "REF", "Ljava/lang/Object;")
            .expect("slot allocated");
        assert_eq!(loader.get_static_slot(slot), Some(obj1));
        {
            let map = loader.static_fields.get("com/test/Disjoint").expect("class map");
            assert!(!map.contains_key("REF:Ljava/lang/Object;"));
            assert!(!map.contains_key("REF"));
            assert!(map.contains_key("COUNT:I"));
        }

        // set_static on migrated field must update static_slots ONLY without re-inserting into static_fields
        let obj2 = JavaValue::Object(Some(ObjectId(22)));
        loader.set_static("com/test/Disjoint", "REF", "Ljava/lang/Object;", obj2);
        assert_eq!(loader.get_static_slot(slot), Some(obj2));
        assert_eq!(
            loader.get_static("com/test/Disjoint", "REF", "Ljava/lang/Object;"),
            obj2
        );
        {
            let map = loader.static_fields.get("com/test/Disjoint").expect("class map");
            assert!(!map.contains_key("REF:Ljava/lang/Object;"));
            assert!(!map.contains_key("REF"));
        }

        // Fast-path PutStatic clearing to NULL leaves zero stale refs in static_fields
        assert!(loader.set_static_slot(slot, JavaValue::NULL));
        assert_eq!(
            loader.get_static("com/test/Disjoint", "REF", "Ljava/lang/Object;"),
            JavaValue::NULL
        );
        assert!(
            !loader
                .static_fields
                .get("com/test/Disjoint")
                .is_some_and(|m| m.contains_key("REF:Ljava/lang/Object;") || m.contains_key("REF"))
        );
    }

    #[test]
    fn get_static_empty_descriptor_reads_live_static_slot() {
        let mut loader = ClassLoader::new();
        let cls = make_test_class("com/test/EmptyDesc", Some("java/lang/Object"), &[("VAL", "I")]);
        loader.define_class(cls);
        loader.mark_initialized("com/test/EmptyDesc");

        let slot = loader
            .resolve_static_slot("com/test/EmptyDesc", "VAL", "I")
            .expect("slot allocated");
        assert!(loader.set_static_slot(slot, JavaValue::Int(999)));

        assert_eq!(
            loader.get_static("com/test/EmptyDesc", "VAL", ""),
            JavaValue::Int(999)
        );
        let mut heap = Heap::new();
        assert_eq!(
            loader.get_static_with_heap(&mut heap, "com/test/EmptyDesc", "VAL", ""),
            JavaValue::Int(999)
        );

        // Synthetic class (not in self.classes) migrated to static_slots must still resolve & read via ""
        loader.set_static("com/test/Synth", "FLAG", "I", JavaValue::Int(77));
        loader.mark_initialized("com/test/Synth");
        let synth_slot = loader
            .resolve_static_slot("com/test/Synth", "FLAG", "I")
            .expect("synth slot");
        assert!(loader.set_static_slot(synth_slot, JavaValue::Int(88)));
        assert_eq!(
            loader.resolve_field_owner("com/test/Synth", "FLAG", ""),
            "com/test/Synth"
        );
        assert_eq!(
            loader.get_static("com/test/Synth", "FLAG", ""),
            JavaValue::Int(88)
        );
    }

    #[test]
    fn interface_static_constant_resolution_jvms_5_4_3_2() {
        let mut loader = ClassLoader::new();
        let super_iface = make_test_class(
            "com/test/SuperIface",
            Some("java/lang/Object"),
            &[("SUPER_CONST", "I")],
        );
        let mut sub_iface = make_test_class(
            "com/test/SubIface",
            Some("java/lang/Object"),
            &[("SUB_CONST", "I"), ("SHADOW", "I")],
        );
        sub_iface.interfaces.push("com/test/SuperIface".to_string());

        let base_cls = make_test_class(
            "com/test/BaseCls",
            Some("java/lang/Object"),
            &[("SHADOW", "I"), ("BASE_ONLY", "I")],
        );
        let mut impl_cls = make_test_class("com/test/ImplCls", Some("com/test/BaseCls"), &[]);
        impl_cls.interfaces.push("com/test/SubIface".to_string());

        loader.define_class(super_iface);
        loader.define_class(sub_iface);
        loader.define_class(base_cls);
        loader.define_class(impl_cls);

        loader.set_static("com/test/SuperIface", "SUPER_CONST", "I", JavaValue::Int(1234));
        loader.set_static("com/test/SubIface", "SUB_CONST", "I", JavaValue::Int(5678));
        loader.set_static("com/test/SubIface", "SHADOW", "I", JavaValue::Int(1));
        loader.set_static("com/test/BaseCls", "SHADOW", "I", JavaValue::Int(2));

        // Direct superinterface & transitive superinterface constants resolve properly
        assert_eq!(
            loader.resolve_field_owner("com/test/ImplCls", "SUB_CONST", "I"),
            "com/test/SubIface"
        );
        assert_eq!(
            loader.resolve_field_owner("com/test/ImplCls", "SUPER_CONST", "I"),
            "com/test/SuperIface"
        );
        assert_eq!(
            loader.get_static("com/test/ImplCls", "SUPER_CONST", "I"),
            JavaValue::Int(1234)
        );
        // JVMS §5.4.3.2 step 2: direct superinterfaces searched before superclass
        assert_eq!(
            loader.resolve_field_owner("com/test/ImplCls", "SHADOW", "I"),
            "com/test/SubIface"
        );
        assert_eq!(
            loader.get_static("com/test/ImplCls", "SHADOW", "I"),
            JavaValue::Int(1)
        );
        assert_eq!(
            loader.resolve_field_owner("com/test/ImplCls", "BASE_ONLY", "I"),
            "com/test/BaseCls"
        );

        // Cycle protection on malformed cyclic interfaces
        let mut cyc_a = make_test_class("com/test/CycA", Some("java/lang/Object"), &[]);
        cyc_a.interfaces.push("com/test/CycB".to_string());
        let mut cyc_b = make_test_class("com/test/CycB", Some("java/lang/Object"), &[]);
        cyc_b.interfaces.push("com/test/CycA".to_string());
        loader.define_class(cyc_a);
        loader.define_class(cyc_b);
        assert_eq!(
            loader.resolve_field_owner("com/test/CycA", "MISSING", "I"),
            "com/test/CycA"
        );
    }

    #[test]
    fn sync_static_fields_to_slots_preserves_object_default_and_cleans_legacy_aliases() {
        let mut loader = ClassLoader::new();
        let cls = make_test_class(
            "com/test/RestoreCls",
            Some("java/lang/Object"),
            &[
                ("OBJ", "Ljava/lang/Object;"),
                ("CNT", "I"),
                ("LNG", "J"),
                ("UNSLOTTED", "I"),
            ],
        );
        loader.define_class(cls);
        loader.mark_initialized("com/test/RestoreCls");

        let obj_slot = loader
            .resolve_static_slot("com/test/RestoreCls", "OBJ", "Ljava/lang/Object;")
            .expect("obj slot");
        let cnt_slot = loader
            .resolve_static_slot("com/test/RestoreCls", "CNT", "I")
            .expect("cnt slot");
        let lng_slot = loader
            .resolve_static_slot("com/test/RestoreCls", "LNG", "J")
            .expect("lng slot");

        assert!(loader.set_static_slot(obj_slot, JavaValue::Object(Some(ObjectId(9)))));
        assert!(loader.set_static_slot(cnt_slot, JavaValue::Int(55)));

        // Snapshot merges static_slots + static_fields in J2SS v1 format
        let snap = loader.static_fields_snapshot();
        assert_eq!(
            snap.get("com/test/RestoreCls").and_then(|m| m.get("OBJ:Ljava/lang/Object;")),
            Some(&JavaValue::Object(Some(ObjectId(9))))
        );
        assert_eq!(
            snap.get("com/test/RestoreCls").and_then(|m| m.get("CNT:I")),
            Some(&JavaValue::Int(55))
        );

        // Simulate loading an old v1 savestate where OBJ and LNG are missing, CNT and UNSLOTTED
        // have legacy bare aliases, and TestClass has a standalone bare entry "marker".
        let mut restored = HashMap::new();
        let mut cls_map = HashMap::new();
        cls_map.insert("CNT:I".to_string(), JavaValue::Int(77));
        cls_map.insert("CNT".to_string(), JavaValue::Int(77));
        cls_map.insert("UNSLOTTED:I".to_string(), JavaValue::Int(12));
        cls_map.insert("UNSLOTTED".to_string(), JavaValue::Int(12));
        restored.insert("com/test/RestoreCls".to_string(), cls_map);

        let mut bare_cls = HashMap::new();
        bare_cls.insert("marker".to_string(), JavaValue::Object(Some(ObjectId(42))));
        restored.insert("TestClass".to_string(), bare_cls);

        loader.static_fields = restored;
        loader.sync_static_fields_to_slots();

        // Missing Object / Long slots must get descriptor defaults (NULL / Long(0)), NOT Int(0)
        assert_eq!(loader.get_static_slot(obj_slot), Some(JavaValue::NULL));
        assert_eq!(loader.get_static_slot(lng_slot), Some(JavaValue::Long(0)));
        assert_eq!(loader.get_static_slot(cnt_slot), Some(JavaValue::Int(77)));

        // Migrated CNT and legacy aliases CNT / UNSLOTTED must be removed; UNSLOTTED:I kept
        let cls_after = loader
            .static_fields
            .get("com/test/RestoreCls")
            .expect("class map");
        assert!(!cls_after.contains_key("CNT:I"));
        assert!(!cls_after.contains_key("CNT"));
        assert!(!cls_after.contains_key("UNSLOTTED"));
        assert_eq!(cls_after.get("UNSLOTTED:I"), Some(&JavaValue::Int(12)));

        // Standalone bare entry without typed_key must be preserved
        assert_eq!(
            loader
                .static_fields
                .get("TestClass")
                .and_then(|m| m.get("marker")),
            Some(&JavaValue::Object(Some(ObjectId(42))))
        );
    }

    #[test]
    fn resolve_static_slot_pending_string_guard_is_per_field() {
        let mut loader = ClassLoader::new();
        let cls = make_test_class(
            "com/test/StrConsts",
            Some("java/lang/Object"),
            &[
                ("CONST_S", "Ljava/lang/String;"),
                ("OTHER_S", "Ljava/lang/String;"),
            ],
        );
        loader.define_class(cls);
        loader.pending_string_constants.insert(
            (
                "com/test/StrConsts".to_string(),
                "CONST_S:Ljava/lang/String;".to_string(),
            ),
            "hello".to_string(),
        );
        loader.mark_initialized("com/test/StrConsts");

        // CONST_S has a pending constant -> blocked until interned via heap
        assert_eq!(
            loader.resolve_static_slot("com/test/StrConsts", "CONST_S", "Ljava/lang/String;"),
            None
        );
        // OTHER_S has no pending constant -> must NOT be blocked by CONST_S
        assert!(
            loader
                .resolve_static_slot("com/test/StrConsts", "OTHER_S", "Ljava/lang/String;")
                .is_some()
        );

        // Once interned via get_static_with_heap, CONST_S can be promoted to a slot
        let mut heap = Heap::new();
        let val = loader.get_static_with_heap(
            &mut heap,
            "com/test/StrConsts",
            "CONST_S",
            "Ljava/lang/String;",
        );
        let slot = loader
            .resolve_static_slot("com/test/StrConsts", "CONST_S", "Ljava/lang/String;")
            .expect("CONST_S slot after interning");
        assert_eq!(loader.get_static_slot(slot), Some(val));
    }
}
