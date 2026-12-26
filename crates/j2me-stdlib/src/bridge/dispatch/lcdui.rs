//! MIDP 2.0 LCDUI & MIDlet: Display, Canvas, Form, List, TextBox, TextField, Alert, Image, Font, CustomItem

#[allow(unused_imports)]
use crate::bridge::context::{
    FormState, GraphicsTarget, ListElement, ListState, StringItemState, TextBoxState,
    TiledLayerState, VmContext,
};
#[allow(unused_imports)]
use crate::bridge::native_bridge::{
    graphics_target_name, is_builtin_interface, with_graphics_target_mut, with_graphics_target_ref,
    ArrayCopyError, NativeBridge,
};
#[allow(unused_imports)]
use crate::midp::lcdui::font::FontSpec;
#[allow(unused_imports)]
use crate::midp::lcdui::image::{make_rgba, unpack_rgba, Image};
#[allow(unused_imports)]
use crate::nokia::direct_graphics::DirectGraphics;
#[allow(unused_imports)]
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
#[allow(unused_imports)]
use j2me_core::heap::value::JavaValue;
#[allow(unused_imports)]
use j2me_core::threads::green_thread::ThreadState;
#[allow(unused_imports)]
use j2me_core::threads::scheduler::Scheduler;
#[allow(unused_imports)]
use j2me_core::vm::class_loader::ClassLoader;
#[allow(unused_imports)]
use j2me_core::vm::frame::Frame;
#[allow(unused_imports)]
use std::sync::Arc;

impl NativeBridge {
    #[allow(clippy::too_many_arguments, clippy::ptr_arg, clippy::needless_borrow, clippy::collapsible_match, unused_variables)]
    pub(in crate::bridge) fn dispatch_lcdui(
        cls: &str,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Option<Result<Option<JavaValue>, String>> {
        // 17. MIDlet
        if cls.ends_with("MIDlet")
            || cls == "javax/microedition/midlet/MIDlet"
            || class_loader.is_instance_of(&cls, "javax/microedition/midlet/MIDlet")
        {
            match method_name {
                "getAppProperty" => {
                    let key_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let key = key_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    if let Some(ref jar) = context.jar {
                        if let Some(ref manifest) = jar.manifest {
                            if let Some(val) = manifest.get(&key) {
                                let val_id = heap.alloc_string(val);
                                return Some(Ok(Some(JavaValue::Object(Some(val_id)))));
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "platformRequest" => {
                    return Some(Ok(Some(JavaValue::Int(1))));
                }
                "checkPermission" => {
                    return Some(Ok(Some(JavaValue::Int(1))));
                }
                "notifyDestroyed" => {
                    context.is_destroyed = true;
                    context.ui_queue.clear();
                    context.deferred_call_serially.clear();
                    for player in context.players.values_mut() {
                        player.stop();
                    }
                    return Some(Ok(None));
                }
                "notifyPaused" => {
                    context.is_app_paused = true;
                    return Some(Ok(None));
                }
                "resumeRequest" => return Some(Ok(None)),
                _ => {}
            }
        }

        // 18. Display & Displayable
        if cls == "javax/microedition/lcdui/Display" {
            match method_name {
                "getDisplay" => {
                    let disp_id = heap.alloc_instance("javax/microedition/lcdui/Display");
                    return Some(Ok(Some(JavaValue::Object(Some(disp_id)))));
                }
                "setCurrent" => {
                    let dispable = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if dispable.is_none() && !context.is_destroyed {
                        // JSR-118 §Display.setCurrent(null): background hint only.
                        // Keep the foreground Displayable active so the MIDlet stays visible
                        // and can continue receiving key/command events (e.g. if a game calls
                        // setCurrent(menu) before its loader thread finishes creating `menu`).
                        return Some(Ok(None));
                    }
                    if args.len() >= 2 {
                        let next_disp = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                        if let Some(alert_id) = dispable {
                            heap.set_field(alert_id, "__next_displayable", JavaValue::Object(next_disp));
                        }
                    } else if let Some(alert_id) = dispable {
                        let is_alert = heap
                            .get(alert_id)
                            .and_then(|o| match o {
                                ObjectData::Instance(i) => Some(
                                    i.class_name == "javax/microedition/lcdui/Alert"
                                        || class_loader.is_instance_of(
                                            &i.class_name,
                                            "javax/microedition/lcdui/Alert",
                                        ),
                                ),
                                _ => None,
                            })
                            .unwrap_or(false);
                        if is_alert {
                            heap.set_field(
                                alert_id,
                                "__next_displayable",
                                JavaValue::Object(context.current_displayable),
                            );
                        }
                    }
                    let prev_dispable = context.current_displayable;
                    let was_paused = context.is_app_paused;
                    context.is_app_paused = false;
                    let is_active_game_canvas = dispable
                        .and_then(|id| heap.get(id))
                        .and_then(|o| o.as_instance())
                        .map(|inst| {
                            class_loader.is_instance_of(
                                &inst.class_name,
                                "javax/microedition/lcdui/game/GameCanvas",
                            ) && class_loader
                                .find_method(
                                    &inst.class_name,
                                    "paint",
                                    "(Ljavax/microedition/lcdui/Graphics;)V",
                                )
                                .is_none()
                        })
                        .unwrap_or(false);
                    context.current_displayable = dispable;
                    context.screen_dirty = true;
                    if !is_active_game_canvas {
                        context.repaint_requested = true;
                    }

                    if prev_dispable != dispable || was_paused {
                        if prev_dispable != dispable {
                            context.command_menu_open = false;
                            context.command_menu_index = 0;
                            context.framebuffer.fill(0xFF00_0000);
                            if let Some(wb) = context.whitebox.as_mut() {
                                wb.clear_frame_texts();
                            }
                            context.ui_queue.canvas_changed(prev_dispable, dispable);
                            context.key_states = 0;
                            context.latched_key_states = 0;
                        } else if was_paused {
                            if let Some(new_id) = dispable {
                                context.ui_queue.post_show_notify(new_id);
                            }
                        }

                        if thread_idx < scheduler.threads.len() {
                            // 1. Prepare showNotify on new displayable (pushed first, executes last)
                            if let Some(new_id) = dispable {
                                context.ui_queue.cancel_show_notify_for(new_id);
                                if let Some(ObjectData::Instance(inst)) = heap.get(new_id) {
                                    let cls = inst.class_name.clone();
                                    if let Some(show_m) = class_loader.find_method(&cls, "showNotify", "()V") {
                                        let mut show_frame = Frame::new(
                                            cls.to_string(),
                                            "showNotify".to_string(),
                                            "()V".to_string(),
                                            Arc::clone(&show_m.instructions),
                                            show_m.max_locals,
                                            show_m.max_stack,
                                            show_m.exception_table.clone(),
                                            Arc::clone(&show_m.pc_map),
                                        )
                                        .with_method_id(show_m.method_id);
                                        show_frame.set_local(0, JavaValue::Object(Some(new_id)));
                                        if show_m.is_synchronized() {
                                            show_frame.sync_monitor = Some(new_id);
                                            let tid = scheduler.threads[thread_idx].id;
                                            if !scheduler.try_acquire_monitor(tid, new_id) {
                                                scheduler.block_on_monitor(tid, new_id, 1);
                                            }
                                        }
                                        scheduler.threads[thread_idx].call_stack.push(show_frame);
                                    }
                                }
                            }

                            // 2. Prepare hideNotify on old displayable (only if displayable actually changed)
                            if prev_dispable != dispable {
                                if let Some(old_id) = prev_dispable {
                                    context.ui_queue.cancel_hide_notify_for(old_id);
                                    if let Some(ObjectData::Instance(inst)) = heap.get(old_id) {
                                        let cls = inst.class_name.clone();
                                        if let Some(hide_m) = class_loader.find_method(&cls, "hideNotify", "()V") {
                                            let mut hide_frame = Frame::new(
                                                cls,
                                                "hideNotify".to_string(),
                                                "()V".to_string(),
                                                Arc::clone(&hide_m.instructions),
                                                hide_m.max_locals,
                                                hide_m.max_stack,
                                                hide_m.exception_table.clone(),
                                                Arc::clone(&hide_m.pc_map),
                                            )
                                            .with_method_id(hide_m.method_id);
                                            hide_frame.set_local(0, JavaValue::Object(Some(old_id)));
                                            if hide_m.is_synchronized() {
                                                hide_frame.sync_monitor = Some(old_id);
                                                let tid = scheduler.threads[thread_idx].id;
                                                if !scheduler.try_acquire_monitor(tid, old_id) {
                                                    scheduler.block_on_monitor(tid, old_id, 1);
                                                }
                                            }
                                            scheduler.threads[thread_idx].call_stack.push(hide_frame);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(disp_id) = dispable {
                        if !is_active_game_canvas {
                            context.request_repaint(disp_id);
                        }
                    }
                    return Some(Ok(None));
                }
                "setCurrentItem" => {
                    if let Some(item_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some((&form_id, _)) = context
                            .forms
                            .iter()
                            .find(|(_, f)| f.items.contains(&item_id))
                        {
                            context.is_app_paused = false;
                            context.current_displayable = Some(form_id);
                            context.request_repaint(form_id);
                        }
                    }
                    return Some(Ok(None));
                }
                "getCurrent" => {
                    return Some(Ok(Some(JavaValue::Object(context.current_displayable))));
                }
                "isColor" => return Some(Ok(Some(JavaValue::Int(1)))),
                "numColors" => return Some(Ok(Some(JavaValue::Int(65536)))),
                "numAlphaLevels" => return Some(Ok(Some(JavaValue::Int(256)))),
                "flashBacklight" => return Some(Ok(Some(JavaValue::Int(1)))),
                "getColor" => return Some(Ok(Some(JavaValue::Int(0x00FFFFFF)))),
                "getBorderStyle" => return Some(Ok(Some(JavaValue::Int(0)))),
                "getBestImageWidth" | "getBestImageHeight" => return Some(Ok(Some(JavaValue::Int(16)))),
                "vibrate" => {
                    let dur = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    context.vibration_active = dur > 0;
                    return Some(Ok(Some(JavaValue::Int(1))));
                }
                "callSerially" => {
                    if let Some(r_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        context.post_call_serially(r_id);
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if method_name == "addCommand" {
            if let (Some(disp_id), Some(cmd_id)) = (
                receiver,
                args.first().and_then(|v| v.as_object().ok().flatten()),
            ) {
                context.add_command(disp_id, cmd_id, heap);
            }
            return Some(Ok(None));
        }

        if method_name == "removeCommand" {
            if let (Some(disp_id), Some(cmd_id)) = (
                receiver,
                args.first().and_then(|v| v.as_object().ok().flatten()),
            ) {
                context.remove_command(disp_id, cmd_id);
            }
            return Some(Ok(None));
        }

        if method_name == "setCommandListener" {
            if let Some(disp_id) = receiver {
                let listener = args.first().and_then(|v| v.as_object().ok().flatten());
                context.set_command_listener(disp_id, listener);
            }
            return Some(Ok(None));
        }

        let is_displayable = cls.ends_with("Canvas")
            || cls.ends_with("FullCanvas")
            || cls == "javax/microedition/lcdui/Displayable"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Displayable")
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Canvas")
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/game/GameCanvas");

        if is_displayable {
            match method_name {
                "getWidth" => return Some(Ok(Some(JavaValue::Int(context.screen_width as i32)))),
                "getHeight" => {
                    let disp_id = receiver.or(context.current_displayable);
                    let is_full = if let Some(id) = disp_id {
                        let is_full_canvas = if let Some(ObjectData::Instance(inst)) = heap.get(id)
                        {
                            class_loader
                                .is_instance_of(&inst.class_name, "com/nokia/mid/ui/FullCanvas")
                        } else {
                            false
                        };
                        context
                            .displayable_commands
                            .get(&id)
                            .map(|e| e.is_full_screen)
                            .unwrap_or(is_full_canvas)
                    } else {
                        false
                    };
                    let h = if is_full {
                        context.screen_height as i32
                    } else {
                        (context.screen_height as i32) - (context.softkey_bar_height() as i32)
                    };
                    return Some(Ok(Some(JavaValue::Int(h))));
                }
                "isShown" => {
                    let is_current = (receiver.is_none() || receiver == context.current_displayable) && !context.is_app_paused;
                    if !is_current {
                        context.time_polls_this_tick = context.time_polls_this_tick.saturating_add(1);
                        if context.time_polls_this_tick >= 64 {
                            if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                                t.state = ThreadState::Sleeping {
                                    wake_time_ms: scheduler.current_time_ms + 1,
                                };
                            }
                            let other_ready = scheduler
                                .threads
                                .iter()
                                .enumerate()
                                .any(|(i, t)| i != thread_idx && t.state == ThreadState::Ready);
                            if !other_ready {
                                context.tick_budget_exhausted = true;
                            }
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(if is_current { 1 } else { 0 }))));
                }
                "repaint" => {
                    if let Some(disp_id) = receiver.or(context.current_displayable) {
                        if context.current_displayable == Some(disp_id) {
                            context.repaint_requested = true;
                            context.request_repaint(disp_id);
                        }
                    }
                    return Some(Ok(None));
                }
                "paint" => {
                    if let (Some(canvas_id), Some(g_id)) = (
                        receiver,
                        args.first().and_then(|v| v.as_object().ok()).flatten(),
                    ) {
                        if let Some(buf) = context.game_canvas_buffers.get(&canvas_id).cloned() {
                            let w = context.screen_width as usize;
                            let h = context.screen_height as usize;
                            if buf.len() == w * h {
                                if let Some(gc) = context.graphics_contexts.get(&g_id) {
                                    if matches!(gc.target, GraphicsTarget::Display) {
                                        context.framebuffer.copy_from_slice(&buf);
                                        context.screen_dirty = true;
                                    }
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "serviceRepaints" => {
                    let target_disp = receiver.or(context.current_displayable);
                    if let Some(disp_id) = target_disp {
                        if context.current_displayable != Some(disp_id) {
                            return Some(Ok(None));
                        }
                        if thread_idx < scheduler.threads.len() {
                            let tid = scheduler.threads[thread_idx].id;
                            let other_painting = scheduler.threads.iter().enumerate().any(|(i, t)| {
                                i != thread_idx
                                    && t.call_stack.iter().any(|f| f.method_name == "paint")
                                    && !matches!(t.state, ThreadState::Blocked { monitor, .. } if scheduler.get_monitor_owner(monitor) == Some(tid))
                            });
                            if other_painting {
                                if let Some(frame) = scheduler
                                    .threads
                                    .get_mut(thread_idx)
                                    .and_then(|t| t.current_frame_mut())
                                {
                                    if receiver.is_some()
                                        && matches!(
                                            frame.instructions.get(frame.prev_pc as usize),
                                            Some(
                                                j2me_core::vm::instruction::Instruction::InvokeVirtual { .. }
                                                    | j2me_core::vm::instruction::Instruction::InvokeSpecial { .. }
                                            )
                                        )
                                    {
                                        frame.push(JavaValue::Object(receiver));
                                        frame.pc = frame.prev_pc as usize;
                                    }
                                }
                                if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                                    t.state = ThreadState::Sleeping {
                                        wake_time_ms: scheduler.current_time_ms + 1,
                                    };
                                }
                                return Some(Ok(None));
                            }
                        }
                        if !context.repaint_requested && !context.ui_queue.has_pending_paint(disp_id)
                        {
                            return Some(Ok(None));
                        }
                        context.repaint_requested = false;
                        if context.repaints_this_tick >= context.max_repaints_per_tick {
                            context.tick_budget_exhausted = true;
                        }
                        context.repaints_this_tick += 1;
                        context.paint_calls_count += 1;
                        context.ui_queue.cancel_repaints_for(disp_id);
                        if let Some(ObjectData::Instance(inst)) = heap.get(disp_id) {
                            let cls = inst.class_name.clone();
                            if let Some(paint_m) = class_loader.find_method(
                                &cls,
                                "paint",
                                "(Ljavax/microedition/lcdui/Graphics;)V",
                            ) {
                                let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
                                context.get_or_create_graphics(g_id, GraphicsTarget::Display);
                                let mut paint_frame = Frame::new(
                                    cls.to_string(),
                                    "paint".to_string(),
                                    "(Ljavax/microedition/lcdui/Graphics;)V".to_string(),
                                    Arc::clone(&paint_m.instructions),
                                    paint_m.max_locals,
                                    paint_m.max_stack,
                                    paint_m.exception_table.clone(),
                                    Arc::clone(&paint_m.pc_map),
                                )
                                .with_method_id(paint_m.method_id);
                                paint_frame.set_local(0, JavaValue::Object(Some(disp_id)));
                                paint_frame.set_local(1, JavaValue::Object(Some(g_id)));
                                if paint_m.is_synchronized() {
                                    paint_frame.sync_monitor = Some(disp_id);
                                    let tid = scheduler.threads[thread_idx].id;
                                    if !scheduler.try_acquire_monitor(tid, disp_id) {
                                        scheduler.block_on_monitor(tid, disp_id, 1);
                                    }
                                }
                                if thread_idx < scheduler.threads.len() {
                                    scheduler.threads[thread_idx].call_stack.push(paint_frame);

                                    // If showNotify is still pending in ui_queue, push it ON TOP so it runs BEFORE paint
                                    let has_pending_show = context.ui_queue.has_pending_show_notify(disp_id);
                                    if has_pending_show {
                                        context.ui_queue.cancel_show_notify_for(disp_id);
                                        if let Some(show_m) = class_loader.find_method(&cls, "showNotify", "()V") {
                                            let mut show_frame = Frame::new(
                                                cls,
                                                "showNotify".to_string(),
                                                "()V".to_string(),
                                                Arc::clone(&show_m.instructions),
                                                show_m.max_locals,
                                                show_m.max_stack,
                                                show_m.exception_table.clone(),
                                                Arc::clone(&show_m.pc_map),
                                            )
                                            .with_method_id(show_m.method_id);
                                            show_frame.set_local(0, JavaValue::Object(Some(disp_id)));
                                            if show_m.is_synchronized() {
                                                show_frame.sync_monitor = Some(disp_id);
                                                let tid = scheduler.threads[thread_idx].id;
                                                if !scheduler.try_acquire_monitor(tid, disp_id) {
                                                    scheduler.block_on_monitor(tid, disp_id, 1);
                                                }
                                            }
                                            scheduler.threads[thread_idx].call_stack.push(show_frame);
                                        }
                                    }
                                }
                            } else if let Some(src_buf) =
                                context.game_canvas_buffers.get(&disp_id)
                            {
                                if src_buf.len() == context.framebuffer.len() {
                                    context.framebuffer.copy_from_slice(src_buf);
                                }
                            }
                        }
                    }
                    context.screen_dirty = true;
                    return Some(Ok(None));
                }
                "isDoubleBuffered" => return Some(Ok(Some(JavaValue::Int(1)))),
                "setFullScreenMode" => {
                    let mode = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0) != 0;
                    if let Some(disp_id) = receiver.or(context.current_displayable) {
                        let prev_mode = context.displayable_commands.get(&disp_id).map(|e| e.is_full_screen).unwrap_or(false);
                        let entry = context.displayable_commands.entry(disp_id).or_default();
                        entry.is_full_screen = mode;

                        let w = context.screen_width as i32;
                        let h = if mode {
                            context.screen_height as i32
                        } else {
                            (context.screen_height as i32) - (context.softkey_bar_height() as i32)
                        };

                        if prev_mode != mode && context.current_displayable == Some(disp_id) {
                            if let Some(ObjectData::Instance(inst)) = heap.get(disp_id) {
                                let cls = inst.class_name.clone();
                                if let Some(m) = class_loader.find_method(&cls, "sizeChanged", "(II)V") {
                                    let mut frame = Frame::new(
                                        cls,
                                        "sizeChanged".to_string(),
                                        "(II)V".to_string(),
                                        Arc::clone(&m.instructions),
                                        m.max_locals,
                                        m.max_stack,
                                        m.exception_table.clone(),
                                        Arc::clone(&m.pc_map),
                                    )
                                    .with_method_id(m.method_id);
                                    frame.set_local(0, JavaValue::Object(Some(disp_id)));
                                    frame.set_local(1, JavaValue::Int(w));
                                    frame.set_local(2, JavaValue::Int(h));
                                    if m.is_synchronized() {
                                        frame.sync_monitor = Some(disp_id);
                                        if thread_idx < scheduler.threads.len() {
                                            let tid = scheduler.threads[thread_idx].id;
                                            if !scheduler.try_acquire_monitor(tid, disp_id) {
                                                scheduler.block_on_monitor(tid, disp_id, 1);
                                            }
                                        }
                                    }
                                    if thread_idx < scheduler.threads.len() {
                                        scheduler.threads[thread_idx].call_stack.push(frame);
                                    }
                                }
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "flushGraphics" => {
                    let canvas_id = receiver.unwrap_or(ObjectId(0));
                    if context.current_displayable == Some(canvas_id) {
                        if let Some(src_buf) = context.game_canvas_buffers.get(&canvas_id) {
                            if src_buf.len() == context.framebuffer.len() {
                                context.repaints_this_tick += 1;
                                context.paint_calls_count += 1;
                                if context.repaints_this_tick >= context.max_repaints_per_tick {
                                    context.tick_budget_exhausted = true;
                                }
                                if args.len() >= 4 {
                                    let x = args[0].as_int().unwrap_or(0);
                                    let y = args[1].as_int().unwrap_or(0);
                                    let w = args[2].as_int().unwrap_or(0);
                                    let h = args[3].as_int().unwrap_or(0);
                                    if w > 0 && h > 0 {
                                        let sw = context.screen_width as i32;
                                        let sh = context.screen_height as i32;
                                        let x1 = x.max(0).min(sw);
                                        let y1 = y.max(0).min(sh);
                                        let x2 = (x + w).max(0).min(sw);
                                        let y2 = (y + h).max(0).min(sh);
                                        if x2 > x1 && y2 > y1 {
                                            let copy_w = (x2 - x1) as usize;
                                            for row in y1..y2 {
                                                let row_src = (row * sw + x1) as usize;
                                                let row_dst = (row * sw + x1) as usize;
                                                context.framebuffer[row_dst..row_dst + copy_w]
                                                    .copy_from_slice(
                                                        &src_buf[row_src..row_src + copy_w],
                                                    );
                                            }
                                            context.screen_dirty = true;
                                            if let Some(wb) = context.whitebox.as_mut() {
                                                wb.commit_frame_texts();
                                            }
                                            context.fb_publishes_count += 1;
                                            let new_hash = crate::bridge::context::hash_framebuffer(&context.framebuffer);
                                            if new_hash != context.last_framebuffer_hash {
                                                context.last_framebuffer_hash = new_hash;
                                                context.framebuffer_changes_count += 1;
                                            }
                                        }
                                    }
                                } else {
                                    context.framebuffer.copy_from_slice(src_buf);
                                    context.screen_dirty = true;
                                    if let Some(wb) = context.whitebox.as_mut() {
                                        wb.commit_frame_texts();
                                    }
                                    context.fb_publishes_count += 1;
                                    let new_hash = crate::bridge::context::hash_framebuffer(&context.framebuffer);
                                    if new_hash != context.last_framebuffer_hash {
                                        context.last_framebuffer_hash = new_hash;
                                        context.framebuffer_changes_count += 1;
                                    }
                                }
                            }
                        }
                    } else {
                        context.repaints_this_tick += 1;
                        if context.repaints_this_tick >= context.max_repaints_per_tick {
                            if let Some(t) = scheduler.threads.get_mut(thread_idx) {
                                t.state = ThreadState::Sleeping {
                                    wake_time_ms: scheduler.current_time_ms + 1,
                                };
                            }
                            let other_ready = scheduler
                                .threads
                                .iter()
                                .enumerate()
                                .any(|(i, t)| i != thread_idx && t.state == ThreadState::Ready);
                            if !other_ready {
                                context.tick_budget_exhausted = true;
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "getGraphics" => {
                    let canvas_id = receiver.unwrap_or(ObjectId(0));
                    context.get_or_create_game_canvas_buffer(canvas_id);
                    let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
                    let sw = context.screen_width as i32;
                    let sh = context.screen_height as i32;
                    let gc =
                        context.get_or_create_graphics(g_id, GraphicsTarget::GameCanvas(canvas_id));
                    gc.target = GraphicsTarget::GameCanvas(canvas_id);
                    gc.graphics.reset_state(sw, sh);
                    return Some(Ok(Some(JavaValue::Object(Some(g_id)))));
                }
                "getKeyStates" => {
                    let states = context.get_and_clear_key_states();
                    if states != 0 {
                        context.input_affected_game_state = true;
                    }
                    return Some(Ok(Some(JavaValue::Int(states))));
                }
                "getGameAction" => {
                    let key = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let action = match key {
                        -1 | 50 | 1 => 1,                 // UP (or KEY_NUM2 or Canvas.UP)
                        -3 | 52 | 2 => 2,                 // LEFT (or KEY_NUM4 or Canvas.LEFT)
                        -4 | 54 | 5 => 5,                 // RIGHT (or KEY_NUM6 or Canvas.RIGHT)
                        -2 | 56 | 6 => 6,                 // DOWN (or KEY_NUM8 or Canvas.DOWN)
                        -5 | 53 | 13 | 32 | 8 => 8,       // FIRE (or KEY_NUM5, Enter, Space or Canvas.FIRE)
                        49 | -6 | -21 | 9 => 9,           // GAME_A / SOFT1 / Motorola -21
                        51 | -7 | -22 | 10 => 10,         // GAME_B / SOFT2 / Motorola -22
                        55 | 11 => 11,                    // GAME_C (KEY_NUM7)
                        57 | 12 => 12,                    // GAME_D (KEY_NUM9)
                        _ => 0,
                    };
                    return Some(Ok(Some(JavaValue::Int(action))));
                }
                "getKeyCode" => {
                    let action = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let key = match action {
                        1 => -1,  // UP
                        2 => -3,  // LEFT
                        5 => -4,  // RIGHT
                        6 => -2,  // DOWN
                        8 => -5,  // FIRE
                        9 => -6,  // GAME_A (SOFT1)
                        10 => -7, // GAME_B (SOFT2)
                        11 => 55, // GAME_C
                        12 => 57, // GAME_D
                        _ => 0,
                    };
                    return Some(Ok(Some(JavaValue::Int(key))));
                }
                "getKeyName" => {
                    let key = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let name = match key {
                        -1 => "UP",
                        -2 => "DOWN",
                        -3 => "LEFT",
                        -4 => "RIGHT",
                        -5 => "FIRE",
                        -6 | -21 => "SOFT1",
                        -7 | -22 => "SOFT2",
                        -8 => "CLEAR",
                        48..=57 => {
                            let ch = (b'0' + (key - 48) as u8) as char;
                            let s_id = heap.alloc_string(&ch.to_string());
                            return Some(Ok(Some(JavaValue::Object(Some(s_id)))));
                        }
                        42 => "*",
                        35 => "#",
                        _ => "KEY",
                    };
                    let s_id = heap.alloc_string(name);
                    return Some(Ok(Some(JavaValue::Object(Some(s_id)))));
                }
                "hasRepeatEvents" => return Some(Ok(Some(JavaValue::Int(1)))),
                "hasPointerEvents" => return Some(Ok(Some(JavaValue::Int(1)))),
                "hasPointerMotionEvents" => return Some(Ok(Some(JavaValue::Int(1)))),
                "keyPressed" | "keyReleased" | "keyRepeated" | "pointerPressed"
                | "pointerReleased" | "pointerDragged" | "showNotify" | "hideNotify"
                | "sizeChanged" => return Some(Ok(None)),
                "setTitle" => {
                    let is_screen_subclass = class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Form")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/List")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/TextBox")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Alert");
                    if !is_screen_subclass {
                        if let Some(r_id) = receiver {
                            let title_val = args.first().copied().unwrap_or(JavaValue::NULL);
                            heap.set_field(r_id, "title", title_val);
                            context.screen_dirty = true;
                        }
                        return Some(Ok(None));
                    }
                }
                "getTitle" => {
                    let is_screen_subclass = class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Form")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/List")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/TextBox")
                        || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Alert");
                    if !is_screen_subclass {
                        let title_val = receiver
                            .map(|r_id| heap.get_field(r_id, "title"))
                            .unwrap_or(JavaValue::NULL);
                        return Some(Ok(Some(title_val)));
                    }
                }
                "setTicker" => {
                    if let Some(r_id) = receiver {
                        let ticker_val = args.first().copied().unwrap_or(JavaValue::NULL);
                        heap.set_field(r_id, "ticker", ticker_val);
                    }
                    return Some(Ok(None));
                }
                "getTicker" => {
                    let ticker_val = receiver
                        .map(|r_id| heap.get_field(r_id, "ticker"))
                        .unwrap_or(JavaValue::NULL);
                    return Some(Ok(Some(ticker_val)));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/Ticker"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Ticker")
        {
            let r_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" | "setString" => {
                    let s_val = args.first().copied().unwrap_or(JavaValue::NULL);
                    heap.set_field(r_id, "string", s_val);
                    return Some(Ok(None));
                }
                "getString" => return Some(Ok(Some(heap.get_field(r_id, "string")))),
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/Alert"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Alert")
        {
            let r_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(r_id, "title", *arg);
                    }
                    if let Some(str_arg) = args.get(1) {
                        heap.set_field(r_id, "text", *str_arg);
                    }
                    if let Some(img_arg) = args.get(2) {
                        heap.set_field(r_id, "image", *img_arg);
                    }
                    if let Some(type_arg) = args.get(3) {
                        heap.set_field(r_id, "type", *type_arg);
                    }
                    heap.set_field(r_id, "timeout", JavaValue::Int(2000));
                    return Some(Ok(None));
                }
                "setString" => {
                    if let Some(str_arg) = args.first() {
                        heap.set_field(r_id, "text", *str_arg);
                        context.screen_dirty = true;
                    }
                    return Some(Ok(None));
                }
                "getString" => {
                    let t = heap.get_field(r_id, "text");
                    if matches!(t, JavaValue::Object(Some(_))) {
                        return Some(Ok(Some(t)));
                    }
                    return Some(Ok(Some(heap.get_field(r_id, "title"))));
                }
                "setTitle" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(r_id, "title", *arg);
                        context.screen_dirty = true;
                    }
                    return Some(Ok(None));
                }
                "getTitle" => {
                    return Some(Ok(Some(heap.get_field(r_id, "title"))));
                }
                "setTimeout" => {
                    let t = args.first().and_then(|v| v.as_int().ok()).unwrap_or(2000);
                    heap.set_field(r_id, "timeout", JavaValue::Int(t));
                    return Some(Ok(None));
                }
                "getTimeout" => {
                    let t = heap.get_field(r_id, "timeout").as_int().unwrap_or(2000);
                    return Some(Ok(Some(JavaValue::Int(t))));
                }
                "getDefaultTimeout" => {
                    return Some(Ok(Some(JavaValue::Int(2000))));
                }
                "setImage" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(r_id, "image", *arg);
                    }
                    return Some(Ok(None));
                }
                "getImage" => {
                    return Some(Ok(Some(heap.get_field(r_id, "image"))));
                }
                "setIndicator" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(r_id, "indicator", *arg);
                    }
                    return Some(Ok(None));
                }
                "getIndicator" => {
                    return Some(Ok(Some(heap.get_field(r_id, "indicator"))));
                }
                "setType" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(r_id, "type", *arg);
                    }
                    return Some(Ok(None));
                }
                "getType" => {
                    return Some(Ok(Some(heap.get_field(r_id, "type"))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/AlertType" {
            match method_name {
                "playSound" => return Some(Ok(Some(JavaValue::Int(1)))),
                _ => return Some(Ok(Some(JavaValue::Object(receiver)))),
            }
        }

        if cls == "javax/microedition/lcdui/Command"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Command")
        {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        if let Some(label_arg) = args.first() {
                            heap.set_field(r_id, "label", *label_arg);
                        }
                        if let Some(type_arg) = args.get(1) {
                            heap.set_field(r_id, "commandType", *type_arg);
                        }
                        if let Some(prio_arg) = args.get(2) {
                            heap.set_field(r_id, "priority", *prio_arg);
                        }
                    }
                    return Some(Ok(None));
                }
                "getLabel" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    return Some(Ok(Some(heap.get_field(r_id, "label"))));
                }
                "getCommandType" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    return Some(Ok(Some(heap.get_field(r_id, "commandType"))));
                }
                "getPriority" => {
                    let r_id = receiver.unwrap_or(ObjectId(0));
                    return Some(Ok(Some(heap.get_field(r_id, "priority"))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/Gauge"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Gauge")
        {
            match method_name {
                "<init>" => {
                    if let Some(r_id) = receiver {
                        let label = args.first().copied().unwrap_or(JavaValue::Object(None));
                        let interactive = args.get(1).copied().unwrap_or(JavaValue::Int(0));
                        let max_val = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(100);
                        let init_val = args.get(3).and_then(|v| v.as_int().ok()).unwrap_or(0);
                        heap.set_field(r_id, "label", label);
                        heap.set_field(r_id, "interactive", interactive);
                        heap.set_field(r_id, "maxValue", JavaValue::Int(max_val));
                        heap.set_field(r_id, "value", JavaValue::Int(init_val));
                    }
                    return Some(Ok(None));
                }
                "getValue" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "value").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "setValue" => {
                    if let Some(r_id) = receiver {
                        let v = args.first().copied().unwrap_or(JavaValue::Int(0));
                        heap.set_field(r_id, "value", v);
                    }
                    return Some(Ok(None));
                }
                "getMaxValue" => {
                    let v = receiver
                        .map(|id| {
                            let mv = heap.get_field(id, "maxValue").as_int().unwrap_or(100);
                            if mv <= 0 {
                                100
                            } else {
                                mv
                            }
                        })
                        .unwrap_or(100);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                "setMaxValue" => {
                    if let Some(r_id) = receiver {
                        let v = args.first().copied().unwrap_or(JavaValue::Int(100));
                        heap.set_field(r_id, "maxValue", v);
                    }
                    return Some(Ok(None));
                }
                "isInteractive" => {
                    let v = receiver
                        .map(|id| heap.get_field(id, "interactive").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(v))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/Form"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Form")
        {
            let form_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mut form_state = FormState::default();
                    if let Some(t_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(t_id) {
                            form_state.title = s;
                        }
                        heap.set_field(form_id, "title", JavaValue::Object(Some(t_id)));
                    }
                    context.forms.insert(form_id, form_state);
                    return Some(Ok(None));
                }
                "append" => {
                    let arg_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let form_state = context.forms.entry(form_id).or_default();
                    if let Some(aid) = arg_id {
                        // Check if it's already an item or a plain string
                        let is_item = context.string_items.contains_key(&aid)
                            || heap
                                .get(aid)
                                .map(|o| {
                                    if let ObjectData::Instance(ref inst) = o {
                                        inst.class_name.contains("Item")
                                    } else {
                                        false
                                    }
                                })
                                .unwrap_or(false);

                        let final_item_id = if !is_item {
                            // If passed a String, auto-create a StringItem
                            if let Some(s) = heap.get_string_utf8(aid) {
                                let si_id =
                                    heap.alloc_instance("javax/microedition/lcdui/StringItem");
                                heap.set_field(si_id, "text", JavaValue::Object(Some(aid)));
                                context.string_items.insert(
                                    si_id,
                                    StringItemState {
                                        label: None,
                                        text: Some(s),
                                        appearance_mode: 0,
                                        font: None,
                                    },
                                );
                                si_id
                            } else {
                                aid
                            }
                        } else {
                            aid
                        };

                        form_state.items.push(final_item_id);
                        let idx = (form_state.items.len() - 1) as i32;
                        context.screen_dirty = true;
                        return Some(Ok(Some(JavaValue::Int(idx))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "delete" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(form_state) = context.forms.get_mut(&form_id) {
                        if idx >= 0 && (idx as usize) < form_state.items.len() {
                            form_state.items.remove(idx as usize);
                            context.screen_dirty = true;
                        }
                    }
                    return Some(Ok(None));
                }
                "deleteAll" => {
                    if let Some(form_state) = context.forms.get_mut(&form_id) {
                        form_state.items.clear();
                        context.screen_dirty = true;
                    }
                    return Some(Ok(None));
                }
                "insert" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let item_id = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    if let (Some(form_state), Some(iid)) =
                        (context.forms.get_mut(&form_id), item_id)
                    {
                        let i = (idx.max(0) as usize).min(form_state.items.len());
                        form_state.items.insert(i, iid);
                        context.screen_dirty = true;
                    }
                    return Some(Ok(None));
                }
                "set" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let item_id = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    if let (Some(form_state), Some(iid)) =
                        (context.forms.get_mut(&form_id), item_id)
                    {
                        if idx >= 0 && (idx as usize) < form_state.items.len() {
                            form_state.items[idx as usize] = iid;
                            context.screen_dirty = true;
                        }
                    }
                    return Some(Ok(None));
                }
                "get" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    if let Some(form_state) = context.forms.get(&form_id) {
                        if idx >= 0 && (idx as usize) < form_state.items.len() {
                            return Some(Ok(Some(JavaValue::Object(Some(
                                form_state.items[idx as usize],
                            )))));
                        }
                    }
                    return Some(Ok(Some(JavaValue::NULL)));
                }
                "size" => {
                    let s = context
                        .forms
                        .get(&form_id)
                        .map(|f| f.items.len() as i32)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(s))));
                }
                "getTitle" => {
                    let t_val = heap.get_field(form_id, "title");
                    return Some(Ok(Some(t_val)));
                }
                "setTitle" => {
                    let t_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    heap.set_field(form_id, "title", JavaValue::Object(t_id));
                    if let (Some(form_state), Some(tid)) = (context.forms.get_mut(&form_id), t_id) {
                        if let Some(s) = heap.get_string_utf8(tid) {
                            form_state.title = s;
                        }
                    }
                    context.screen_dirty = true;
                    return Some(Ok(None));
                }
                "setItemStateListener" => {
                    let l_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    heap.set_field(form_id, "itemStateListener", JavaValue::Object(l_id));
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/List"
            || cls == "javax/microedition/lcdui/ChoiceGroup"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/List")
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/ChoiceGroup")
        {
            let list_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mut list_state = ListState::default();
                    if let Some(t_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(t_id) {
                            list_state.title = s;
                        }
                    }
                    if let Some(lt) = args.get(1).and_then(|v| v.as_int().ok()) {
                        list_state.list_type = lt;
                    }
                    if args.len() >= 4 {
                        if let Some(str_arr_id) =
                            args.get(2).and_then(|v| v.as_object().ok()).flatten()
                        {
                            if let Some(ObjectData::Array(ArrayData::Reference(ref str_ids))) =
                                heap.get(str_arr_id).cloned()
                            {
                                let img_ids = args
                                    .get(3)
                                    .and_then(|v| v.as_object().ok())
                                    .flatten()
                                    .and_then(|aid| {
                                        if let Some(ObjectData::Array(ArrayData::Reference(
                                            ref imgs,
                                        ))) = heap.get(aid)
                                        {
                                            Some(imgs.clone())
                                        } else {
                                            None
                                        }
                                    });
                                for (i, &s_opt) in str_ids.iter().enumerate() {
                                    let s_text = s_opt
                                        .and_then(|sid| heap.get_string_utf8(sid))
                                        .unwrap_or_default();
                                    let img_opt = img_ids
                                        .as_ref()
                                        .and_then(|imgs| imgs.get(i).copied().flatten());
                                    list_state.elements.push(ListElement {
                                        string_part: s_text,
                                        image_part: img_opt,
                                        selected: i == 0,
                                    });
                                }
                            }
                        }
                    }
                    context.lists.insert(list_id, list_state);
                    return Some(Ok(None));
                }
                "append" => {
                    let s_text = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let img_part = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    let list = context.lists.entry(list_id).or_default();
                    let idx = list.elements.len() as i32;
                    let is_first = list.elements.is_empty();
                    list.elements.push(ListElement {
                        string_part: s_text,
                        image_part: img_part,
                        selected: is_first,
                    });
                    return Some(Ok(Some(JavaValue::Int(idx))));
                }
                "insert" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s_text = args
                        .get(1)
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let img_part = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let list = context.lists.entry(list_id).or_default();
                    let pos = (idx as usize).min(list.elements.len());
                    list.elements.insert(
                        pos,
                        ListElement {
                            string_part: s_text,
                            image_part: img_part,
                            selected: false,
                        },
                    );
                    return Some(Ok(None));
                }
                "delete" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        list.elements.remove(idx as usize);
                        if list.selected_index >= list.elements.len() as i32 {
                            list.selected_index = (list.elements.len() as i32 - 1).max(0);
                        }
                    }
                    return Some(Ok(None));
                }
                "deleteAll" => {
                    let list = context.lists.entry(list_id).or_default();
                    list.elements.clear();
                    list.selected_index = 0;
                    return Some(Ok(None));
                }
                "set" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let s_text = args
                        .get(1)
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let img_part = args.get(2).and_then(|v| v.as_object().ok()).flatten();
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        list.elements[idx as usize].string_part = s_text;
                        list.elements[idx as usize].image_part = img_part;
                    }
                    return Some(Ok(None));
                }
                "getString" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        let text = list.elements[idx as usize].string_part.clone();
                        let s_id = heap.alloc_string(&text);
                        return Some(Ok(Some(JavaValue::Object(Some(s_id)))));
                    }
                    let exc = heap.alloc_instance("java/lang/IndexOutOfBoundsException");
                    return Some(Err(format!("EXC:java/lang/IndexOutOfBoundsException:{}", exc.0)));
                }
                "getImage" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        return Some(Ok(Some(JavaValue::Object(
                            list.elements[idx as usize].image_part,
                        ))));
                    }
                    return Some(Ok(Some(JavaValue::Object(None))));
                }
                "size" => {
                    let list = context.lists.entry(list_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(list.elements.len() as i32))));
                }
                "getSelectedIndex" => {
                    let list = context.lists.entry(list_id).or_default();
                    if list.elements.is_empty() {
                        return Some(Ok(Some(JavaValue::Int(-1))));
                    }
                    return Some(Ok(Some(JavaValue::Int(list.selected_index))));
                }
                "setSelectedIndex" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let sel = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(1) != 0;
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        list.selected_index = idx;
                        if list.list_type == 1 {
                            for (i, elem) in list.elements.iter_mut().enumerate() {
                                elem.selected = i == idx as usize && sel;
                            }
                        } else {
                            list.elements[idx as usize].selected = sel;
                        }
                    }
                    return Some(Ok(None));
                }
                "setSelectedFlags" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Byte(flags))) = heap.get(arr_id) {
                            let flags_copy = flags.clone();
                            let list = context.lists.entry(list_id).or_default();
                            let mut first_sel: Option<i32> = None;
                            for (i, elem) in list.elements.iter_mut().enumerate() {
                                if i < flags_copy.len() {
                                    let s = flags_copy[i] != 0;
                                    elem.selected = s;
                                    if s && first_sel.is_none() {
                                        first_sel = Some(i as i32);
                                    }
                                }
                            }
                            if let Some(idx) = first_sel {
                                list.selected_index = idx;
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                "getSelectedFlags" => {
                    let mut selected_count = 0i32;
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let list = context.lists.entry(list_id).or_default();
                        let len = list.elements.len();
                        let mut flags_out = vec![0i8; len];
                        for (i, elem) in list.elements.iter().enumerate() {
                            let is_sel = if list.list_type == 3 {
                                list.selected_index == i as i32
                            } else {
                                elem.selected
                            };
                            if is_sel {
                                flags_out[i] = 1;
                                selected_count += 1;
                            }
                        }
                        if let Some(ObjectData::Array(ArrayData::Byte(ref mut arr))) =
                            heap.get_mut(arr_id)
                        {
                            let copy_len = arr.len().min(flags_out.len());
                            arr[..copy_len].copy_from_slice(&flags_out[..copy_len]);
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(selected_count))));
                }
                "isSelected" => {
                    let idx = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.lists.entry(list_id).or_default();
                    if idx >= 0 && (idx as usize) < list.elements.len() {
                        let is_sel = if list.list_type == 3 {
                            list.selected_index == idx
                        } else {
                            list.elements[idx as usize].selected
                        };
                        return Some(Ok(Some(JavaValue::Int(if is_sel { 1 } else { 0 }))));
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "setSelectCommand" => {
                    let cmd_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let list = context.lists.entry(list_id).or_default();
                    list.select_command = cmd_id;
                    return Some(Ok(None));
                }
                "setFont" => return Some(Ok(None)),
                "setFitPolicy" => {
                    let fp = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let list = context.lists.entry(list_id).or_default();
                    list.fit_policy = fp;
                    return Some(Ok(None));
                }
                "getFitPolicy" => {
                    let list = context.lists.entry(list_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(list.fit_policy))));
                }
                "getTitle" | "getLabel" => {
                    let list = context.lists.entry(list_id).or_default();
                    let s_id = heap.alloc_string(&list.title);
                    return Some(Ok(Some(JavaValue::Object(Some(s_id)))));
                }
                "setTitle" | "setLabel" => {
                    let s_opt = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid));
                    let list = context.lists.entry(list_id).or_default();
                    list.title = s_opt.unwrap_or_default();
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/ImageItem"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/ImageItem")
        {
            let item_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let label = args.first().copied().unwrap_or(JavaValue::NULL);
                    let img = args.get(1).copied().unwrap_or(JavaValue::NULL);
                    let layout = args.get(2).copied().unwrap_or(JavaValue::Int(0));
                    let alt_text = args.get(3).copied().unwrap_or(JavaValue::NULL);
                    heap.set_field(item_id, "label", label);
                    heap.set_field(item_id, "image", img);
                    heap.set_field(item_id, "layout", layout);
                    heap.set_field(item_id, "altText", alt_text);
                    return Some(Ok(None));
                }
                "getImage" => return Some(Ok(Some(heap.get_field(item_id, "image")))),
                "setImage" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(item_id, "image", *arg);
                        context.screen_dirty = true;
                    }
                    return Some(Ok(None));
                }
                "getAltText" => return Some(Ok(Some(heap.get_field(item_id, "altText")))),
                "setAltText" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(item_id, "altText", *arg);
                    }
                    return Some(Ok(None));
                }
                "getLayout" => {
                    let l = heap.get_field(item_id, "layout").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(l))));
                }
                "setLayout" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(item_id, "layout", *arg);
                    }
                    return Some(Ok(None));
                }
                "getLabel" => return Some(Ok(Some(heap.get_field(item_id, "label")))),
                "setLabel" => {
                    if let Some(arg) = args.first() {
                        heap.set_field(item_id, "label", *arg);
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/TextBox"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/TextBox")
        {
            let tb_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mut tb_state = TextBoxState::default();
                    if let Some(t_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(t_id) {
                            tb_state.title = s;
                        }
                    }
                    if let Some(txt_id) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(txt_id) {
                            tb_state.text = s;
                        }
                    }
                    if let Some(ms) = args.get(2).and_then(|v| v.as_int().ok()) {
                        tb_state.max_size = ms;
                    }
                    if let Some(c) = args.get(3).and_then(|v| v.as_int().ok()) {
                        tb_state.constraints = c;
                    }
                    tb_state.caret_position = tb_state.text.len() as i32;
                    context.text_boxes.insert(tb_id, tb_state);
                    return Some(Ok(None));
                }
                "getString" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    let s_id = heap.alloc_string(&tb.text);
                    return Some(Ok(Some(JavaValue::Object(Some(s_id)))));
                }
                "setString" => {
                    let s = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    tb.text = s;
                    tb.caret_position = tb.text.len() as i32;
                    return Some(Ok(None));
                }
                "size" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(tb.text.len() as i32))));
                }
                "getMaxSize" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(tb.max_size.max(256)))));
                }
                "setMaxSize" => {
                    let ms = args.first().and_then(|v| v.as_int().ok()).unwrap_or(256);
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    tb.max_size = ms;
                    return Some(Ok(Some(JavaValue::Int(ms))));
                }
                "getCaretPosition" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(tb.caret_position))));
                }
                "getConstraints" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(tb.constraints))));
                }
                "setConstraints" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    tb.constraints = c;
                    return Some(Ok(None));
                }
                "getTitle" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    let s_id = heap.alloc_string(&tb.title);
                    return Some(Ok(Some(JavaValue::Object(Some(s_id)))));
                }
                "setTitle" => {
                    let s = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    tb.title = s;
                    return Some(Ok(None));
                }
                "getChars" => {
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    let utf16: Vec<u16> = tb.text.encode_utf16().collect();
                    let mut copied = 0i32;
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Char(dst))) = heap.get_mut(arr_id) {
                            let n = dst.len().min(utf16.len());
                            dst[..n].copy_from_slice(&utf16[..n]);
                            copied = n as i32;
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(copied))));
                }
                "setChars" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let chars = match heap.get(arr_id) {
                            Some(ObjectData::Array(ArrayData::Char(v))) => v.clone(),
                            _ => Vec::new(),
                        };
                        let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                        let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(chars.len() as i32).max(0) as usize;
                        let start = off.min(chars.len());
                        let end = start.saturating_add(len).min(chars.len());
                        let text = String::from_utf16_lossy(&chars[start..end]);
                        let tb = context.text_boxes.entry(tb_id).or_default();
                        tb.text = text;
                        tb.caret_position = tb.text.len() as i32;
                    }
                    return Some(Ok(None));
                }
                "insert" => {
                    let ins = if let Some(sid) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        heap.get_string_utf8(sid).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let pos = args.last().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    let byte_idx = tb.text.char_indices().nth(pos).map(|(i, _)| i).unwrap_or(tb.text.len());
                    tb.text.insert_str(byte_idx, &ins);
                    tb.caret_position = tb.text.len() as i32;
                    return Some(Ok(None));
                }
                "delete" => {
                    let off = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let len = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let tb = context.text_boxes.entry(tb_id).or_default();
                    let chars: Vec<char> = tb.text.chars().collect();
                    let start = off.min(chars.len());
                    let end = start.saturating_add(len).min(chars.len());
                    tb.text = chars[..start].iter().chain(chars[end..].iter()).collect();
                    tb.caret_position = tb.text.len() as i32;
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/TextField"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/TextField")
        {
            let tf_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    let mut tb_state = TextBoxState::default();
                    if let Some(t_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(t_id) {
                            tb_state.title = s;
                        }
                    }
                    if let Some(txt_id) = args.get(1).and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(s) = heap.get_string_utf8(txt_id) {
                            tb_state.text = s;
                        }
                    }
                    if let Some(ms) = args.get(2).and_then(|v| v.as_int().ok()) {
                        tb_state.max_size = ms;
                    }
                    if let Some(c) = args.get(3).and_then(|v| v.as_int().ok()) {
                        tb_state.constraints = c;
                    }
                    tb_state.caret_position = tb_state.text.len() as i32;
                    context.text_boxes.insert(tf_id, tb_state);
                    return Some(Ok(None));
                }
                "getString" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    let s_id = heap.alloc_string(&tb.text);
                    return Some(Ok(Some(JavaValue::Object(Some(s_id)))));
                }
                "setString" => {
                    let s = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    tb.text = s;
                    tb.caret_position = tb.text.len() as i32;
                    return Some(Ok(None));
                }
                "size" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(tb.text.len() as i32))));
                }
                "getMaxSize" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(tb.max_size.max(256)))));
                }
                "setMaxSize" => {
                    let ms = args.first().and_then(|v| v.as_int().ok()).unwrap_or(256);
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    tb.max_size = ms;
                    return Some(Ok(Some(JavaValue::Int(ms))));
                }
                "getCaretPosition" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(tb.caret_position))));
                }
                "getConstraints" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    return Some(Ok(Some(JavaValue::Int(tb.constraints))));
                }
                "setConstraints" => {
                    let c = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    tb.constraints = c;
                    return Some(Ok(None));
                }
                "getLabel" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    let s_id = heap.alloc_string(&tb.title);
                    return Some(Ok(Some(JavaValue::Object(Some(s_id)))));
                }
                "setLabel" => {
                    let s = args
                        .first()
                        .and_then(|v| v.as_object().ok())
                        .flatten()
                        .and_then(|sid| heap.get_string_utf8(sid))
                        .unwrap_or_default();
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    tb.title = s;
                    return Some(Ok(None));
                }
                "getChars" => {
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    let utf16: Vec<u16> = tb.text.encode_utf16().collect();
                    let mut copied = 0i32;
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        if let Some(ObjectData::Array(ArrayData::Char(dst))) = heap.get_mut(arr_id) {
                            let n = dst.len().min(utf16.len());
                            dst[..n].copy_from_slice(&utf16[..n]);
                            copied = n as i32;
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(copied))));
                }
                "setChars" => {
                    if let Some(arr_id) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        let chars = match heap.get(arr_id) {
                            Some(ObjectData::Array(ArrayData::Char(v))) => v.clone(),
                            _ => Vec::new(),
                        };
                        let off = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                        let len = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(chars.len() as i32).max(0) as usize;
                        let start = off.min(chars.len());
                        let end = start.saturating_add(len).min(chars.len());
                        let text = String::from_utf16_lossy(&chars[start..end]);
                        let tb = context.text_boxes.entry(tf_id).or_default();
                        tb.text = text;
                        tb.caret_position = tb.text.len() as i32;
                    }
                    return Some(Ok(None));
                }
                "insert" => {
                    let ins = if let Some(sid) = args.first().and_then(|v| v.as_object().ok()).flatten() {
                        heap.get_string_utf8(sid).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let pos = args.last().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    let byte_idx = tb.text.char_indices().nth(pos).map(|(i, _)| i).unwrap_or(tb.text.len());
                    tb.text.insert_str(byte_idx, &ins);
                    tb.caret_position = tb.text.len() as i32;
                    return Some(Ok(None));
                }
                "delete" => {
                    let off = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let len = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0).max(0) as usize;
                    let tb = context.text_boxes.entry(tf_id).or_default();
                    let chars: Vec<char> = tb.text.chars().collect();
                    let start = off.min(chars.len());
                    let end = start.saturating_add(len).min(chars.len());
                    tb.text = chars[..start].iter().chain(chars[end..].iter()).collect();
                    tb.caret_position = tb.text.len() as i32;
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/Spacer"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Spacer")
        {
            let item_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" | "setMinimumSize" => {
                    let mw = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let mh = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    heap.set_field(item_id, "minWidth", JavaValue::Int(mw));
                    heap.set_field(item_id, "minHeight", JavaValue::Int(mh));
                    return Some(Ok(None));
                }
                "getPreferredWidth" | "getMinimumWidth" => {
                    let mw = heap.get_field(item_id, "minWidth").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(mw))));
                }
                "getPreferredHeight" | "getMinimumHeight" => {
                    let mh = heap.get_field(item_id, "minHeight").as_int().unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(mh))));
                }
                _ => {}
            }
        }

        if cls == "javax/microedition/lcdui/DateField"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/DateField")
        {
            let item_id = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(label) = args.first() {
                        heap.set_field(item_id, "label", *label);
                    }
                    if let Some(mode) = args.get(1) {
                        heap.set_field(item_id, "inputMode", *mode);
                    }
                    return Some(Ok(None));
                }
                "setDate" => {
                    if let Some(d) = args.first() {
                        heap.set_field(item_id, "date", *d);
                    }
                    context.screen_dirty = true;
                    return Some(Ok(None));
                }
                "getDate" => return Some(Ok(Some(heap.get_field(item_id, "date")))),
                "setInputMode" => {
                    if let Some(m) = args.first() {
                        heap.set_field(item_id, "inputMode", *m);
                    }
                    return Some(Ok(None));
                }
                "getInputMode" => {
                    let m = heap.get_field(item_id, "inputMode").as_int().unwrap_or(3);
                    return Some(Ok(Some(JavaValue::Int(m))));
                }
                _ => {}
            }
        }

        // javax/microedition/lcdui/StringItem & Item (placed AFTER all specific Item subclasses)
        if cls == "javax/microedition/lcdui/StringItem"
            || cls == "javax/microedition/lcdui/Item"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/StringItem")
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/Item")
        {
            let item_id = receiver.unwrap_or(ObjectId(0));
            let is_string_item = cls == "javax/microedition/lcdui/StringItem"
                || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/StringItem");
            match method_name {
                "<init>" => {
                    let label_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let text_opt = args.get(1).and_then(|v| v.as_object().ok()).flatten();
                    let mode = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);

                    let label_str = label_opt.and_then(|id| heap.get_string_utf8(id));
                    let text_str = text_opt.and_then(|id| heap.get_string_utf8(id));

                    heap.set_field(item_id, "label", JavaValue::Object(label_opt));
                    if is_string_item {
                        heap.set_field(item_id, "text", JavaValue::Object(text_opt));
                        heap.set_field(item_id, "appearanceMode", JavaValue::Int(mode));
                        context.string_items.insert(
                            item_id,
                            StringItemState {
                                label: label_str,
                                text: text_str,
                                appearance_mode: mode,
                                font: None,
                            },
                        );
                    }
                    return Some(Ok(None));
                }
                "getText" if is_string_item => {
                    let text_val = heap.get_field(item_id, "text");
                    return Some(Ok(Some(text_val)));
                }
                "setText" if is_string_item => {
                    let text_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let text_str = text_opt.and_then(|id| heap.get_string_utf8(id));
                    heap.set_field(item_id, "text", JavaValue::Object(text_opt));
                    if let Some(state) = context.string_items.get_mut(&item_id) {
                        state.text = text_str;
                    }
                    context.screen_dirty = true;
                    return Some(Ok(None));
                }
                "getLabel" => {
                    let label_val = heap.get_field(item_id, "label");
                    return Some(Ok(Some(label_val)));
                }
                "setLabel" => {
                    let label_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let label_str = label_opt.and_then(|id| heap.get_string_utf8(id));
                    heap.set_field(item_id, "label", JavaValue::Object(label_opt));
                    if let Some(state) = context.string_items.get_mut(&item_id) {
                        state.label = label_str;
                    }
                    context.screen_dirty = true;
                    return Some(Ok(None));
                }
                "getAppearanceMode" => {
                    let mode = context
                        .string_items
                        .get(&item_id)
                        .map(|s| s.appearance_mode)
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(mode))));
                }
                "setFont" => {
                    let font_opt = args.first().and_then(|v| v.as_object().ok()).flatten();
                    if let Some(state) = context.string_items.get_mut(&item_id) {
                        state.font = font_opt;
                    }
                    return Some(Ok(None));
                }
                "getFont" => {
                    let font_opt = context.string_items.get(&item_id).and_then(|s| s.font);
                    return Some(Ok(Some(JavaValue::Object(font_opt))));
                }
                "setPreferredSize" | "setLayout" | "addCommand" | "setItemCommandListener"
                | "setDefaultCommand" | "notifyStateChanged" => return Some(Ok(None)),
                "getLayout" => return Some(Ok(Some(JavaValue::Int(0)))),
                "getPreferredWidth" | "getMinimumWidth" => {
                    return Some(Ok(Some(JavaValue::Int(context.screen_width as i32))));
                }
                "getPreferredHeight" | "getMinimumHeight" => {
                    return Some(Ok(Some(JavaValue::Int(20))));
                }
                _ => {}
            }
        }

        // 20. Image
        if cls == "javax/microedition/lcdui/Image" {
            match method_name {
                "createImage" => {
                    if args.len() == 2 {
                        // createImage(width, height) -> mutable off-screen (clamp 0 dimensions to >= 1, reject negative)
                        let raw_w = args[0].as_int().unwrap_or(1);
                        let raw_h = args[1].as_int().unwrap_or(1);
                        if raw_w < 0 || raw_h < 0 {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                        }
                        let w = raw_w.max(1);
                        let h = raw_h.max(1);
                        let img = Image::new_mutable(w, h);
                        let id = heap.alloc_instance("javax/microedition/lcdui/Image");
                        context.images.insert(id, img);
                        return Some(Ok(Some(JavaValue::Object(Some(id)))));
                    } else if args.len() == 3 {
                        // createImage(byte[] data, int offset, int len) -> Non-strict PNG
                        let id = match args[0].as_object().ok().flatten() {
                            Some(id) => id,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Some(Err(format!(
                                    "EXC:java/lang/NullPointerException:{}",
                                    exc.0
                                )));
                            }
                        };
                        let offset_i = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                        let len_i = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);

                        let slice_res: Result<Option<Vec<u8>>, ()> =
                            if let Some(ObjectData::Array(ArrayData::Byte(b))) = heap.get(id) {
                                let end_opt = if offset_i < 0 || len_i < 0 {
                                    None
                                } else {
                                    (offset_i as usize).checked_add(len_i as usize)
                                };
                                match end_opt {
                                    Some(end) if end <= b.len() => {
                                        let offset = offset_i as usize;
                                        Ok(Some(b[offset..end].iter().map(|&x| x as u8).collect()))
                                    }
                                    _ => Err(()),
                                }
                            } else {
                                Ok(None)
                            };
                        let raw_slice = match slice_res {
                            Ok(opt) => opt,
                            Err(()) => {
                                let exc =
                                    heap.alloc_instance("java/lang/ArrayIndexOutOfBoundsException");
                                return Some(Err(format!(
                                    "EXC:java/lang/ArrayIndexOutOfBoundsException:{}",
                                    exc.0
                                )));
                            }
                        };
                        if let Some(raw_slice) = raw_slice {
                            if let Ok(img) = Image::from_bytes(&raw_slice) {
                                let img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
                                context.images.insert(img_id, img);
                                return Some(Ok(Some(JavaValue::Object(Some(img_id)))));
                            }
                        }
                        if context.strict_mode {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!(
                                "EXC:java/lang/IllegalArgumentException:{}",
                                exc.0
                            )));
                        }
                    } else if args.len() == 6 {
                        // createImage(Image image, int x, int y, int width, int height, int transform)
                        let src_id = match args[0].as_object().ok().flatten() {
                            Some(id) => id,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                            }
                        };
                        let sx = args[1].as_int().unwrap_or(0);
                        let sy = args[2].as_int().unwrap_or(0);
                        let sw = args[3].as_int().unwrap_or(1);
                        let sh = args[4].as_int().unwrap_or(1);
                        let transform = args[5].as_int().unwrap_or(0);
                        if sw <= 0 || sh <= 0 || !(0..=7).contains(&transform) {
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                        }
                        if let Some(src) = context.images.get(&src_id) {
                            if sx < 0
                                || sy < 0
                                || sx.checked_add(sw).is_none_or(|e| e > src.width)
                                || sy.checked_add(sh).is_none_or(|e| e > src.height)
                            {
                                let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                                return Some(Err(format!(
                                    "EXC:java/lang/IllegalArgumentException:{}",
                                    exc.0
                                )));
                            }
                            if sx == 0
                                && sy == 0
                                && sw == src.width
                                && sh == src.height
                                && transform == 0
                                && !src.is_mutable
                            {
                                return Some(Ok(Some(JavaValue::Object(Some(src_id)))));
                            }
                            if let Ok(img) = src.create_region(sx, sy, sw, sh, transform) {
                                let img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
                                context.images.insert(img_id, img);
                                return Some(Ok(Some(JavaValue::Object(Some(img_id)))));
                            }
                            let exc = heap.alloc_instance("java/lang/IllegalArgumentException");
                            return Some(Err(format!("EXC:java/lang/IllegalArgumentException:{}", exc.0)));
                        }
                    } else if args.len() == 1 {
                        // createImage(String name) or createImage(InputStream stream) or createImage(Image source)
                        let arg_id = match args[0].as_object().ok().flatten() {
                            Some(id) => id,
                            None => {
                                let exc = heap.alloc_instance("java/lang/NullPointerException");
                                return Some(Err(format!("EXC:java/lang/NullPointerException:{}", exc.0)));
                            }
                        };
                        if let Some(path) = heap.get_string_utf8(arg_id) {
                            if let Some(ref jar) = context.jar {
                                if let Some(bytes) = jar.get_entry(&path) {
                                    if let Ok(img) = Image::from_bytes(bytes) {
                                        let img_id =
                                            heap.alloc_instance("javax/microedition/lcdui/Image");
                                        context.images.insert(img_id, img);
                                        return Some(Ok(Some(JavaValue::Object(Some(img_id)))));
                                    }
                                }
                            }
                            let exc = heap.alloc_instance("java/io/IOException");
                            return Some(Err(format!("EXC:java/io/IOException:{}", exc.0)));
                        } else if let Some(src_img) = context.images.get(&arg_id).cloned() {
                            if !src_img.is_mutable {
                                return Some(Ok(Some(JavaValue::Object(Some(arg_id)))));
                            }
                            let mut copy_img = src_img;
                            copy_img.is_mutable = false;
                            let img_id = heap.alloc_instance("javax/microedition/lcdui/Image");
                            context.images.insert(img_id, copy_img);
                            return Some(Ok(Some(JavaValue::Object(Some(img_id)))));
                        } else {
                            // InputStream (or DataInputStream wrapping an inner InputStream): read remaining bytes
                            let mut stream_id = heap
                                .get_field(arg_id, "in")
                                .as_object()
                                .ok()
                                .flatten()
                                .unwrap_or(arg_id);
                            if let Some(bais_id) = Self::materialize_guest_input_stream(
                                stream_id,
                                heap,
                                class_loader,
                                scheduler,
                                context,
                                thread_idx,
                            ) {
                                stream_id = bais_id;
                            }
                            let buf_id = heap
                                .get_field(stream_id, "buf")
                                .as_object()
                                .ok()
                                .flatten();
                            let pos = heap
                                .get_field(stream_id, "pos")
                                .as_int()
                                .unwrap_or(0)
                                .max(0) as usize;
                            let count_opt = heap.get_field(stream_id, "count").as_int().ok();
                            if let Some(bid) = buf_id {
                                let raw_opt: Option<Vec<u8>> =
                                    if let Some(ObjectData::Array(ArrayData::Byte(b))) =
                                        heap.get(bid)
                                    {
                                        let end = count_opt
                                            .map(|c| (c.max(0) as usize).min(b.len()))
                                            .unwrap_or(b.len());
                                        let start = pos.min(end);
                                        Some(b[start..end].iter().map(|&x| x as u8).collect())
                                    } else {
                                        None
                                    };
                                if let Some(raw) = raw_opt {
                                    heap.set_field(
                                        stream_id,
                                        "pos",
                                        JavaValue::Int(
                                            pos.saturating_add(raw.len()).min(i32::MAX as usize)
                                                as i32,
                                        ),
                                    );
                                    if let Ok(img) = Image::from_bytes(&raw) {
                                        let img_id =
                                            heap.alloc_instance("javax/microedition/lcdui/Image");
                                        context.images.insert(img_id, img);
                                        return Some(Ok(Some(JavaValue::Object(Some(img_id)))));
                                    }
                                }
                            }
                            if context.strict_mode {
                                let exc = heap.alloc_instance("java/io/IOException");
                                return Some(Err(format!("EXC:java/io/IOException:{}", exc.0)));
                            }
                        }
                    }
                    // Fallback empty image
                    let img = Image::new_mutable(1, 1);
                    let id = heap.alloc_instance("javax/microedition/lcdui/Image");
                    context.images.insert(id, img);
                    return Some(Ok(Some(JavaValue::Object(Some(id)))));
                }
                "createRGBImage" => {
                    let rgb_arr_id = args[0].as_object().ok().flatten();
                    let w = args[1].as_int().unwrap_or(1);
                    let h = args[2].as_int().unwrap_or(1);
                    let process_alpha = args[3].as_int().unwrap_or(0) != 0;

                    let n = (w.max(0) as usize).saturating_mul(h.max(0) as usize);
                    let mut pixels = vec![0u32; n];
                    if let Some(aid) = rgb_arr_id {
                        if let Some(ObjectData::Array(ArrayData::Int(data))) = heap.get(aid) {
                            let len = n.min(data.len());
                            if process_alpha {
                                for (dst, &argb) in pixels[..len].iter_mut().zip(&data[..len]) {
                                    let p = argb as u32;
                                    *dst = (p & 0xFF00_FF00)
                                        | ((p & 0x00FF_0000) >> 16)
                                        | ((p & 0x0000_00FF) << 16);
                                }
                            } else {
                                for (dst, &argb) in pixels[..len].iter_mut().zip(&data[..len]) {
                                    let p = argb as u32;
                                    *dst = 0xFF00_0000
                                        | (p & 0x0000_FF00)
                                        | ((p & 0x00FF_0000) >> 16)
                                        | ((p & 0x0000_00FF) << 16);
                                }
                            }
                        }
                    }
                    let img = Image::new_immutable(w, h, pixels);
                    let id = heap.alloc_instance("javax/microedition/lcdui/Image");
                    context.images.insert(id, img);
                    return Some(Ok(Some(JavaValue::Object(Some(id)))));
                }
                "getGraphics" => {
                    let g_id = heap.alloc_instance("javax/microedition/lcdui/Graphics");
                    let target = receiver
                        .map(GraphicsTarget::Image)
                        .unwrap_or(GraphicsTarget::Display);
                    context.get_or_create_graphics(g_id, target);
                    return Some(Ok(Some(JavaValue::Object(Some(g_id)))));
                }
                "getWidth" => {
                    let w = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.width)
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(w))));
                }
                "getHeight" => {
                    let h = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.height)
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(h))));
                }
                "isMutable" => {
                    let m = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.is_mutable)
                        .unwrap_or(false);
                    return Some(Ok(Some(JavaValue::Int(if m { 1 } else { 0 }))));
                }
                "getRGB" => {
                    let rgb_arr_id = args[0].as_object().ok().flatten();
                    let offset = args[1].as_int().unwrap_or(0) as usize;
                    let scan = args[2].as_int().unwrap_or(0) as usize;
                    let x = args[3].as_int().unwrap_or(0);
                    let y = args[4].as_int().unwrap_or(0);
                    let w = args[5].as_int().unwrap_or(0);
                    let h = args[6].as_int().unwrap_or(0);

                    if let (Some(r_id), Some(aid)) = (receiver, rgb_arr_id) {
                        if let Some(img) = context.images.get(&r_id) {
                            if let Some(ObjectData::Array(ArrayData::Int(dst))) = heap.get_mut(aid)
                            {
                                img.get_rgb(dst, offset, scan, x, y, w, h);
                            }
                        }
                    }
                    return Some(Ok(None));
                }
                _ => {}
            }
        }

        // 21. Font
        if cls == "javax/microedition/lcdui/Font" {
            let get_font_spec = |r: Option<ObjectId>, h: &Heap| -> FontSpec {
                if let Some(fid) = r {
                    let face = h.get_field(fid, "face").as_int().unwrap_or(0);
                    let style = h.get_field(fid, "style").as_int().unwrap_or(0);
                    let size = h.get_field(fid, "size").as_int().unwrap_or(0);
                    FontSpec::new(face, style, size)
                } else {
                    FontSpec::default()
                }
            };

            match method_name {
                "getFont" => {
                    let face = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let style = args.get(1).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let size = args.get(2).and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let font_id = heap.alloc_instance("javax/microedition/lcdui/Font");
                    heap.set_field(font_id, "face", JavaValue::Int(face));
                    heap.set_field(font_id, "style", JavaValue::Int(style));
                    heap.set_field(font_id, "size", JavaValue::Int(size));
                    return Some(Ok(Some(JavaValue::Object(Some(font_id)))));
                }
                "getDefaultFont" => {
                    let font_id = heap.alloc_instance("javax/microedition/lcdui/Font");
                    heap.set_field(font_id, "face", JavaValue::Int(0));
                    heap.set_field(font_id, "style", JavaValue::Int(0));
                    heap.set_field(font_id, "size", JavaValue::Int(0));
                    return Some(Ok(Some(JavaValue::Object(Some(font_id)))));
                }
                "stringWidth" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = str_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let font = get_font_spec(receiver, heap);
                    return Some(Ok(Some(JavaValue::Int(font.string_width(&s)))));
                }
                "substringWidth" => {
                    let str_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let s = str_id
                        .and_then(|id| heap.get_string_utf8(id))
                        .unwrap_or_default();
                    let offset = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let len = args
                        .get(2)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let font = get_font_spec(receiver, heap);
                    let sub: String = s.chars().skip(offset).take(len).collect();
                    return Some(Ok(Some(JavaValue::Int(font.string_width(&sub)))));
                }
                "charsWidth" => {
                    let arr_id = args.first().and_then(|v| v.as_object().ok()).flatten();
                    let offset = args
                        .get(1)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let len = args
                        .get(2)
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let font = get_font_spec(receiver, heap);
                    if let Some(aid) = arr_id {
                        if let Some(ObjectData::Array(ArrayData::Char(c))) = heap.get(aid) {
                            let s: String = c
                                .iter()
                                .skip(offset)
                                .take(len)
                                .filter_map(|&ch| char::from_u32(ch as u32))
                                .collect();
                            return Some(Ok(Some(JavaValue::Int(font.string_width(&s)))));
                        }
                    }
                    return Some(Ok(Some(JavaValue::Int(0))));
                }
                "charWidth" => {
                    let code = args.first().and_then(|v| v.as_int().ok()).unwrap_or(32) as u32 & 0xFFFF;
                    let c = char::from_u32(code).unwrap_or('?');
                    let font = get_font_spec(receiver, heap);
                    return Some(Ok(Some(JavaValue::Int(font.char_width(c)))));
                }
                "getHeight" => {
                    let font = get_font_spec(receiver, heap);
                    return Some(Ok(Some(JavaValue::Int(font.get_height()))));
                }
                "getBaselinePosition" => {
                    let font = get_font_spec(receiver, heap);
                    return Some(Ok(Some(JavaValue::Int(font.get_baseline_position()))));
                }
                "getStyle" => {
                    let style = receiver.map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0)).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(style))));
                }
                "getSize" => {
                    let size = receiver.map(|fid| heap.get_field(fid, "size").as_int().unwrap_or(0)).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(size))));
                }
                "getFace" => {
                    let face = receiver.map(|fid| heap.get_field(fid, "face").as_int().unwrap_or(0)).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(face))));
                }
                "isPlain" => {
                    let style = receiver.map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0)).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(if style == 0 { 1 } else { 0 }))));
                }
                "isBold" => {
                    let style = receiver.map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0)).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(if style & 1 != 0 { 1 } else { 0 }))));
                }
                "isItalic" => {
                    let style = receiver.map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0)).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(if style & 2 != 0 { 1 } else { 0 }))));
                }
                "isUnderlined" => {
                    let style = receiver.map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0)).unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(if style & 4 != 0 { 1 } else { 0 }))));
                }
                _ => {}
            }
        }


        if cls == "javax/microedition/lcdui/CustomItem"
            || class_loader.is_instance_of(&cls, "javax/microedition/lcdui/CustomItem")
        {
            let r = receiver.unwrap_or(ObjectId(0));
            match method_name {
                "<init>" => {
                    if let Some(label) = args.first() {
                        heap.set_field(r, "label", *label);
                    }
                    return Some(Ok(None));
                }
                "getMinContentWidth" | "getPrefContentWidth" => {
                    return Some(Ok(Some(JavaValue::Int(context.screen_width.min(120) as i32))));
                }
                "getMinContentHeight" | "getPrefContentHeight" => {
                    return Some(Ok(Some(JavaValue::Int(24))));
                }
                "paint" | "repaint" | "invalidate" => {
                    context.repaint_requested = true;
                    return Some(Ok(None));
                }
                "getInteractionModes" => {
                    return Some(Ok(Some(JavaValue::Int(0x1F))));
                }
                "getGameAction" => {
                    let kc = args.first().and_then(|v| v.as_int().ok()).unwrap_or(0);
                    let action = match kc {
                        -1 | 50 => 1,
                        -2 | 56 => 6,
                        -3 | 52 => 2,
                        -4 | 54 => 5,
                        -5 | 53 => 8,
                        _ => 0,
                    };
                    return Some(Ok(Some(JavaValue::Int(action))));
                }
                _ => {}
            }
        }


        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_image_byte_array_and_stream_error_semantics() {
        let mut heap = Heap::new();
        let mut cl = ClassLoader::new();
        let mut sched = Scheduler::new(1000);
        let mut ctx = VmContext::new(64, 64, 44100);

        // 1. null byte[] -> NullPointerException with real ObjectId
        let err_null = NativeBridge::dispatch(
            "javax/microedition/lcdui/Image",
            "createImage",
            "([BII)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Object(None), JavaValue::Int(0), JavaValue::Int(0)],
            &mut heap,
            &mut cl,
            &mut sched,
            &mut ctx,
            0,
        )
        .unwrap_err();
        assert!(err_null.starts_with("EXC:java/lang/NullPointerException:"));
        assert!(err_null
            .rsplit(':')
            .next()
            .unwrap()
            .parse::<usize>()
            .is_ok());

        // 2. OOB & i32::MAX overflow -> ArrayIndexOutOfBoundsException with real ObjectId
        let arr = heap.alloc_array(ArrayData::Byte(vec![1, 2, 3, 4]));
        for &(off, len) in &[(-1, 2), (2, 3), (i32::MAX, 1)] {
            let err_oob = NativeBridge::dispatch(
                "javax/microedition/lcdui/Image",
                "createImage",
                "([BII)Ljavax/microedition/lcdui/Image;",
                None,
                &[
                    JavaValue::Object(Some(arr)),
                    JavaValue::Int(off),
                    JavaValue::Int(len),
                ],
                &mut heap,
                &mut cl,
                &mut sched,
                &mut ctx,
                0,
            )
            .unwrap_err();
            assert!(
                err_oob.starts_with("EXC:java/lang/ArrayIndexOutOfBoundsException:"),
                "unexpected err: {err_oob}"
            );
            assert!(
                err_oob.rsplit(':').next().unwrap().parse::<usize>().is_ok(),
                "AIOOBE must carry real numeric ObjectId, got: {err_oob}"
            );
        }

        // 3. Invalid image bytes: non-strict -> 1x1 fallback; strict -> IllegalArgumentException
        ctx.strict_mode = false;
        let legacy_img = NativeBridge::dispatch(
            "javax/microedition/lcdui/Image",
            "createImage",
            "([BII)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Object(Some(arr)), JavaValue::Int(0), JavaValue::Int(4)],
            &mut heap,
            &mut cl,
            &mut sched,
            &mut ctx,
            0,
        )
        .unwrap()
        .unwrap()
        .as_object()
        .unwrap()
        .unwrap();
        assert_eq!(ctx.images.get(&legacy_img).unwrap().width, 1);

        ctx.strict_mode = true;
        let strict_err = NativeBridge::dispatch(
            "javax/microedition/lcdui/Image",
            "createImage",
            "([BII)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Object(Some(arr)), JavaValue::Int(0), JavaValue::Int(4)],
            &mut heap,
            &mut cl,
            &mut sched,
            &mut ctx,
            0,
        )
        .unwrap_err();
        assert!(strict_err.starts_with("EXC:java/lang/IllegalArgumentException:"));

        // 4. Invalid InputStream bytes: non-strict -> 1x1 fallback; strict -> IOException
        let bais = heap.alloc_instance("java/io/ByteArrayInputStream");
        heap.set_field(bais, "buf", JavaValue::Object(Some(arr)));
        heap.set_field(bais, "pos", JavaValue::Int(0));
        heap.set_field(bais, "count", JavaValue::Int(4));

        ctx.strict_mode = false;
        let legacy_stream_img = NativeBridge::dispatch(
            "javax/microedition/lcdui/Image",
            "createImage",
            "(Ljava/io/InputStream;)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Object(Some(bais))],
            &mut heap,
            &mut cl,
            &mut sched,
            &mut ctx,
            0,
        )
        .unwrap()
        .unwrap()
        .as_object()
        .unwrap()
        .unwrap();
        assert_eq!(ctx.images.get(&legacy_stream_img).unwrap().width, 1);

        heap.set_field(bais, "pos", JavaValue::Int(0));
        ctx.strict_mode = true;
        let strict_io_err = NativeBridge::dispatch(
            "javax/microedition/lcdui/Image",
            "createImage",
            "(Ljava/io/InputStream;)Ljavax/microedition/lcdui/Image;",
            None,
            &[JavaValue::Object(Some(bais))],
            &mut heap,
            &mut cl,
            &mut sched,
            &mut ctx,
            0,
        )
        .unwrap_err();
        assert!(strict_io_err.starts_with("EXC:java/io/IOException:"));
    }
}
