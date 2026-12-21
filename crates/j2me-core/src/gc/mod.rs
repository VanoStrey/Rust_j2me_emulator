use crate::heap::object::{Heap, ObjectId};
use crate::heap::value::JavaValue;
use crate::threads::green_thread::GreenThread;
use crate::vm::class_loader::ClassLoader;

pub struct GarbageCollector;

impl GarbageCollector {
    pub fn collect(
        heap: &mut Heap,
        threads: &[GreenThread],
        class_loader: &ClassLoader,
        extra_roots: &[ObjectId],
    ) -> usize {
        Self::collect_with_edges(heap, threads, class_loader, extra_roots, &[])
    }

    pub fn collect_with_edges(
        heap: &mut Heap,
        threads: &[GreenThread],
        class_loader: &ClassLoader,
        extra_roots: &[ObjectId],
        native_edges: &[(ObjectId, ObjectId)],
    ) -> usize {
        let mut roots = Vec::new();

        // 1. Thread call stacks (frames, operand stacks, locals)
        for t in threads {
            if !t.is_alive() {
                continue;
            }
            if let Some(id) = t.java_thread_obj {
                roots.push(id);
            }
            match t.state {
                crate::threads::green_thread::ThreadState::Waiting {
                    monitor: Some(mon_id),
                    ..
                }
                | crate::threads::green_thread::ThreadState::Blocked {
                    monitor: mon_id, ..
                } => {
                    roots.push(mon_id);
                }
                _ => {}
            }
            roots.extend_from_slice(&t.pending_monitor_releases);
            for frame in &t.call_stack {
                if let Some(mon_id) = frame.sync_monitor {
                    roots.push(mon_id);
                }
                for val in &frame.stack {
                    if let JavaValue::Object(Some(id)) = val {
                        roots.push(*id);
                    }
                }
                for val in &frame.locals {
                    if let JavaValue::Object(Some(id)) = val {
                        roots.push(*id);
                    }
                }
            }
        }

        // 2. Static class fields (HashMap + flat static_slots fast-path)
        for class_fields in class_loader.static_fields.values() {
            for val in class_fields.values() {
                if let JavaValue::Object(Some(id)) = val {
                    roots.push(*id);
                }
            }
        }
        for val in &class_loader.static_slots {
            if let JavaValue::Object(Some(id)) = val {
                roots.push(*id);
            }
        }

        // 2b. Class loader class objects (java/lang/Class instances)
        for id in class_loader.class_objects.values() {
            roots.push(*id);
        }

        // 3. Extra native roots
        roots.extend_from_slice(extra_roots);

        // Run mark-and-sweep with conditional native edges
        heap.collect_garbage_with_edges(&roots, native_edges)
    }
}
