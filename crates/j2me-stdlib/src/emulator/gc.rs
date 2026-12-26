//! Mark-and-Sweep GC root/edge orchestration and native peer map sweeping.

use super::{J2meEmulator, DEFAULT_GC_BYTE_WATERMARK};

impl J2meEmulator {
    pub fn total_managed_bytes(&self) -> usize {
        self.heap
            .estimated_bytes()
            .saturating_add(self.context.native_pixel_bytes())
    }

    /// Perform explicit mark-and-sweep garbage collection, returning count of collected objects.
    pub fn force_gc(&mut self) -> usize {
        self.gc_count += 1;
        let mut roots = Vec::new();
        let mut native_edges = Vec::new();

        // 1. Strong runtime roots: active displayable, MIDlet instance, UI event queue, active timers,
        // actively playing audio Players, and contended/owned monitors.
        if let Some(id) = self.context.current_displayable {
            roots.push(id);
        }
        if let Some(id) = self.midlet_obj {
            roots.push(id);
        }
        self.context.ui_queue.gc_roots(&mut roots);
        roots.extend(self.context.deferred_call_serially.iter().copied());
        self.context.timers.gc_roots(&mut roots);

        for (&p_id, player) in &self.context.players {
            if player.state == crate::media::manager::STATE_STARTED {
                roots.push(p_id);
            }
        }
        for (&mon_id, mon) in &self.scheduler.monitors {
            if mon.owner.is_some() || !mon.wait_set.is_empty() || !mon.entry_set.is_empty() {
                roots.push(mon_id);
            }
        }
        if let Some(
            crate::bridge::context::GraphicsTarget::Image(id)
            | crate::bridge::context::GraphicsTarget::GameCanvas(id),
        ) = self.context.m3g_bound_target
        {
            roots.push(id);
        }

        // 2. Conditional native peer edges (`parent -> child` traversed iff `parent` is marked live).
        // Native peer keys themselves are NOT pinned as strong roots so unreachable objects are swept.
        for (&g_id, gc) in &self.context.graphics_contexts {
            match gc.target {
                crate::bridge::context::GraphicsTarget::Image(img_id) => {
                    native_edges.push((g_id, img_id));
                }
                crate::bridge::context::GraphicsTarget::GameCanvas(cid) => {
                    native_edges.push((g_id, cid));
                }
                _ => {}
            }
        }
        for (&dg_id, &g_id) in &self.context.dg_to_graphics {
            native_edges.push((dg_id, g_id));
        }
        for (&disp_id, cmds) in &self.context.displayable_commands {
            if let Some(listener) = cmds.listener {
                native_edges.push((disp_id, listener));
            }
            for &cmd_id in &cmds.commands {
                native_edges.push((disp_id, cmd_id));
            }
        }
        for (&l_id, list) in &self.context.lists {
            if let Some(cmd) = list.select_command {
                native_edges.push((l_id, cmd));
            }
            for elem in &list.elements {
                if let Some(img) = elem.image_part {
                    native_edges.push((l_id, img));
                }
            }
        }
        for (&f_id, form) in &self.context.forms {
            for &item_id in &form.items {
                native_edges.push((f_id, item_id));
            }
        }
        for (&si_id, si) in &self.context.string_items {
            if let Some(font_id) = si.font {
                native_edges.push((si_id, font_id));
            }
        }
        for (&tl_id, tl) in &self.context.tiled_layers {
            if let Some(iid) = tl.image_id {
                native_edges.push((tl_id, iid));
            }
        }
        for (&lm_id, lm) in &self.context.layer_managers {
            for &layer_id in &lm.layers {
                native_edges.push((lm_id, layer_id));
            }
        }
        for (&parent_id, children) in &self.context.m3g_children {
            for &c in children {
                native_edges.push((parent_id, c));
            }
        }
        for (&p_id, &vc_id) in &self.context.player_volume_controls {
            native_edges.push((p_id, vc_id));
            native_edges.push((vc_id, p_id));
        }
        for (&vc_id, vc) in &self.context.volume_controls {
            if let Some(p_id) = vc.player_obj {
                native_edges.push((vc_id, p_id));
            }
        }

        let collected = j2me_core::gc::GarbageCollector::collect_with_edges(
            &mut self.heap,
            &self.scheduler.threads,
            &self.class_loader,
            &roots,
            &native_edges,
        );

        // 3. Sweep unmarked native peers across all VmContext & Scheduler maps.
        self.context
            .images
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .graphics_contexts
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context.dg_to_graphics.retain(|dg_id, g_id| {
            self.heap.get(*dg_id).is_some() && self.heap.get(*g_id).is_some()
        });
        self.context
            .lists
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .text_boxes
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .forms
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .string_items
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .tiled_layers
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .sprites
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .dates
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .layer_managers
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .m3g_transforms
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .m3g_transform_components
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .m3g_camera_projections
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context.m3g_children.retain(|id, children| {
            if self.heap.get(*id).is_none() {
                return false;
            }
            children.retain(|c| self.heap.get(*c).is_some());
            true
        });
        self.context
            .volume_controls
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context.player_volume_controls.retain(|p_id, vc_id| {
            self.heap.get(*p_id).is_some() && self.heap.get(*vc_id).is_some()
        });
        self.context
            .players
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context
            .message_digests
            .retain(|id, _| self.heap.get(*id).is_some());
        self.context.displayable_commands.retain(|id, cmds| {
            if self.heap.get(*id).is_none() {
                return false;
            }
            cmds.commands.retain(|c| self.heap.get(*c).is_some());
            if let Some(l) = cmds.listener {
                if self.heap.get(l).is_none() {
                    cmds.listener = None;
                }
            }
            true
        });
        self.context.timers.purge_dead_objects(&self.heap);
        self.scheduler.monitors.retain(|id, m| {
            self.heap.get(*id).is_some()
                && (m.owner.is_some() || !m.wait_set.is_empty() || !m.entry_set.is_empty())
        });

        let active_gc_targets: std::collections::HashSet<j2me_core::heap::object::ObjectId> = self
            .context
            .graphics_contexts
            .values()
            .filter_map(|gc| match gc.target {
                crate::bridge::context::GraphicsTarget::GameCanvas(cid) => Some(cid),
                _ => None,
            })
            .collect();
        self.context
            .game_canvas_buffers
            .retain(|id, _| self.heap.get(*id).is_some() || active_gc_targets.contains(id));
        self.context
            .game_canvas_suppress_keys
            .retain(|id, _| self.heap.get(*id).is_some());
        if let Some(id) = self.last_displayable {
            if self.heap.get(id).is_none() {
                self.last_displayable = None;
            }
        }
        self.context
            .call_serially_executed_this_tick
            .retain(|id| self.heap.get(*id).is_some());

        let live_bytes = self.total_managed_bytes();
        self.next_gc_bytes = live_bytes
            .saturating_add(live_bytes / 2)
            .max(DEFAULT_GC_BYTE_WATERMARK);
        let live_objs = self.heap.live_objects();
        self.next_gc_objects = live_objs.saturating_add(live_objs / 2).max(25_000);
        self.last_periodic_gc_ms = self.scheduler.current_time_ms;

        #[cfg(debug_assertions)]
        {
            if let Some(id) = self.context.current_displayable {
                debug_assert!(
                    self.heap.get(id).is_some(),
                    "GC invariant violated: current_displayable {:?} points to freed slot",
                    id
                );
            }
            if let Some(id) = self.midlet_obj {
                debug_assert!(
                    self.heap.get(id).is_some(),
                    "GC invariant violated: midlet_obj {:?} points to freed slot",
                    id
                );
            }
            if let Some(id) = self.last_displayable {
                debug_assert!(
                    self.heap.get(id).is_some(),
                    "GC invariant violated: last_displayable {:?} points to freed slot",
                    id
                );
            }
            debug_assert!(self.context.images.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.graphics_contexts.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self
                .context
                .dg_to_graphics
                .iter()
                .all(|(k, v)| self.heap.get(*k).is_some() && self.heap.get(*v).is_some()));
            debug_assert!(self.context.lists.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.text_boxes.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.forms.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.string_items.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.tiled_layers.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.sprites.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.dates.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.layer_managers.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.m3g_transforms.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self
                .context
                .m3g_transform_components
                .keys()
                .all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self
                .context
                .m3g_camera_projections
                .keys()
                .all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.m3g_children.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.volume_controls.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self
                .context
                .player_volume_controls
                .iter()
                .all(|(k, v)| self.heap.get(*k).is_some() && self.heap.get(*v).is_some()));
            debug_assert!(self.context.players.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self.context.message_digests.keys().all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self
                .context
                .displayable_commands
                .keys()
                .all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self
                .context
                .game_canvas_suppress_keys
                .keys()
                .all(|id| self.heap.get(*id).is_some()));
            debug_assert!(self
                .context
                .game_canvas_buffers
                .keys()
                .all(|id| self.heap.get(*id).is_some() || active_gc_targets.contains(id)));
            debug_assert!(self
                .context
                .call_serially_executed_this_tick
                .iter()
                .all(|id| self.heap.get(*id).is_some()));
        }

        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::context::M3gTransformComponents;
    use j2me_core::heap::value::JavaValue;
    use j2me_core::vm::frame::Frame;
    use std::sync::Arc;

    #[test]
    fn m3g_child_does_not_pin_parent_world_and_transform_components_are_swept() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        let world = emu.heap.alloc_instance("javax/microedition/m3g/World");
        let child = emu.heap.alloc_instance("javax/microedition/m3g/Mesh");
        let dead_node = emu.heap.alloc_instance("javax/microedition/m3g/Node");

        emu.context.m3g_children.insert(world, vec![child]);
        emu.context
            .m3g_transform_components
            .insert(dead_node, M3gTransformComponents::default());
        emu.context
            .m3g_transform_components
            .insert(child, M3gTransformComponents::default());

        // Root ONLY child (NOT world) on a thread local
        let mut frame = Frame::new(
            "Test".into(),
            "run".into(),
            "()V".into(),
            Arc::new(Vec::new()),
            1,
            1,
            Vec::new(),
            Arc::new(std::collections::HashMap::new()),
        );
        frame.set_local(0, JavaValue::Object(Some(child)));
        emu.scheduler.spawn("main", frame, None);

        // Also seed dangling last_displayable & call_serially_executed_this_tick
        emu.last_displayable = Some(dead_node);
        emu.context.call_serially_executed_this_tick.insert(dead_node);

        emu.force_gc();

        assert!(
            emu.heap.get(world).is_none(),
            "Unreferenced parent World must NOT be pinned by child"
        );
        assert!(emu.heap.get(child).is_some(), "Rooted child must survive");
        assert!(emu.context.m3g_transform_components.contains_key(&child));
        assert!(!emu.context.m3g_transform_components.contains_key(&dead_node));
        assert_eq!(emu.last_displayable, None);
        assert!(emu.context.call_serially_executed_this_tick.is_empty());
    }
}
