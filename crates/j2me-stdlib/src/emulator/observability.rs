//! White-Box execution observer, UI/coverage snapshots, and runtime observability evaluation.

use super::J2meEmulator;
use j2me_core::heap::object::{ObjectData, ObjectId};
use j2me_core::threads::green_thread::ThreadState;

pub(super) struct WhiteBoxObserver<'a> {
    pub(super) tick: u64,
    pub(super) wb: &'a mut crate::bridge::whitebox::WhiteBoxState,
}

impl<'a> j2me_core::vm::interpreter::ExecutionObserver for WhiteBoxObserver<'a> {
    const ENABLED: bool = true;

    #[inline]
    fn on_edge(&mut self, method_id: u32, prev_pc: u32, cur_pc: u32) {
        self.wb.coverage.record_edge(method_id, prev_pc, cur_pc);
    }

    #[inline]
    fn on_exception(
        &mut self,
        caught: bool,
        exception_class: &str,
        message: Option<&str>,
        throw_location: &str,
        catch_location: Option<&str>,
    ) {
        self.wb
            .record_exception(crate::bridge::whitebox::ExceptionRecord {
                tick: self.tick,
                caught,
                exception_class: exception_class.to_string(),
                message: message.map(str::to_string),
                throw_location: throw_location.to_string(),
                catch_location: catch_location.map(str::to_string),
            });
    }
}

impl J2meEmulator {
    pub fn set_whitebox_enabled(&mut self, enabled: bool) {
        if enabled {
            if self.context.whitebox.is_none() {
                self.context.whitebox = Some(Box::new(crate::bridge::whitebox::WhiteBoxState::new()));
            }
        } else {
            self.context.whitebox = None;
        }
    }

    pub fn is_whitebox_enabled(&self) -> bool {
        self.context.whitebox.is_some()
    }

    pub fn coverage_edge_count(&self) -> usize {
        self.context
            .whitebox
            .as_ref()
            .map(|wb| wb.coverage.unique_edges())
            .unwrap_or(0)
    }

    pub fn coverage_hash(&self) -> u64 {
        self.context
            .whitebox
            .as_ref()
            .map(|wb| wb.coverage.coverage_hash())
            .unwrap_or(0)
    }

    pub fn coverage_bucket(&self) -> u64 {
        self.context
            .whitebox
            .as_ref()
            .map(|wb| wb.coverage.coverage_bucket())
            .unwrap_or(0)
    }

    pub fn coverage_native_count(&self) -> usize {
        self.context.apis_invoked.len()
    }

    pub fn reset_coverage(&mut self) {
        if let Some(wb) = self.context.whitebox.as_mut() {
            wb.coverage.reset();
        }
    }

    pub fn inspect_ui_snapshot(&self) -> crate::bridge::whitebox::UiSnapshot {
        use crate::bridge::whitebox::{CommandInfo, UiSnapshot};

        let Some(disp_id) = self.context.current_displayable else {
            return UiSnapshot {
                displayable_kind: "None".to_string(),
                ..UiSnapshot::default()
            };
        };

        let disp_class = match self.heap.get(disp_id) {
            Some(ObjectData::Instance(inst)) => Some(inst.class_name.clone()),
            _ => None,
        };

        let kind = if self.context.lists.contains_key(&disp_id) {
            "List"
        } else if self.context.forms.contains_key(&disp_id) {
            "Form"
        } else if self.context.text_boxes.contains_key(&disp_id) {
            "TextBox"
        } else if let Some(ref cls) = disp_class {
            if self
                .class_loader
                .is_instance_of(cls, "javax/microedition/lcdui/Alert")
            {
                "Alert"
            } else if self
                .class_loader
                .is_instance_of(cls, "com/nokia/mid/ui/FullCanvas")
            {
                "FullCanvas"
            } else if self
                .class_loader
                .is_instance_of(cls, "javax/microedition/lcdui/game/GameCanvas")
            {
                "GameCanvas"
            } else if self
                .class_loader
                .is_instance_of(cls, "javax/microedition/lcdui/Canvas")
            {
                "Canvas"
            } else {
                "Displayable"
            }
        } else {
            "Displayable"
        };

        let (soft1_id, soft2_id) = self.context.get_soft_commands(disp_id, &self.heap);
        let build_cmd = |cmd_id: ObjectId| -> CommandInfo {
            let label = self
                .heap
                .get_field(cmd_id, "label")
                .as_object()
                .ok()
                .flatten()
                .and_then(|sid| self.heap.get_string_utf8(sid))
                .unwrap_or_default();
            let long_label = self
                .heap
                .get_field(cmd_id, "longLabel")
                .as_object()
                .ok()
                .flatten()
                .and_then(|sid| self.heap.get_string_utf8(sid));
            let command_type = self.heap.get_field(cmd_id, "commandType").as_int().unwrap_or(1);
            let priority = self.heap.get_field(cmd_id, "priority").as_int().unwrap_or(1);
            let bound_softkey = if soft1_id == Some(cmd_id) {
                Some("SOFT1".to_string())
            } else if soft2_id == Some(cmd_id) {
                Some("SOFT2".to_string())
            } else {
                None
            };
            CommandInfo {
                object_id: cmd_id.0,
                label,
                long_label,
                command_type,
                command_type_name: CommandInfo::type_name_for(command_type).to_string(),
                priority,
                bound_softkey,
            }
        };

        let mut commands = Vec::new();
        let mut is_full_screen = kind == "FullCanvas";
        let mut has_command_listener = false;
        if let Some(dc) = self.context.displayable_commands.get(&disp_id) {
            is_full_screen = is_full_screen || dc.is_full_screen;
            has_command_listener = dc.listener.is_some();
            for &cid in &dc.commands {
                commands.push(build_cmd(cid));
            }
        }
        let soft1 = soft1_id.map(build_cmd);
        let soft2 = soft2_id.map(build_cmd);

        let mut title = self
            .heap
            .get_field(disp_id, "title")
            .as_object()
            .ok()
            .flatten()
            .and_then(|sid| self.heap.get_string_utf8(sid));
        let mut list_type = None;
        let mut list_items = Vec::new();
        let mut selected_index = None;
        let mut alert_text = None;
        let mut textbox_text = None;
        let mut form_items = Vec::new();

        if let Some(ls) = self.context.lists.get(&disp_id) {
            if title.is_none() && !ls.title.is_empty() {
                title = Some(ls.title.clone());
            }
            list_type = Some(ls.list_type);
            selected_index = Some(ls.selected_index);
            list_items = ls.elements.iter().map(|e| e.string_part.clone()).collect();
        }
        if let Some(tb) = self.context.text_boxes.get(&disp_id) {
            if title.is_none() && !tb.title.is_empty() {
                title = Some(tb.title.clone());
            }
            textbox_text = Some(tb.text.clone());
        }
        if let Some(fs) = self.context.forms.get(&disp_id) {
            if title.is_none() && !fs.title.is_empty() {
                title = Some(fs.title.clone());
            }
            for &item_id in &fs.items {
                if let Some(si) = self.context.string_items.get(&item_id) {
                    let lbl = si.label.as_deref().unwrap_or("");
                    let txt = si.text.as_deref().unwrap_or("");
                    form_items.push(format!("{}{}", lbl, txt));
                } else if let Some(tb) = self.context.text_boxes.get(&item_id) {
                    form_items.push(format!("{}: {}", tb.title, tb.text));
                }
            }
        }
        if kind == "Alert" {
            alert_text = self
                .heap
                .get_field(disp_id, "text")
                .as_object()
                .ok()
                .flatten()
                .and_then(|sid| self.heap.get_string_utf8(sid));
        }

        UiSnapshot {
            displayable_id: Some(disp_id.0),
            displayable_kind: kind.to_string(),
            displayable_class: disp_class,
            title,
            is_full_screen,
            has_command_listener,
            soft1,
            soft2,
            commands,
            list_type,
            list_items,
            selected_index,
            alert_text,
            textbox_text,
            form_items,
            command_menu_open: self.context.command_menu_open,
            command_menu_index: self.context.command_menu_index,
        }
    }

    pub fn whitebox_snapshot(&self) -> crate::bridge::whitebox::WhiteBoxSnapshot {
        use crate::bridge::whitebox::{ThreadSnapshot, WhiteBoxSnapshot};

        let threads = self
            .scheduler
            .threads
            .iter()
            .map(|t| {
                let top_frame = t.call_stack.last().map(|f| {
                    format!("{}.{}{} pc={}", f.class_name, f.method_name, f.descriptor, f.pc)
                });
                ThreadSnapshot {
                    id: t.id.0,
                    name: t.name.clone(),
                    state: format!("{:?}", t.state),
                    priority: t.priority,
                    instructions_executed: t.instructions_executed,
                    stack_depth: t.call_stack.len(),
                    top_frame,
                }
            })
            .collect();

        let ui = self.inspect_ui_snapshot();
        let heap_bytes = self.total_managed_bytes();

        if let Some(wb) = self.context.whitebox.as_ref() {
            WhiteBoxSnapshot {
                enabled: true,
                tick_count: self.context.tick_count,
                total_instructions: self.scheduler.total_instructions(),
                ui,
                frame_texts: wb.current_frame_texts().to_vec(),
                coverage_edges: wb.coverage.unique_edges(),
                coverage_hash: wb.coverage.coverage_hash(),
                unique_native_calls: self.context.apis_invoked.len(),
                unhandled_native_calls: self.context.unhandled_native_calls,
                recent_exceptions: wb.recent_exceptions.iter().cloned().collect(),
                recent_unhandled_apis: wb.recent_unhandled_apis(),
                threads,
                live_heap_objects: self.heap.live_objects(),
                heap_bytes,
            }
        } else {
            WhiteBoxSnapshot {
                enabled: false,
                tick_count: self.context.tick_count,
                total_instructions: self.scheduler.total_instructions(),
                ui,
                frame_texts: Vec::new(),
                coverage_edges: 0,
                coverage_hash: 0,
                unique_native_calls: self.context.apis_invoked.len(),
                unhandled_native_calls: self.context.unhandled_native_calls,
                recent_exceptions: Vec::new(),
                recent_unhandled_apis: Vec::new(),
                threads,
                live_heap_objects: self.heap.live_objects(),
                heap_bytes,
            }
        }
    }

    pub fn evaluate_observability(&self, wall_timeout: bool) -> crate::bridge::context::RuntimeObservabilityReport {
        self.evaluate_observability_for_scenario("AUTO", wall_timeout, true)
    }

    pub fn evaluate_observability_for_scenario(
        &self,
        scenario_type: &str,
        wall_timeout: bool,
        expected_checkpoints_met: bool,
    ) -> crate::bridge::context::RuntimeObservabilityReport {
        let midlet_initialized = self.midlet_obj.is_some() || self.context.current_displayable.is_some();
        let jar_parsed = self.context.jar.is_some() || !self.class_loader.classes.is_empty() || midlet_initialized;
        let has_live_thread = self.scheduler.threads.iter().any(|t| {
            matches!(t.state, ThreadState::Ready | ThreadState::Running | ThreadState::Sleeping { .. } | ThreadState::Waiting { .. })
        });
        let thread_running = (self.scheduler.threads.iter().any(|t| t.instructions_executed > 0)
            || self.scheduler.total_instructions() > 0)
            && has_live_thread;
        let thread_sleeping = self.scheduler.threads.iter().any(|t| matches!(t.state, ThreadState::Sleeping { .. }));
        let thread_terminated = self.scheduler.threads.iter().any(|t| matches!(t.state, ThreadState::Terminated));
        let framebuffer_published = self.context.fb_publishes_count > 0;
        let framebuffer_changed = self.context.framebuffer_changes_count > 0;
        let input_delivered = self.context.input_delivered_count > 0;
        let input_affected_game_state = self.context.input_affected_game_state;
        let audio_generated = self.context.audio.generated_samples > 0;

        // Accurate RMS criteria
        let rms_accessed = self.context.rms_accessed_ok;
        let rms_records_present = self.context.rms.stores.values().any(|s| !s.records.is_empty());
        let rms_round_trip_verified = self.context.rms_round_trip_verified;
        let rms_write_read_ok = (rms_accessed && rms_records_present) || rms_round_trip_verified;

        let host_crash = self.context.exception_telemetry.host_panics > 0;
        let fatal_guest_exception = self.context.exception_telemetry.fatal_guest_exception.is_some();
        let auto_heal_occurred = self.context.exception_telemetry.auto_healing_count > 0
            || !self.context.exception_telemetry.auto_healing_events.is_empty();
        let guest_exception = fatal_guest_exception
            || (self.context.exception_telemetry.last_uncaught.is_some() && !auto_heal_occurred);

        let active_threads = self.scheduler.active_thread_count();
        let deadlock_suspected = active_threads > 0 && self.scheduler.threads.iter().all(|t| {
            matches!(t.state, ThreadState::Blocked { .. } | ThreadState::Waiting { timeout_wake_ms: None, .. })
        });

        // Compute 9 orthogonal compatibility dimensions
        let load_success = jar_parsed && !host_crash;
        let lifecycle_success = load_success && midlet_initialized && !fatal_guest_exception;
        let has_visible_pixels = self.context.framebuffer.iter().any(|&p| (p & 0x00FFFFFF) != 0);
        let render_success = framebuffer_published && framebuffer_changed && has_visible_pixels;
        let input_delivery = input_delivered;
        let input_consumption = input_delivered && input_affected_game_state;
        let input_success = input_consumption;
        let gameplay_progress = input_consumption && expected_checkpoints_met && self.context.framebuffer_changes_count >= 1;
        let audio_success = audio_generated;
        let rms_success = rms_round_trip_verified || (rms_accessed && rms_records_present);
        let stability_success = has_live_thread && thread_running && !deadlock_suspected && !wall_timeout && !host_crash && !fatal_guest_exception;

        let sc_norm = scenario_type.to_ascii_uppercase();
        let compatibility_success = match sc_norm.as_str() {
            "INIT" => load_success && lifecycle_success && render_success && !auto_heal_occurred && !guest_exception,
            "INPUT_SMOKE" => load_success && lifecycle_success && render_success && input_consumption && !auto_heal_occurred && !guest_exception,
            "GAMEPLAY" => load_success && lifecycle_success && render_success && input_consumption && gameplay_progress && !auto_heal_occurred && !guest_exception,
            "LONGRUNNING" => load_success && lifecycle_success && render_success && stability_success && !auto_heal_occurred && !guest_exception,
            _ => {
                if input_delivered {
                    load_success && lifecycle_success && render_success && input_consumption && !auto_heal_occurred && !guest_exception
                } else {
                    load_success && lifecycle_success && render_success && !auto_heal_occurred && !guest_exception
                }
            }
        };

        let dimensions = crate::bridge::context::CompatibilityDimensionsReport {
            load_success,
            lifecycle_success,
            render_success,
            input_delivery,
            input_consumption,
            input_success,
            gameplay_progress,
            audio_success,
            rms_success,
            stability_success,
            compatibility_success,
        };

        let criteria = crate::bridge::context::RuntimeObservabilityCriteria {
            jar_parsed,
            midlet_initialized,
            thread_running,
            thread_sleeping,
            thread_terminated,
            framebuffer_published,
            framebuffer_changed,
            input_delivered,
            input_affected_game_state,
            audio_generated,
            rms_write_read_ok,
            rms_accessed,
            rms_records_present,
            rms_round_trip_verified,
            guest_exception,
            host_crash,
            auto_heal_occurred,
            wall_timeout,
            deadlock_suspected,
        };

        let mut blocker_summary = Vec::new();
        if host_crash {
            blocker_summary.push("Host crash / panic occurred during VM execution".to_string());
        }
        if fatal_guest_exception || guest_exception {
            if let Some(ref exc) = self.context.exception_telemetry.last_uncaught {
                blocker_summary.push(format!(
                    "Guest Java unhandled exception: {} in {}.{}{}:{}",
                    exc.exception_class, exc.class_name, exc.method_name, exc.descriptor, exc.pc
                ));
            } else {
                blocker_summary.push("Guest Java unhandled exception terminated thread".to_string());
            }
        }
        if auto_heal_occurred {
            blocker_summary.push(format!(
                "Auto-Healing intervened {} time(s) to suppress uncaught exceptions",
                self.context.exception_telemetry.auto_healing_count
            ));
        }
        if deadlock_suspected {
            blocker_summary.push("Suspected deadlock: all active threads are blocked or waiting indefinitely".to_string());
        }
        if wall_timeout {
            blocker_summary.push("Wall timeout reached".to_string());
        }

        // Scenario-aware verdict determination
        let verdict = if host_crash || fatal_guest_exception || deadlock_suspected {
            crate::bridge::context::TestVerdict::Fail
        } else if wall_timeout {
            crate::bridge::context::TestVerdict::Timeout
        } else if !load_success || !lifecycle_success {
            crate::bridge::context::TestVerdict::Fail
        } else if auto_heal_occurred || guest_exception {
            crate::bridge::context::TestVerdict::Degraded
        } else {
            match sc_norm.as_str() {
                "INIT" => {
                    if render_success {
                        crate::bridge::context::TestVerdict::Pass
                    } else if framebuffer_published || thread_running {
                        crate::bridge::context::TestVerdict::Partial
                    } else {
                        crate::bridge::context::TestVerdict::Fail
                    }
                }
                "INPUT_SMOKE" => {
                    if input_consumption && render_success {
                        crate::bridge::context::TestVerdict::Pass
                    } else if load_success && lifecycle_success {
                        crate::bridge::context::TestVerdict::Partial
                    } else {
                        crate::bridge::context::TestVerdict::Fail
                    }
                }
                "GAMEPLAY" => {
                    if input_success && gameplay_progress && render_success {
                        crate::bridge::context::TestVerdict::Pass
                    } else if load_success && lifecycle_success {
                        // Lifecycle passed, but gameplay reaction / checkpoints were NOT proven
                        crate::bridge::context::TestVerdict::Partial
                    } else {
                        crate::bridge::context::TestVerdict::Fail
                    }
                }
                "LONGRUNNING" => {
                    if stability_success && render_success && !deadlock_suspected {
                        crate::bridge::context::TestVerdict::Pass
                    } else if load_success && lifecycle_success {
                        crate::bridge::context::TestVerdict::Partial
                    } else {
                        crate::bridge::context::TestVerdict::Fail
                    }
                }
                _ => {
                    // AUTO mode:
                    if input_delivered && !input_affected_game_state {
                        // Crucial fix: input delivered without response must NEVER be PASS
                        crate::bridge::context::TestVerdict::Partial
                    } else if framebuffer_changed && thread_running && (!input_delivered || input_affected_game_state) {
                        crate::bridge::context::TestVerdict::Pass
                    } else if framebuffer_published || thread_running {
                        crate::bridge::context::TestVerdict::Partial
                    } else {
                        crate::bridge::context::TestVerdict::Fail
                    }
                }
            }
        };

        // Extract failure diagnostic metadata
        let active_displayable_class = self.context.current_displayable.and_then(|id| {
            if let Some(j2me_core::heap::object::ObjectData::Instance(inst)) = self.heap.get(id) {
                Some(inst.class_name.clone())
            } else {
                None
            }
        });

        let guest_call_stack = if let Some(ref exc) = self.context.exception_telemetry.last_uncaught {
            exc.stack_trace.clone()
        } else if let Some(main_t) = self
            .scheduler
            .threads
            .iter()
            .find(|t| t.name == "main" || t.name == crate::ui::UI_DISPATCHER_THREAD)
        {
            main_t.call_stack.iter().map(|f| format!("{}.{}{}:{}", f.class_name, f.method_name, f.descriptor, f.pc)).collect()
        } else {
            Vec::new()
        };

        let mut unhandled_natives: Vec<String> = self
            .context
            .unhandled_natives
            .iter()
            .cloned()
            .collect();
        unhandled_natives.sort();

        crate::bridge::context::RuntimeObservabilityReport {
            verdict,
            strict_mode: self.context.strict_mode,
            criteria,
            dimensions,
            instructions_executed: self.scheduler.total_instructions(),
            fb_publishes_count: self.context.fb_publishes_count,
            fb_changes_count: self.context.framebuffer_changes_count,
            input_events_count: self.context.input_delivered_count,
            swallowed_exceptions_count: self.context.exception_telemetry.critical_exceptions_caught as usize,
            unique_swallowed_classes: self.context.exception_telemetry.caught_exception_classes.clone(),
            auto_healing_events: self.context.exception_telemetry.auto_healing_events.clone(),
            last_uncaught_exception: self.context.exception_telemetry.last_uncaught.clone(),
            host_crash_error: None,
            blocker_summary,
            last_input_event: self.context.last_input_event.clone(),
            last_native_call: self.context.last_native_call.clone(),
            active_displayable_class,
            guest_call_stack,
            unhandled_native_calls: self.context.unhandled_native_calls,
            unhandled_natives,
            rms_errors_count: self.context.rms_errors_count,
        }
    }
}
