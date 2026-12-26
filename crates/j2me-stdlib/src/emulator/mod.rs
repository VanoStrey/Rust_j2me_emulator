mod display_audio;
mod gc;
mod input;
mod lifecycle;
mod observability;
mod rms_io;
mod savestate;
#[cfg(test)]
mod tests;
mod ui_render;

pub use savestate::{
    DeviceProfile, EmulatorSaveState, RewindBuffer, SavedFrame, SavedMediaSource, SavedPlayer,
    SavedThread,
};

use crate::bridge::context::VmContext;
use crate::bridge::native_bridge::NativeBridge;
use crate::input::KeyInput;
use crate::ui::UI_DISPATCHER_THREAD;
use j2me_core::heap::object::{Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::green_thread::ThreadState;
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;
use j2me_core::vm::frame::Frame;
use j2me_core::vm::interpreter::{
    Interpreter, NativeCallHandler, NativeDispatchResult, NoopObserver, StepResult,
};
use observability::WhiteBoxObserver;
use std::sync::Arc;

struct EmulatorNativeHandler<'a> {
    context: &'a mut VmContext,
    current_time_ms: u64,
    inline_calls: usize,
}

impl NativeCallHandler for EmulatorNativeHandler<'_> {
    const ENABLED: bool = true;

    #[inline]
    fn try_handle(
        &mut self,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
    ) -> NativeDispatchResult {
        let Some(res) = NativeBridge::dispatch_inline(
            class_name,
            method_name,
            descriptor,
            receiver,
            args,
            heap,
            class_loader,
            self.context,
            self.current_time_ms,
        ) else {
            return NativeDispatchResult::Fallback;
        };
        let Ok(ret_opt) = res else {
            return NativeDispatchResult::Fallback;
        };
        self.inline_calls += 1;
        self.context.native_calls_count += 1;
        if self.context.track_native_telemetry {
            thread_local! {
                static INLINE_KEY_BUF: std::cell::RefCell<String> = std::cell::RefCell::new(String::with_capacity(128));
            }
            let already_recorded = INLINE_KEY_BUF.with(|buf| {
                let mut b = buf.borrow_mut();
                b.clear();
                b.push_str(class_name);
                b.push('.');
                b.push_str(method_name);
                self.context.apis_invoked.contains(&**b)
            });
            if !already_recorded {
                let method_key = format!("{}.{}", class_name, method_name);
                self.context.apis_invoked.insert(method_key.clone());
                self.context.platform_apis_invoked.insert(method_key);
            }
            let mut entry = if self.context.recent_native_calls.len() >= 8 {
                self.context.recent_native_calls.pop_front().unwrap_or_default()
            } else {
                String::with_capacity(64)
            };
            entry.clear();
            entry.push_str(class_name);
            entry.push('.');
            entry.push_str(method_name);
            self.context.recent_native_calls.push_back(entry);
        }
        NativeDispatchResult::Continue(ret_opt)
    }
}

pub const DEFAULT_GC_BYTE_WATERMARK: usize = 4 * 1024 * 1024;

pub struct J2meEmulator {
    pub heap: Heap,
    pub class_loader: ClassLoader,
    pub scheduler: Scheduler,
    pub context: VmContext,
    pub midlet_obj: Option<ObjectId>,
    pub is_running: bool,
    /// Ordered host key queue. Only one handler green thread runs at a time so
    /// press/release ordering is preserved and events are never dropped.
    pub input: KeyInput,
    /// Last displayable the input queue was bound to; a change flushes it.
    last_displayable: Option<ObjectId>,
    pub gc_count: usize,
    pub next_gc_bytes: usize,
    pub next_gc_objects: usize,
    last_gc_check_allocs: u64,
    last_gc_check_native_peers: usize,
    last_periodic_gc_ms: u64,
    quiescent_wait_ms: f64,
    pub target_fps: u32,
    pub max_repaints_per_tick: u32,
    pub device_profile: DeviceProfile,
    pub rewind: RewindBuffer,
    audio_mix_buf: Vec<f32>,
    audio_player_buf: Vec<f32>,
}

#[derive(Clone, Copy)]
pub struct Timer {
    #[cfg(not(target_arch = "wasm32"))]
    start: std::time::Instant,
}

impl Timer {
    #[inline]
    pub fn start() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self {
                start: std::time::Instant::now(),
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self {}
        }
    }

    #[inline]
    pub fn elapsed_micros(&self) -> u64 {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.start.elapsed().as_micros() as u64
        }
        #[cfg(target_arch = "wasm32")]
        {
            0
        }
    }
}

impl J2meEmulator {
    pub fn new(width: u32, height: u32, sample_rate: u32) -> Self {
        let mut heap = Heap::new();
        let mut class_loader = ClassLoader::new();
        let out_id = heap.alloc_instance("java/io/PrintStream");
        class_loader.set_static(
            "java/lang/System",
            "out",
            "Ljava/io/PrintStream;",
            JavaValue::Object(Some(out_id)),
        );
        class_loader.set_static(
            "java/lang/System",
            "err",
            "Ljava/io/PrintStream;",
            JavaValue::Object(Some(out_id)),
        );
        // Standard CLDC 1.1 / MIDP 2.0 static singleton instances
        let bool_true = heap.alloc_instance("java/lang/Boolean");
        heap.set_field(bool_true, "value", JavaValue::Int(1));
        class_loader.set_static(
            "java/lang/Boolean",
            "TRUE",
            "Ljava/lang/Boolean;",
            JavaValue::Object(Some(bool_true)),
        );
        let bool_false = heap.alloc_instance("java/lang/Boolean");
        heap.set_field(bool_false, "value", JavaValue::Int(0));
        class_loader.set_static(
            "java/lang/Boolean",
            "FALSE",
            "Ljava/lang/Boolean;",
            JavaValue::Object(Some(bool_false)),
        );
        for name in ["INFO", "WARNING", "ERROR", "ALARM", "CONFIRMATION"] {
            let at_id = heap.alloc_instance("javax/microedition/lcdui/AlertType");
            class_loader.set_static(
                "javax/microedition/lcdui/AlertType",
                name,
                "Ljavax/microedition/lcdui/AlertType;",
                JavaValue::Object(Some(at_id)),
            );
        }
        let dismiss_cmd = heap.alloc_instance("javax/microedition/lcdui/Command");
        let dismiss_label = heap.alloc_string("OK");
        heap.set_field(dismiss_cmd, "label", JavaValue::Object(Some(dismiss_label)));
        heap.set_field(dismiss_cmd, "commandType", JavaValue::Int(4)); // Command.OK
        heap.set_field(dismiss_cmd, "priority", JavaValue::Int(0));
        class_loader.set_static(
            "javax/microedition/lcdui/Alert",
            "DISMISS_COMMAND",
            "Ljavax/microedition/lcdui/Command;",
            JavaValue::Object(Some(dismiss_cmd)),
        );
        Self::init_standard_statics(&mut class_loader);
        Self {
            heap,
            class_loader,
            scheduler: Scheduler::new(5000),
            context: VmContext::new(width, height, sample_rate),
            midlet_obj: None,
            is_running: false,
            input: KeyInput::new(),
            last_displayable: None,
            gc_count: 0,
            next_gc_bytes: DEFAULT_GC_BYTE_WATERMARK,
            next_gc_objects: 25_000,
            last_gc_check_allocs: 0,
            last_gc_check_native_peers: 0,
            last_periodic_gc_ms: 0,
            quiescent_wait_ms: 0.0,
            target_fps: 30,
            max_repaints_per_tick: 1,
            device_profile: DeviceProfile::default(),
            rewind: RewindBuffer::default(),
            audio_mix_buf: Vec::new(),
            audio_player_buf: Vec::new(),
        }
    }

    /// Event-driven sleep hint (in ms) until the next required VM wake-up:
    /// - `0` if any thread is `Ready`, UI events are queued, or audio players are `STATE_STARTED`;
    /// - `> 0` for the earliest sleeping thread or scheduled `TimerTask`;
    /// - `-1` if completely idle (waiting for external user input).
    pub fn next_wake_ms(&self) -> i32 {
        if !self.context.ui_queue.is_empty()
            || self
                .context
                .players
                .values()
                .any(|p| p.state == crate::media::manager::STATE_STARTED)
        {
            return 0;
        }
        let thread_wait = self.scheduler.next_wake_time_ms();
        let timer_wait = self
            .context
            .timers
            .next_fire_delay_ms(self.scheduler.current_time_ms);
        match (thread_wait, timer_wait) {
            (Some(a), Some(b)) => a.min(b).min(i32::MAX as u64) as i32,
            (Some(a), None) | (None, Some(a)) => a.min(i32::MAX as u64) as i32,
            (None, None) => -1,
        }
    }

    /// Advance emulator by delta_ms
    pub fn tick(&mut self, delta_ms: f64) -> bool {
        if !self.is_running || self.context.is_destroyed {
            self.is_running = false;
            return false;
        }
        self.context.tick_count = self.context.tick_count.saturating_add(1);

        let actual_delta = if delta_ms > 0.0 {
            delta_ms.min(1000.0)
        } else {
            1000.0 / (self.target_fps as f64)
        };

        let t_sched_start = Timer::start();
        self.scheduler.tick_time_rational(actual_delta);
        self.context.scheduler_time_us += t_sched_start.elapsed_micros();

        self.context.repaints_this_tick = 0;
        self.context.fb_published_this_tick = false;
        let fb_publishes_at_tick_start = self.context.fb_publishes_count;
        self.context.tick_budget_exhausted = false;
        self.context.time_polls_this_tick = 0;
        self.context.call_serially_executed_this_tick.clear();
        let mut tick_had_activity = false;
        let mut quiescent_accounted_this_tick = false;
        if !self.context.deferred_call_serially.is_empty() {
            self.quiescent_wait_ms = 0.0;
            tick_had_activity = true;
            let deferred = std::mem::take(&mut self.context.deferred_call_serially);
            for r_id in deferred {
                self.context.ui_queue.post_call_serially(r_id);
            }
        }

        // Drain pending input before executing VM instruction slice and render
        if self.last_displayable != self.context.current_displayable {
            if self.context.current_displayable.is_some() {
                self.context.framebuffer.fill(0xFF00_0000);
            }
            if self.last_displayable.is_some() {
                self.input.canvas_changed();
                if let Some(wb) = self.context.whitebox.as_mut() {
                    if wb.staging_frame_texts.is_empty() {
                        wb.clear_frame_texts();
                    }
                }
            }
            self.last_displayable = self.context.current_displayable;
        }
        let ui_delivered_before = self.context.ui_queue.delivered;
        self.input.advance(self.scheduler.current_time_ms);
        self.dispatch_ui();
        if self.context.ui_queue.delivered != ui_delivered_before
            || !self.context.ui_queue.is_empty()
        {
            self.quiescent_wait_ms = 0.0;
            tick_had_activity = true;
        }

        // Reset per-frame yield count for all active threads
        for t in &mut self.scheduler.threads {
            t.yield_count_in_frame = 0;
        }

        let mut total_executed = 0;

        loop {
            let max_frame_instructions =
                if self.context.repaints_this_tick == 0 && self.context.paint_calls_count <= 2 {
                    1_200_000
                } else if self.context.tick_count <= 20 {
                    500_000
                } else if self.context.repaints_this_tick > 0 {
                    220_000
                } else {
                    320_000
                };
            if total_executed >= max_frame_instructions {
                break;
            }
            let t_sched = Timer::start();
            let ready_idx = match self.scheduler.next_ready_thread_index() {
                Some(idx) => {
                    self.quiescent_wait_ms = 0.0;
                    tick_had_activity = true;
                    idx
                }
                None => {
                    if !self.context.ui_queue.is_empty() {
                        self.quiescent_wait_ms = 0.0;
                        tick_had_activity = true;
                        self.dispatch_ui();
                        if let Some(idx) = self.scheduler.next_ready_thread_index() {
                            idx
                        } else {
                            break;
                        }
                    } else if self.scheduler.has_untimed_waiting_without_active_work()
                        && self.context.ui_queue.is_empty()
                        && !self.context.timers.has_active()
                    {
                        if !tick_had_activity && !quiescent_accounted_this_tick {
                            self.quiescent_wait_ms += actual_delta;
                            quiescent_accounted_this_tick = true;
                        }
                        if self.quiescent_wait_ms >= 2000.0 {
                            self.quiescent_wait_ms = 0.0;
                            if self.scheduler.break_deadlocks() {
                                if let Some(idx) = self.scheduler.next_ready_thread_index() {
                                    tick_had_activity = true;
                                    idx
                                } else {
                                    break;
                                }
                            } else {
                                break;
                            }
                        } else {
                            break;
                        }
                    } else {
                        self.quiescent_wait_ms = 0.0;
                        break;
                    }
                }
            };
            self.context.scheduler_time_us += t_sched.elapsed_micros();

            let t_vm = Timer::start();
            let prev_inst = self.scheduler.threads[ready_idx].instructions_executed;
            let current_time_ms = self.scheduler.current_time_ms;
            let mut wb_owned = self.context.whitebox.take();
            let tick_count = self.context.tick_count;
            let mut native_handler = EmulatorNativeHandler {
                context: &mut self.context,
                current_time_ms,
                inline_calls: 0,
            };
            let slice_quantum = if self.scheduler.active_thread_count() <= 1 {
                25_000
            } else {
                5_000
            };
            let step_result = if let Some(ref mut wb_inner) = wb_owned {
                let mut obs = WhiteBoxObserver {
                    tick: tick_count,
                    wb: wb_inner,
                };
                Interpreter::step_slice_with_native(
                    &mut self.scheduler.threads[ready_idx],
                    &mut self.class_loader,
                    &mut self.heap,
                    slice_quantum,
                    &mut obs,
                    &mut native_handler,
                )
            } else {
                let mut noop = NoopObserver;
                Interpreter::step_slice_with_native(
                    &mut self.scheduler.threads[ready_idx],
                    &mut self.class_loader,
                    &mut self.heap,
                    slice_quantum,
                    &mut noop,
                    &mut native_handler,
                )
            };
            let inline_calls = native_handler.inline_calls;
            self.context.whitebox = wb_owned;
            let executed = (self.scheduler.threads[ready_idx]
                .instructions_executed
                .saturating_sub(prev_inst)) as usize;
            total_executed += executed.max(1) + inline_calls.saturating_mul(4);
            let vm_elapsed = t_vm.elapsed_micros();
            #[cfg(target_arch = "wasm32")]
            let vm_elapsed = vm_elapsed.max((executed as u64).div_ceil(16));
            self.context.vm_time_us += vm_elapsed;

            let tid = self.scheduler.threads[ready_idx].id;
            while let Some(m) = self.scheduler.threads[ready_idx]
                .pending_monitor_releases
                .pop()
            {
                self.scheduler.release_monitor(tid, m);
            }

            match step_result {
                StepResult::Continue | StepResult::QuantumYield => {}
                StepResult::Sleep(ms) => {
                    self.scheduler.threads[ready_idx].state = ThreadState::Sleeping {
                        wake_time_ms: self.scheduler.current_time_ms + ms,
                    };
                    if ms <= 15 && self.context.repaints_this_tick >= self.max_repaints_per_tick {
                        self.context.tick_budget_exhausted = true;
                    }
                }
                StepResult::Yield => {
                    self.scheduler.threads[ready_idx].state = ThreadState::Ready;
                    if self.context.repaints_this_tick >= self.max_repaints_per_tick {
                        self.context.tick_budget_exhausted = true;
                    }
                }
                StepResult::Wait(monitor) => {
                    self.scheduler.threads[ready_idx].state = ThreadState::Waiting {
                        monitor,
                        timeout_wake_ms: None,
                        saved_recursion: 1,
                    };
                }
                StepResult::MonitorEnter(monitor) => {
                    let tid = self.scheduler.threads[ready_idx].id;
                    if !self.scheduler.try_acquire_monitor(tid, monitor) {
                        self.scheduler.block_on_monitor(tid, monitor, 1);
                    }
                }
                StepResult::MonitorExit(monitor) => {
                    let tid = self.scheduler.threads[ready_idx].id;
                    if !self.scheduler.release_monitor(tid, monitor) {
                        let owned_by_other = self
                            .scheduler
                            .monitors
                            .get(&monitor)
                            .and_then(|m| m.owner)
                            .map(|o| o != tid)
                            .unwrap_or(false);
                        if owned_by_other {
                            if std::env::var_os("J2ME_DEBUG_THREADS").is_some() {
                                eprintln!("[EXC] IllegalMonitorStateException on monitorexit! tid={:?} m={:?} owner={:?}", tid, monitor, self.scheduler.get_monitor_owner(monitor));
                            }
                            let exc = self
                                .heap
                                .alloc_instance("java/lang/IllegalMonitorStateException");
                            let athrow_res = if let Some(wb) = self.context.whitebox.as_mut() {
                                let mut obs = WhiteBoxObserver {
                                    tick: self.context.tick_count,
                                    wb,
                                };
                                Interpreter::handle_athrow_observed(
                                    &mut self.scheduler.threads[ready_idx],
                                    &mut self.heap,
                                    &mut self.class_loader,
                                    exc,
                                    &mut obs,
                                )
                            } else {
                                Interpreter::handle_athrow(
                                    &mut self.scheduler.threads[ready_idx],
                                    &mut self.heap,
                                    &mut self.class_loader,
                                    exc,
                                )
                            };
                            if let StepResult::UnhandledException(eid) = athrow_res {
                                self.record_uncaught_exception(ready_idx, eid);
                            }
                        }
                    }
                }
                StepResult::ThreadFinished => {
                    let java_th_obj = self.scheduler.threads[ready_idx].java_thread_obj;
                    let is_ui_dispatcher = self.scheduler.threads[ready_idx].name == UI_DISPATCHER_THREAD;
                    self.scheduler.threads[ready_idx].state = ThreadState::Terminated;
                    if let Some(target_obj) = java_th_obj {
                        self.scheduler.wake_threads_waiting_for(target_obj);
                    }
                    self.drain_thread_exception_telemetry();
                    self.scheduler.clean_terminated();
                    if is_ui_dispatcher && !self.context.ui_queue.is_empty() {
                        self.dispatch_ui();
                    }
                }
                StepResult::NativeCall(call) => {
                    let j2me_core::vm::interpreter::NativeCallData {
                        class_name,
                        method_name,
                        descriptor,
                        receiver,
                        args,
                    } = *call;
                    total_executed += if class_name == "java/lang/Thread" && method_name == "start" {
                        100
                    } else {
                        5
                    };
                    if self.context.track_native_telemetry {
                        thread_local! {
                            static METHOD_KEY_BUF: std::cell::RefCell<String> = std::cell::RefCell::new(String::with_capacity(128));
                        }
                        let already_recorded = METHOD_KEY_BUF.with(|buf| {
                            let mut b = buf.borrow_mut();
                            b.clear();
                            b.push_str(&class_name);
                            b.push('.');
                            b.push_str(&method_name);
                            self.context.apis_invoked.contains(&**b)
                        });
                        if !already_recorded {
                            let method_key = format!("{}.{}", class_name, method_name);
                            self.context.apis_invoked.insert(method_key.clone());
                            self.context.platform_apis_invoked.insert(method_key);
                        }
                    }
                    let res = NativeBridge::dispatch(
                        &class_name,
                        &method_name,
                        &descriptor,
                        receiver,
                        &args,
                        &mut self.heap,
                        &mut self.class_loader,
                        &mut self.scheduler,
                        &mut self.context,
                        ready_idx,
                    );
                    self.context.native_calls_count += 1;
                    if self.context.track_native_telemetry || res.is_err() {
                        let mut rec = if self.context.recent_native_calls.len() >= 8 {
                            self.context.recent_native_calls.pop_front().unwrap_or_default()
                        } else {
                            String::with_capacity(64)
                        };
                        rec.clear();
                        rec.push_str(&class_name);
                        rec.push('.');
                        rec.push_str(&method_name);
                        if res.is_err() {
                            rec.push_str(&descriptor);
                            rec.push_str(" -> Err");
                        }
                        self.context.recent_native_calls.push_back(rec);
                    }

                    if self.context.is_destroyed {
                        self.is_running = false;
                        break;
                    }
                    let is_void = descriptor.ends_with(")V");
                    match res {
                        Ok(Some(return_val)) => {
                            if !is_void {
                                if let Some(top_frame) =
                                    self.scheduler.threads[ready_idx].current_frame_mut()
                                {
                                    top_frame.push(return_val);
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(e) => {
                            if e.starts_with("EXC:") {
                                let parts: Vec<&str> = e.split(':').collect();
                                if parts.len() >= 2 {
                                    let exc_cls = parts[1].trim();
                                    let exc_id = if parts.len() >= 3 {
                                        if let Ok(raw_id) = parts[2].trim().parse::<u32>() {
                                            j2me_core::heap::object::ObjectId(raw_id)
                                        } else {
                                            let inst = self.heap.alloc_instance(exc_cls);
                                            let msg_sid = self.heap.alloc_string(parts[2].trim());
                                            self.heap.set_field(
                                                inst,
                                                "detailMessage",
                                                JavaValue::Object(Some(msg_sid)),
                                            );
                                            inst
                                        }
                                    } else {
                                        self.heap.alloc_instance(exc_cls)
                                    };
                                    let athrow_res = if let Some(wb) = self.context.whitebox.as_mut() {
                                        let mut obs = WhiteBoxObserver {
                                            tick: self.context.tick_count,
                                            wb,
                                        };
                                        Interpreter::handle_athrow_observed(
                                            &mut self.scheduler.threads[ready_idx],
                                            &mut self.heap,
                                            &mut self.class_loader,
                                            exc_id,
                                            &mut obs,
                                        )
                                    } else {
                                        Interpreter::handle_athrow(
                                            &mut self.scheduler.threads[ready_idx],
                                            &mut self.heap,
                                            &mut self.class_loader,
                                            exc_id,
                                        )
                                    };
                                    if let StepResult::UnhandledException(eid) = athrow_res {
                                        self.record_uncaught_exception(ready_idx, eid);
                                    }
                                    continue;
                                }
                            }
                            self.context.exception_telemetry.native_errors += 1;
                            self.context.unhandled_native_calls += 1;
                            if let Some(wb) = self.context.whitebox.as_mut() {
                                wb.record_unhandled_api(
                                    self.context.tick_count,
                                    format!("{}.{}{}", class_name, method_name, descriptor),
                                );
                            }
                            eprintln!(
                                "[NATIVE ERROR] {}.{}{} : {}",
                                class_name, method_name, descriptor, e
                            );
                            let ret_desc = if let Some(idx) = descriptor.rfind(')') {
                                &descriptor[idx + 1..]
                            } else {
                                &descriptor[..]
                            };
                            if ret_desc != "V" {
                                if let Some(top_frame) =
                                    self.scheduler.threads[ready_idx].current_frame_mut()
                                {
                                    let fallback_val = if method_name == "read" && ret_desc == "I" {
                                        JavaValue::Int(-1)
                                    } else {
                                        JavaValue::default_for_descriptor(ret_desc)
                                    };
                                    top_frame.push(fallback_val);
                                }
                            }
                        }
                    }
                }
                StepResult::UnhandledException(exc_id) => {
                    self.record_uncaught_exception(ready_idx, exc_id);
                }
                StepResult::Error(err) => {
                    let th = &self.scheduler.threads[ready_idx];
                    let th_name = th.name.clone();
                    let stack_trace: Vec<String> = th
                        .call_stack
                        .iter()
                        .rev()
                        .map(|f| format!("{}.{}{} (pc={})", f.class_name, f.method_name, f.descriptor, f.pc))
                        .collect();
                    let (cls_name, m_name, desc, err_pc, frame_info) = th
                        .current_frame()
                        .map(|f| {
                            let inst_info = f
                                .instructions
                                .get(f.pc.saturating_sub(1))
                                .map(|i| format!("{:?}", i))
                                .unwrap_or_else(|| "unknown".to_string());
                            (
                                f.class_name.clone(),
                                f.method_name.clone(),
                                f.descriptor.clone(),
                                f.pc,
                                format!(
                                    "{}.{}{} at pc {} (prev instr: {:?})",
                                    f.class_name, f.method_name, f.descriptor, f.pc, inst_info
                                ),
                            )
                        })
                        .unwrap_or_else(|| (String::new(), String::new(), String::new(), 0, String::new()));
                    let full_err = format!("{} in {}", err, frame_info);
                    eprintln!(
                        "[VM ERROR] Thread '{}' execution error: {}",
                        th_name, full_err
                    );
                    let rec = crate::bridge::context::GuestExceptionRecord {
                        exception_class: "VMExecutionError".to_string(),
                        message: Some(full_err.clone()),
                        thread_name: th_name.clone(),
                        class_name: cls_name.clone(),
                        method_name: m_name.clone(),
                        descriptor: desc.clone(),
                        pc: err_pc,
                        caught: false,
                        stack_trace,
                    };
                    self.context.exception_telemetry.vm_errors_count += 1;
                    self.context.exception_telemetry.last_vm_error = Some(full_err);
                    self.context.exception_telemetry.last_uncaught = Some(rec.clone());
                    self.context
                        .exception_telemetry
                        .uncaught_exception_threads
                        .push(th_name);
                    if self.context.exception_telemetry.fatal_guest_exception.is_none() {
                        self.context.exception_telemetry.fatal_guest_exception = Some(rec);
                    }
                    if let Some(wb) = self.context.whitebox.as_mut() {
                        wb.record_exception(crate::bridge::whitebox::ExceptionRecord {
                            tick: self.context.tick_count,
                            caught: false,
                            exception_class: "VMExecutionError".to_string(),
                            message: Some(err),
                            throw_location: frame_info,
                            catch_location: None,
                        });
                    }
                    self.scheduler.threads[ready_idx].state = ThreadState::Terminated;
                }
            }

            if self.context.tick_budget_exhausted {
                self.context.tick_budget_exhausted = false;
                break;
            }
        }

        if !self.context.deferred_call_serially.is_empty() && !self.context.is_destroyed {
            let deferred = std::mem::take(&mut self.context.deferred_call_serially);
            for r_id in deferred {
                self.context.ui_queue.post_call_serially(r_id);
            }
        }

        self.drain_thread_exception_telemetry();

        self.scheduler.clean_terminated();

        let new_thrown = self.scheduler.total_exceptions_thrown();
        let new_caught = self.scheduler.total_exceptions_caught();
        let new_healings = self.scheduler.total_auto_healings();
        self.context.exception_telemetry.guest_exceptions_thrown = new_thrown;
        if new_caught != self.context.exception_telemetry.guest_exceptions_caught {
            self.context.exception_telemetry.guest_exceptions_caught = new_caught;
            self.context.exception_telemetry.caught_exception_classes =
                self.scheduler.unique_caught_exception_classes();
        }
        self.context.exception_telemetry.critical_exceptions_caught =
            self.scheduler.total_critical_exceptions_caught();
        self.context.exception_telemetry.guest_exceptions_uncaught =
            self.scheduler.total_exceptions_uncaught();
        if new_healings != self.context.exception_telemetry.auto_healing_count {
            self.context.exception_telemetry.auto_healing_count = new_healings;
            self.context.exception_telemetry.last_auto_healing_signature =
                self.scheduler.last_auto_healing_signature();
        }
        self.context.exceptions_count = new_thrown;

        // Advance timers and schedule tasks
        let ready_timer_tasks = self.context.timers.advance(self.scheduler.current_time_ms);
        if !ready_timer_tasks.is_empty() {
            self.quiescent_wait_ms = 0.0;
        }
        for task_id in ready_timer_tasks {
            if let Some(ObjectData::Instance(inst)) = self.heap.get(task_id) {
                let task_cls = inst.class_name.clone();
                let th_name = format!("{}-TimerTask", task_cls);
                // In Java, Timer tasks run sequentially on the timer's background thread.
                // Do not spawn duplicate concurrent threads for an already-running timer task.
                if self.scheduler.threads.iter().any(|t| t.name == th_name && t.is_alive()) {
                    continue;
                }
                if let Some(run_m) = self.class_loader.find_method(&task_cls, "run", "()V") {
                    let mut task_frame = Frame::new(
                        task_cls.clone(),
                        "run".to_string(),
                        "()V".to_string(),
                        Arc::clone(&run_m.instructions),
                        run_m.max_locals,
                        run_m.max_stack,
                        run_m.exception_table.clone(),
                        Arc::clone(&run_m.pc_map),
                    )
                    .with_method_id(run_m.method_id);
                    if run_m.is_synchronized() {
                        task_frame.sync_monitor = Some(task_id);
                    }
                    task_frame.set_local(0, JavaValue::Object(Some(task_id)));
                    self.scheduler.spawn(
                        &th_name,
                        task_frame,
                        None,
                    );
                }
            }
        }

        // Input & UI event loop
        if self.last_displayable != self.context.current_displayable {
            if self.last_displayable.is_some() {
                self.input.canvas_changed();
            }
            self.last_displayable = self.context.current_displayable;
        }
        let ui_delivered_before_2 = self.context.ui_queue.delivered;
        self.input.advance(self.scheduler.current_time_ms);
        self.dispatch_ui();
        if self.context.ui_queue.delivered != ui_delivered_before_2
            || !self.context.ui_queue.is_empty()
        {
            self.quiescent_wait_ms = 0.0;
        }

        if std::env::var_os("J2ME_DEBUG_STATE").is_some() {
            let states: Vec<String> = self
                .scheduler
                .threads
                .iter()
                .map(|t| {
                    format!(
                        "{}={:?}@{}.{}@{}",
                        t.name,
                        t.state,
                        t.call_stack.last().map(|f| f.class_name.as_str()).unwrap_or(""),
                        t.call_stack.last().map(|f| f.method_name.as_str()).unwrap_or(""),
                        t.call_stack.last().map(|f| f.pc).unwrap_or(0)
                    )
                })
                .collect();
            eprintln!("[STATE] t={} {:?}", self.scheduler.current_time_ms, states);
        }

        // Mark-and-Sweep Garbage Collection (periodic, adaptive object count, or adaptive byte watermark)
        let native_peers =
            self.context.images.len() + self.context.game_canvas_buffers.len();
        let should_check_bytes = self.context.tick_count.is_multiple_of(16)
            || self
                .heap
                .total_allocations
                .saturating_sub(self.last_gc_check_allocs)
                >= 256
            || native_peers != self.last_gc_check_native_peers;
        let bytes_exceeded = if should_check_bytes {
            self.last_gc_check_allocs = self.heap.total_allocations;
            self.last_gc_check_native_peers = native_peers;
            self.total_managed_bytes() >= self.next_gc_bytes
        } else {
            false
        };
        let periodic_gc_due = self
            .scheduler
            .current_time_ms
            .saturating_sub(self.last_periodic_gc_ms)
            >= 4000;
        if (periodic_gc_due && self.heap.live_objects() > 2000)
            || self.heap.live_objects() > self.next_gc_objects
            || bytes_exceeded
        {
            self.force_gc();
            self.last_gc_check_allocs = self.heap.total_allocations;
            self.last_gc_check_native_peers =
                self.context.images.len() + self.context.game_canvas_buffers.len();
        }

        // Render audio from active MMAPI players (e.g. ~735 samples per 60fps frame @ 44100 Hz)
        self.render_audio_frame(actual_delta);

        let t_rast = Timer::start();
        if let Some(disp_id) = self.context.current_displayable {
            let is_alert = self
                .heap
                .get(disp_id)
                .and_then(|o| match o {
                    ObjectData::Instance(i) => Some(
                        i.class_name == "javax/microedition/lcdui/Alert"
                            || self
                                .class_loader
                                .is_instance_of(&i.class_name, "javax/microedition/lcdui/Alert"),
                    ),
                    _ => None,
                })
                .unwrap_or(false);
            if is_alert {
                self.render_alert(disp_id);
            } else if self.context.lists.contains_key(&disp_id) {
                self.render_list(disp_id);
            } else if self.context.text_boxes.contains_key(&disp_id) {
                self.render_text_box(disp_id);
            } else if self.context.forms.contains_key(&disp_id) {
                self.render_form(disp_id);
            }
        }
        // Suppress publishing half-drawn frames if a thread is currently mid-paint()
        let mid_paint = self.scheduler.threads.iter().any(|t| {
            t.is_alive() && t.call_stack.iter().any(|f| f.method_name == "paint")
        });
        if mid_paint {
            return false;
        }

        if self.context.screen_dirty {
            self.maybe_autofit_viewport();
        }
        self.render_softkey_bar();
        self.context.rasterizer_time_us += t_rast.elapsed_micros();

        if self.context.screen_dirty {
            let tick_count = self.context.tick_count;
            if let Some(wb) = self.context.whitebox.as_mut() {
                wb.commit_frame_texts();
                wb.commit_frame_canvas_events(tick_count);
            }
            if !self.context.fb_published_this_tick
                && self.context.fb_publishes_count == fb_publishes_at_tick_start
            {
                self.context.fb_publishes_count += 1;
                self.context.fb_published_this_tick = true;
            }
            let new_hash = crate::bridge::context::hash_framebuffer(&self.context.framebuffer);
            if new_hash != self.context.last_framebuffer_hash {
                self.context.last_framebuffer_hash = new_hash;
                self.context.framebuffer_changes_count += 1;
            }
        }
        let was_dirty = self.context.screen_dirty;
        self.context.screen_dirty = false;
        self.maybe_capture_rewind_keyframe();
        was_dirty
    }

    /// Drains per-thread exception & auto-healing telemetry into `context.exception_telemetry`
    /// before terminated threads are removed by `scheduler.clean_terminated()`.
    fn drain_thread_exception_telemetry(&mut self) {
        for thread in &mut self.scheduler.threads {
            if let Some(ref ev) = thread.last_exception_event {
                if !ev.caught && self.context.exception_telemetry.last_uncaught.is_none() {
                    self.context.exception_telemetry.last_uncaught =
                        Some(crate::bridge::context::GuestExceptionRecord {
                            exception_class: ev.exception_class.clone(),
                            message: ev.message.clone(),
                            thread_name: ev.thread_name.clone(),
                            class_name: ev.class_name.clone(),
                            method_name: ev.method_name.clone(),
                            descriptor: ev.descriptor.clone(),
                            pc: ev.pc,
                            caught: false,
                            stack_trace: ev.stack_trace.clone(),
                        });
                }
            }
            while let Some(ev) = thread.auto_healing_events.pop() {
                let recent_natives: Vec<String> =
                    self.context.recent_native_calls.iter().cloned().collect();
                self.context
                    .exception_telemetry
                    .auto_healing_events
                    .push(crate::bridge::context::AutoHealingEvent {
                        exception_class: ev.exception_class,
                        message: ev.message,
                        thread_name: ev.thread_name,
                        class_name: ev.class_name,
                        method_name: ev.method_name,
                        descriptor: ev.descriptor,
                        pc: ev.pc,
                        stack_trace: ev.stack_trace,
                        recent_native_calls: recent_natives,
                        timestamp_ms: self.scheduler.current_time_ms,
                        can_continue: true,
                    });
            }
        }
    }
}

#[cfg(test)]
mod orchestrator_tests {
    use super::*;

    #[test]
    fn periodic_gc_triggers_at_30fps_and_quiescent_wait_guards_deadlock_breaker() {
        let mut emu = J2meEmulator::new(240, 320, 44100);
        emu.is_running = true;
        // Allocate > 2000 transient objects so periodic GC condition is active
        for _ in 0..2100 {
            emu.heap.alloc_instance("java/lang/Object");
        }
        let before_gc = emu.gc_count;
        // Advance 125 frames at 30 FPS (33.333ms -> 4166ms total)
        for _ in 0..125 {
            emu.tick(1000.0 / 30.0);
        }
        assert!(
            emu.gc_count > before_gc,
            "periodic GC must trigger after >= 4000ms at 30 FPS"
        );

        // Verify quiescent_wait_ms requires >= 2000ms before calling break_deadlocks()
        let mon = emu.heap.alloc_instance("java/lang/Object");
        let frame = Frame::new(
            "Waiter".into(),
            "run".into(),
            "()V".into(),
            Arc::new(vec![j2me_core::vm::instruction::Instruction::Return]),
            1,
            1,
            Vec::new(),
            Arc::new(std::collections::HashMap::new()),
        );
        let tid = emu.scheduler.spawn("waiter", frame, None);
        assert!(emu.scheduler.try_acquire_monitor(tid, mon));
        assert!(emu.scheduler.wait_monitor(tid, mon, None).is_ok());

        // 1500ms quiescent: must NOT wake yet
        for _ in 0..3 {
            emu.tick(500.0);
        }
        assert_eq!(emu.scheduler.active_thread_count(), 1);
        assert!(matches!(
            emu.scheduler.threads[0].state,
            ThreadState::Waiting { .. }
        ));

        // Crossing 2000ms quiescent triggers break_deadlocks -> thread wakes & executes Return
        emu.tick(500.0);
        assert_eq!(emu.scheduler.active_thread_count(), 0);
    }
}
