#![allow(clippy::not_unsafe_ptr_arg_deref)]

use j2me_core::heap::object::ObjectData;
use j2me_core::threads::green_thread::ThreadState;
use j2me_stdlib::J2meEmulator;
use std::alloc::{alloc, dealloc, Layout};
use std::cell::RefCell;
use std::collections::HashMap;

const MAX_ABI_BUFFER_SIZE: usize = 64 * 1024 * 1024;

#[derive(Default)]
struct WasmState {
    emulator: Option<J2meEmulator>,
    rms_export_buffer: Vec<u8>,
    savestate_export_buffer: Vec<u8>,
    profile_buffer: Vec<u8>,
    parity_state_buffer: Vec<u8>,
    auto_healing_sig_buffer: Vec<u8>,
    observability_buffer: Vec<u8>,
    softkey_state_buffer: Vec<u8>,
    jit_wasm_buffer: Vec<u8>,
    allocations: HashMap<usize, usize>,
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "env")]
extern "C" {
    fn jit_call_i64(
        slot: i32,
        a0: i32,
        a1: i32,
        a2: i32,
        a3: i32,
        a4: i32,
        a5: i32,
    ) -> i64;
}

#[cfg(target_arch = "wasm32")]
fn wasm_jit_trampoline(
    slot: i32,
    a0: i32,
    a1: i32,
    a2: i32,
    a3: i32,
    a4: i32,
    a5: i32,
) -> i64 {
    unsafe { jit_call_i64(slot, a0, a1, a2, a3, a4, a5) }
}

#[inline]
fn is_allocated_range_in(allocations: &HashMap<usize, usize>, addr: usize, len: usize) -> bool {
    let Some(end) = addr.checked_add(len) else {
        return false;
    };
    for (&base, &size) in allocations {
        if let Some(alloc_end) = base.checked_add(size) {
            if addr >= base && end <= alloc_end {
                return true;
            }
        }
    }
    false
}

impl WasmState {
    fn is_allocated_range(&self, addr: usize, len: usize) -> bool {
        is_allocated_range_in(&self.allocations, addr, len)
    }

    fn is_valid_memory_range(&self, addr: usize, len: usize) -> bool {
        if self.is_allocated_range(addr, len) {
            return true;
        }
        let end = match addr.checked_add(len) {
            Some(e) => e,
            None => return false,
        };
        if let Some(ref emu) = self.emulator {
            let fb_base = emu.framebuffer_ptr() as usize;
            let fb_len = emu.framebuffer_len();
            if let Some(fb_end) = fb_base.checked_add(fb_len) {
                if addr >= fb_base && end <= fb_end {
                    return true;
                }
            }
        }
        false
    }
}

thread_local! {
    static STATE: RefCell<WasmState> = RefCell::new(WasmState::default());
}

#[inline]
fn is_within_wasm_linear_memory(addr: usize, byte_len: usize) -> bool {
    let Some(end) = addr.checked_add(byte_len) else {
        return false;
    };
    #[cfg(target_arch = "wasm32")]
    {
        let mem_bytes = core::arch::wasm32::memory_size(0).saturating_mul(65536);
        if end > mem_bytes {
            return false;
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = end;
    }
    true
}

#[inline]
fn validate_slice<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if ptr.is_null()
        || len == 0
        || len > MAX_ABI_BUFFER_SIZE
        || !is_within_wasm_linear_memory(ptr as usize, len)
    {
        return None;
    }
    Some(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// Validates a mutable destination buffer (`*mut T`, `elem_count` elements) against:
/// 1. Non-null & non-zero element count,
/// 2. Natural alignment of `T`,
/// 3. Byte-size overflow & `MAX_ABI_BUFFER_SIZE` (64 MiB),
/// 4. WASM linear memory ceiling (`memory_size(0) * 64 KiB`), and
/// 5. Tracked `emu_alloc_buffer` bounds in `WasmState::allocations`.
#[inline]
fn validate_mut_slice<'a, T>(
    allocations: &HashMap<usize, usize>,
    ptr: *mut T,
    elem_count: usize,
) -> Option<&'a mut [T]> {
    let byte_len = elem_count.checked_mul(std::mem::size_of::<T>())?;
    if ptr.is_null()
        || elem_count == 0
        || byte_len > MAX_ABI_BUFFER_SIZE
        || !(ptr as usize).is_multiple_of(std::mem::align_of::<T>())
        || !is_within_wasm_linear_memory(ptr as usize, byte_len)
        || !is_allocated_range_in(allocations, ptr as usize, byte_len)
    {
        return None;
    }
    Some(unsafe { std::slice::from_raw_parts_mut(ptr, elem_count) })
}

#[no_mangle]
pub extern "C" fn emu_init(width: u32, height: u32, sample_rate: u32) {
    j2me_core::vm::wasm_jit::reset_jit_runtime();
    #[cfg(target_arch = "wasm32")]
    j2me_core::vm::wasm_jit::set_jit_caller(Some(wasm_jit_trampoline));
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.rms_export_buffer.clear();
        st.savestate_export_buffer.clear();
        st.softkey_state_buffer.clear();
        st.jit_wasm_buffer.clear();
        st.emulator = Some(J2meEmulator::new(width, height, sample_rate));
    });
}

/// Allocate memory buffer for JS to write input data (JAR, RMS, etc.)
/// Validates non-zero size, checks maximum size bounds (64MB), and tracks
/// allocations to protect against overflow, layout mismatch, and double-free.
#[no_mangle]
pub extern "C" fn emu_alloc_buffer(size: usize) -> *mut u8 {
    if size == 0 || size > MAX_ABI_BUFFER_SIZE {
        return std::ptr::null_mut();
    }
    let layout = match Layout::from_size_align(size, 8) {
        Ok(l) => l,
        Err(_) => return std::ptr::null_mut(),
    };
    let ptr = unsafe { alloc(layout) };
    if !ptr.is_null() {
        STATE.with(|s| {
            s.borrow_mut().allocations.insert(ptr as usize, size);
        });
    }
    ptr
}

/// Deallocate memory buffer using verified tracked size to prevent
/// double-free corruption, layout mismatch, and wild pointer deallocation.
#[no_mangle]
pub extern "C" fn emu_free_buffer(ptr: *mut u8, size: usize) {
    if ptr.is_null() || size == 0 {
        return;
    }
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(allocated_size) = st.allocations.remove(&(ptr as usize)) {
            if let Ok(layout) = Layout::from_size_align(allocated_size, 8) {
                unsafe {
                    dealloc(ptr, layout);
                }
            }
        }
    });
}

/// Load JAR from memory buffer
#[no_mangle]
pub extern "C" fn emu_load_jar(jar_ptr: *const u8, jar_len: usize) -> i32 {
    emu_load_jar_with_filename(jar_ptr, jar_len, std::ptr::null(), 0)
}

/// Load JAR from memory buffer with original filename for resolution auto-detection
#[no_mangle]
pub extern "C" fn emu_load_jar_with_filename(
    jar_ptr: *const u8,
    jar_len: usize,
    name_ptr: *const u8,
    name_len: usize,
) -> i32 {
    let bytes = match validate_slice(jar_ptr, jar_len) {
        Some(b) => b,
        None => return 0,
    };
    let filename_opt = validate_slice(name_ptr, name_len).and_then(|b| std::str::from_utf8(b).ok());
    j2me_core::vm::wasm_jit::reset_jit_runtime();

    STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.jit_wasm_buffer.clear();
        if let Some(ref mut emu) = st.emulator {
            match emu.load_jar_with_filename(bytes, filename_opt) {
                Ok(_) => 1,
                Err(_) => 0,
            }
        } else {
            0
        }
    })
}

/// Load JAD descriptor from memory buffer
#[no_mangle]
pub extern "C" fn emu_load_jad(jad_ptr: *const u8, jad_len: usize) -> i32 {
    let bytes = match validate_slice(jad_ptr, jad_len) {
        Some(b) => b,
        None => return 0,
    };
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.load_jad(bytes);
            1
        } else {
            0
        }
    })
}

/// Set custom application property key/value pair
#[no_mangle]
pub extern "C" fn emu_set_app_property(
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
) -> i32 {
    let key_bytes = match validate_slice(key_ptr, key_len) {
        Some(b) => b,
        None => return 0,
    };
    let val_bytes = validate_slice(val_ptr, val_len).unwrap_or(&[]);
    if let (Ok(key), Ok(val)) = (
        std::str::from_utf8(key_bytes),
        std::str::from_utf8(val_bytes),
    ) {
        return STATE.with(|s| {
            let mut st = s.borrow_mut();
            if let Some(ref mut emu) = st.emulator {
                emu.set_app_property(key, val);
                1
            } else {
                0
            }
        });
    }
    0
}

/// Execute one frame tick
#[no_mangle]
pub extern "C" fn emu_tick(delta_ms: f64) -> i32 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            if emu.tick(delta_ms) {
                1
            } else {
                0
            }
        } else {
            0
        }
    })
}

/// Event-driven sleep hint in milliseconds (`0` = run now, `> 0` = sleep ms, `-1` = idle)
#[no_mangle]
pub extern "C" fn emu_next_wake_ms() -> i32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.next_wake_ms()
        } else {
            -1
        }
    })
}

/// Set target FPS profile (15, 20, 30, 60)
#[no_mangle]
pub extern "C" fn emu_set_target_fps(fps: u32) -> u32 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.set_target_fps(fps);
            emu.target_fps
        } else {
            fps
        }
    })
}

/// Get current target FPS profile
#[no_mangle]
pub extern "C" fn emu_get_target_fps() -> u32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.target_fps
        } else {
            30
        }
    })
}

/// Direct pointer to flat RGBA8888 framebuffer (zero-copy shared with JS)
#[no_mangle]
pub extern "C" fn emu_get_framebuffer_ptr() -> *const u8 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.framebuffer_ptr()
        } else {
            std::ptr::null()
        }
    })
}

/// Length of RGBA8888 framebuffer in bytes
#[no_mangle]
pub extern "C" fn emu_get_framebuffer_len() -> usize {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.framebuffer_len()
        } else {
            0
        }
    })
}

/// Key input event handler
#[no_mangle]
pub extern "C" fn emu_key_event(key_code: i32, pressed: i32) {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.key_event(key_code, pressed != 0);
        }
    });
}

/// Pointer / Touch input event handler (0 = press, 1 = release, 2 = drag)
#[no_mangle]
pub extern "C" fn emu_pointer_event(action: i32, x: i32, y: i32) {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.pointer_event(action, x, y);
        }
    });
}

/// Clear queued audio samples in the ring buffer
#[no_mangle]
pub extern "C" fn emu_clear_audio() {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.clear_audio();
        }
    });
}

/// Dynamically update hardware audio output sample rate (e.g. 44100 Hz or Safari/WebKit 48000 Hz)
#[no_mangle]
pub extern "C" fn emu_set_sample_rate(sample_rate: u32) {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.set_sample_rate(sample_rate);
        }
    });
}

/// Enable (`1`) or mute (`0`) emulator audio synthesis and flush queued samples when muted
#[no_mangle]
pub extern "C" fn emu_set_sound(enabled: i32) {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.set_sound_enabled(enabled != 0);
        }
    });
}

/// Read audio samples (f32 PCM) directly into a tracked buffer allocated via `emu_alloc_buffer`
#[no_mangle]
pub extern "C" fn emu_read_audio_samples(dest_ptr: *mut f32, max_samples: usize) -> usize {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let WasmState {
            ref allocations,
            ref mut emulator,
            ..
        } = *st;
        let Some(dest) = validate_mut_slice(allocations, dest_ptr, max_samples) else {
            return 0;
        };
        if let Some(ref mut emu) = emulator {
            emu.read_audio_samples(dest)
        } else {
            0
        }
    })
}

/// Telemetry / Streaming: Get current number of unconsumed samples queued in audio ring buffer
#[no_mangle]
pub extern "C" fn emu_get_audio_queue_len() -> usize {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.audio.len()
        } else {
            0
        }
    })
}

/// Export RMS stores to binary buffer for IndexedDB / localStorage
#[no_mangle]
pub extern "C" fn emu_export_rms() -> *const u8 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref emu) = st.emulator {
            st.rms_export_buffer = emu.export_rms();
            st.rms_export_buffer.as_ptr()
        } else {
            std::ptr::null()
        }
    })
}

#[no_mangle]
pub extern "C" fn emu_export_rms_len() -> usize {
    STATE.with(|s| s.borrow().rms_export_buffer.len())
}

/// Import RMS stores from binary buffer
#[no_mangle]
pub extern "C" fn emu_import_rms(data_ptr: *const u8, len: usize) -> i32 {
    let data = match validate_slice(data_ptr, len) {
        Some(b) => b,
        None => return 0,
    };
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            if emu.import_rms(data).is_ok() {
                1
            } else {
                0
            }
        } else {
            0
        }
    })
}

/// Export full compressed VM Save-State (`J2SS` snapshot)
#[no_mangle]
pub extern "C" fn emu_export_savestate() -> *const u8 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref emu) = st.emulator {
            st.savestate_export_buffer = emu.export_savestate();
            st.savestate_export_buffer.as_ptr()
        } else {
            std::ptr::null()
        }
    })
}

#[no_mangle]
pub extern "C" fn emu_export_savestate_len() -> usize {
    STATE.with(|s| s.borrow().savestate_export_buffer.len())
}

/// Import full compressed VM Save-State (`J2SS` snapshot)
#[no_mangle]
pub extern "C" fn emu_import_savestate(data_ptr: *const u8, len: usize) -> i32 {
    let data = match validate_slice(data_ptr, len) {
        Some(b) => b,
        None => return 0,
    };
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            if emu.import_savestate(data).is_ok() {
                1
            } else {
                0
            }
        } else {
            0
        }
    })
}

/// Live debug: active threads count
#[no_mangle]
pub extern "C" fn emu_get_active_threads_count() -> usize {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.scheduler.active_thread_count()
        } else {
            0
        }
    })
}

/// Live memory read for cheat inspection and debugging (confined to valid allocated buffers/framebuffer)
#[no_mangle]
pub extern "C" fn emu_read_memory_u32(ptr: *const u32) -> u32 {
    if ptr.is_null() || !(ptr as usize).is_multiple_of(std::mem::align_of::<u32>()) {
        return 0;
    }
    STATE.with(|s| {
        if s.borrow().is_valid_memory_range(ptr as usize, 4) {
            unsafe { *ptr }
        } else {
            0
        }
    })
}

/// Live memory write for cheat injection (confined to valid allocated buffers/framebuffer)
#[no_mangle]
pub extern "C" fn emu_write_memory_u32(ptr: *mut u32, val: u32) {
    if ptr.is_null() || !(ptr as usize).is_multiple_of(std::mem::align_of::<u32>()) {
        return;
    }
    STATE.with(|s| {
        if s.borrow().is_valid_memory_range(ptr as usize, 4) {
            unsafe {
                *ptr = val;
            }
        }
    });
}

/// Diagnostic pattern generator: Pure Red, Green, Blue, and Transparent/White checkerboard
#[no_mangle]
pub extern "C" fn emu_fill_diagnostic_pattern() {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            let w = emu.context.screen_width as usize;
            let h = emu.context.screen_height as usize;
            for y in 0..h {
                for x in 0..w {
                    let pixel = if x < w / 2 && y < h / 2 {
                        0xFF0000FF
                    } else if x >= w / 2 && y < h / 2 {
                        0xFF00FF00
                    } else if x < w / 2 && y >= h / 2 {
                        0xFFFF0000
                    } else if ((x / 8) + (y / 8)).is_multiple_of(2) {
                        0xFFFFFFFF
                    } else {
                        0x00000000
                    };
                    let idx = y * w + x;
                    if idx < emu.context.framebuffer.len() {
                        emu.context.framebuffer[idx] = pixel;
                    }
                }
            }
            emu.context.screen_dirty = true;
        }
    });
}

/// Query whether guest application requested vibration; resets the flag upon reading
#[no_mangle]
pub extern "C" fn emu_poll_vibration() -> i32 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            if emu.context.vibration_active {
                emu.context.vibration_active = false;
                1
            } else {
                0
            }
        } else {
            0
        }
    })
}

/// Teardown and reset current emulator instance, releasing all tracked buffers and telemetry vectors
#[no_mangle]
pub extern "C" fn emu_destroy() {
    j2me_core::vm::wasm_jit::reset_jit_runtime();
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.emulator = None;
        for (&ptr_addr, &size) in st.allocations.iter() {
            if let Ok(layout) = Layout::from_size_align(size, 8) {
                unsafe {
                    dealloc(ptr_addr as *mut u8, layout);
                }
            }
        }
        st.allocations.clear();
        st.rms_export_buffer.clear();
        st.rms_export_buffer.shrink_to_fit();
        st.savestate_export_buffer.clear();
        st.savestate_export_buffer.shrink_to_fit();
        st.profile_buffer = Vec::new();
        st.parity_state_buffer = Vec::new();
        st.auto_healing_sig_buffer = Vec::new();
        st.observability_buffer = Vec::new();
        st.softkey_state_buffer = Vec::new();
        st.jit_wasm_buffer.clear();
        st.jit_wasm_buffer.shrink_to_fit();
    });
}

/// Telemetry: Total virtual instructions executed (cumulative across live and completed threads)
#[no_mangle]
pub extern "C" fn emu_get_instructions_executed() -> u64 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.scheduler.total_instructions()
        } else {
            0
        }
    })
}

/// Telemetry: VM execution time in microseconds
#[no_mangle]
pub extern "C" fn emu_get_vm_time_us() -> u64 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.vm_time_us
        } else {
            0
        }
    })
}

/// Telemetry: Exceptions thrown count
#[no_mangle]
pub extern "C" fn emu_get_exceptions_count() -> u32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.exceptions_count as u32
        } else {
            0
        }
    })
}

/// Telemetry: Uncaught exceptions count (fatal exceptions causing thread termination)
#[no_mangle]
pub extern "C" fn emu_get_uncaught_exceptions_count() -> u32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.exception_telemetry.guest_exceptions_uncaught as u32
        } else {
            0
        }
    })
}

/// Telemetry: Caught exceptions count
#[no_mangle]
pub extern "C" fn emu_get_caught_exceptions_count() -> u32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.exception_telemetry.guest_exceptions_caught as u32
        } else {
            0
        }
    })
}

/// Telemetry: Unhandled native calls count
#[no_mangle]
pub extern "C" fn emu_get_unhandled_native_count() -> u32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.unhandled_native_calls as u32
        } else {
            0
        }
    })
}

/// Telemetry: Auto-healing count (how many times unhandled exceptions were caught and healed by core)
#[no_mangle]
pub extern "C" fn emu_get_auto_healing_count() -> u32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.exception_telemetry.auto_healing_count
        } else {
            0
        }
    })
}

/// Telemetry: Last auto-healing signature pointer
#[no_mangle]
pub extern "C" fn emu_get_last_auto_healing_signature_ptr() -> *const u8 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let sig_bytes = st
            .emulator
            .as_ref()
            .and_then(|emu| emu.context.exception_telemetry.last_auto_healing_signature.as_ref())
            .map(|sig| sig.as_bytes().to_vec());
        if let Some(bytes) = sig_bytes {
            st.auto_healing_sig_buffer = bytes;
            st.auto_healing_sig_buffer.as_ptr()
        } else {
            std::ptr::null()
        }
    })
}

/// Telemetry: Last auto-healing signature length in bytes
#[no_mangle]
pub extern "C" fn emu_get_last_auto_healing_signature_len() -> usize {
    STATE.with(|s| s.borrow().auto_healing_sig_buffer.len())
}

/// Telemetry: Alias for emu_get_last_auto_healing_signature_ptr
#[no_mangle]
pub extern "C" fn emu_get_last_auto_healing_signature() -> *const u8 {
    emu_get_last_auto_healing_signature_ptr()
}

/// Telemetry: Paint calls count
#[no_mangle]
pub extern "C" fn emu_get_paint_calls() -> u32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.paint_calls_count as u32
        } else {
            0
        }
    })
}

/// Telemetry: Framebuffer publications count
#[no_mangle]
pub extern "C" fn emu_get_framebuffer_publications() -> u32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.fb_publishes_count as u32
        } else {
            0
        }
    })
}

/// Telemetry: Live objects in heap
#[no_mangle]
pub extern "C" fn emu_get_live_objects() -> usize {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.heap.live_objects()
        } else {
            0
        }
    })
}

/// Explicit Garbage Collection: trigger mark-and-sweep, returning freed object count
#[no_mangle]
pub extern "C" fn emu_force_gc() -> usize {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.force_gc()
        } else {
            0
        }
    })
}

/// Telemetry: Write audio ring buffer statistics: [generated, consumed, dropped, underrun, overflow]
#[no_mangle]
pub extern "C" fn emu_get_audio_stats(out_stats: *mut u32) {
    STATE.with(|s| {
        let st = s.borrow();
        let Some(stats) = validate_mut_slice(&st.allocations, out_stats, 5) else {
            return;
        };
        if let Some(ref emu) = st.emulator {
            stats[0] = emu.context.audio.generated_samples as u32;
            stats[1] = emu.context.audio.consumed_samples as u32;
            stats[2] = emu.context.audio.dropped_samples as u32;
            stats[3] = emu.context.audio.underrun_count as u32;
            stats[4] = emu.context.audio.overflow_count as u32;
        }
    });
}

/// Telemetry: Get guest VM heap live object count
#[no_mangle]
pub extern "C" fn emu_get_heap_object_count() -> usize {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.heap.live_objects()
        } else {
            0
        }
    })
}

/// Telemetry: Get total garbage collection passes performed
#[no_mangle]
pub extern "C" fn emu_get_gc_count() -> usize {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.gc_count
        } else {
            0
        }
    })
}

/// Telemetry: Get instantaneous audio peak amplitude [0.0 .. 1.0+] with decay
#[no_mangle]
pub extern "C" fn emu_get_audio_peak_level() -> f32 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.context.audio.get_and_decay_peak()
        } else {
            0.0
        }
    })
}

/// Telemetry: Get count of clipped audio samples (>= 0.99)
#[no_mangle]
pub extern "C" fn emu_get_clipped_samples() -> u64 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.audio.clipped_samples
        } else {
            0
        }
    })
}

/// Dynamically adjust screen size (width, height)
#[no_mangle]
pub extern "C" fn emu_set_screen_size(width: u32, height: u32) {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.set_screen_size(width, height);
        }
    });
}

/// Retrieve the active native screen width
#[no_mangle]
pub extern "C" fn emu_get_screen_width() -> u32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.screen_width
        } else {
            240
        }
    })
}

/// Retrieve the active native screen height
#[no_mangle]
pub extern "C" fn emu_get_screen_height() -> u32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.screen_height
        } else {
            320
        }
    })
}

#[inline]
fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

/// Retrieve comprehensive parity state telemetry as a JSON string
#[no_mangle]
pub extern "C" fn emu_get_parity_state_ptr() -> *const u8 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let json_opt = st.emulator.as_ref().map(|emu| {
            let active_screen_name = if let Some(id) = emu.context.current_displayable {
                if let Some(ObjectData::Instance(inst)) = emu.heap.get(id) {
                    inst.class_name.clone()
                } else {
                    "None".to_string()
                }
            } else {
                "None".to_string()
            };

            let is_full = if let Some(id) = emu.context.current_displayable {
                emu.context
                    .displayable_commands
                    .get(&id)
                    .map(|e| e.is_full_screen)
                    .unwrap_or(false)
            } else {
                false
            };

            let canvas_w = emu.context.screen_width;
            let canvas_h = if is_full {
                emu.context.screen_height
            } else {
                emu.context
                    .screen_height
                    .saturating_sub(emu.context.softkey_bar_height())
            };

            let gc = &emu.context.graphics;
            let clip_x = gc.clip_x;
            let clip_y = gc.clip_y;
            let clip_w = gc.clip_w;
            let clip_h = gc.clip_h;
            let trans_x = gc.trans_x;
            let trans_y = gc.trans_y;

            let active_threads = emu
                .scheduler
                .threads
                .iter()
                .filter(|t| !matches!(t.state, ThreadState::Terminated))
                .count();
            let active_timers = emu.context.timers.active_tasks_count();

            let recent_calls: Vec<String> = emu
                .context
                .recent_native_calls
                .iter()
                .take(10)
                .map(|c| json_str(c))
                .collect();

            let last_exc_json = if let Some(ref exc) =
                emu.context.exception_telemetry.fatal_guest_exception
            {
                let loc = format!(
                    "{}.{}{} (pc={})",
                    exc.class_name, exc.method_name, exc.descriptor, exc.pc
                );
                format!(
                    "{{\"class\":{},\"message\":{},\"location\":{}}}",
                    json_str(&exc.exception_class),
                    json_str(exc.message.as_deref().unwrap_or("")),
                    json_str(&loc)
                )
            } else {
                "null".to_string()
            };

            format!(
                concat!(
                    "{{",
                    "\"active_screen\":{},",
                    "\"screen_width\":{},",
                    "\"screen_height\":{},",
                    "\"canvas_width\":{},",
                    "\"canvas_height\":{},",
                    "\"is_fullscreen\":{},",
                    "\"clip_rect\":{{\"x\":{},\"y\":{},\"w\":{},\"h\":{}}},",
                    "\"translate\":{{\"tx\":{},\"ty\":{}}},",
                    "\"draw_calls\":{{",
                    "\"draw_image\":{},",
                    "\"draw_region\":{},",
                    "\"fill_rect\":{},",
                    "\"draw_string\":{},",
                    "\"draw_pixels\":{},",
                    "\"total\":{}",
                    "}},",
                    "\"active_threads\":{},",
                    "\"active_timers\":{},",
                    "\"recent_api_calls\":[{}],",
                    "\"last_exception\":{}",
                    "}}"
                ),
                json_str(&active_screen_name),
                emu.context.screen_width,
                emu.context.screen_height,
                canvas_w,
                canvas_h,
                is_full,
                clip_x,
                clip_y,
                clip_w,
                clip_h,
                trans_x,
                trans_y,
                emu.context.draw_image_count,
                emu.context.draw_region_count,
                emu.context.fill_rect_count,
                emu.context.draw_string_count,
                emu.context.draw_pixels_count,
                emu.context.draw_image_count
                    + emu.context.draw_region_count
                    + emu.context.fill_rect_count
                    + emu.context.draw_string_count
                    + emu.context.draw_pixels_count,
                active_threads,
                active_timers,
                recent_calls.join(","),
                last_exc_json
            )
        });

        if let Some(json) = json_opt {
            st.parity_state_buffer = json.into_bytes();
            st.parity_state_buffer.as_ptr()
        } else {
            std::ptr::null()
        }
    })
}

/// Length of JSON parity state buffer
#[no_mangle]
pub extern "C" fn emu_get_parity_state_len() -> usize {
    STATE.with(|s| s.borrow().parity_state_buffer.len())
}

/// Enable or disable strict execution mode (disables auto-healing exception swallowing)
#[no_mangle]
pub extern "C" fn emu_set_strict_mode(strict: i32) {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(ref mut emu) = st.emulator {
            emu.set_strict_mode(strict != 0);
        }
    });
}

/// Query whether strict execution mode is enabled
#[no_mangle]
pub extern "C" fn emu_is_strict_mode() -> i32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            if emu.is_strict_mode() {
                1
            } else {
                0
            }
        } else {
            0
        }
    })
}

/// Get total number of distinct framebuffer mutations (FNV-1a hash changes)
#[no_mangle]
pub extern "C" fn emu_get_framebuffer_changes_count() -> u64 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            emu.context.framebuffer_changes_count
        } else {
            0
        }
    })
}

/// Evaluate runtime observability criteria and serialize RuntimeObservabilityReport to JSON buffer
#[no_mangle]
pub extern "C" fn emu_evaluate_observability(wall_timeout: i32) -> *const u8 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let json_opt = st.emulator.as_ref().map(|emu| {
            let report = emu.evaluate_observability(wall_timeout != 0);
            serde_json::to_string(&report).unwrap_or_else(|_| "{}".to_string())
        });
        if let Some(json) = json_opt {
            st.observability_buffer = json.into_bytes();
            st.observability_buffer.as_ptr()
        } else {
            std::ptr::null()
        }
    })
}

/// Length of JSON observability report buffer
#[no_mangle]
pub extern "C" fn emu_get_observability_report_len() -> usize {
    STATE.with(|s| s.borrow().observability_buffer.len())
}

/// Query whether the active LCDUI screen/Canvas handles pointer events (`1` = true, `0` = false/uninitialized)
#[no_mangle]
pub extern "C" fn emu_canvas_handles_pointer() -> i32 {
    STATE.with(|s| {
        let st = s.borrow();
        if let Some(ref emu) = st.emulator {
            if emu.canvas_handles_pointer() {
                1
            } else {
                0
            }
        } else {
            0
        }
    })
}

/// Serialize current live softkey labels `{"left":"...","right":"..."}` to internal buffer and return pointer
#[no_mangle]
pub extern "C" fn emu_get_softkey_state_ptr() -> *const u8 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let json_opt = st.emulator.as_ref().map(|emu| {
            let (left, right) = emu.get_live_softkeys();
            format!(
                "{{\"left\":{},\"right\":{}}}",
                json_str(&left),
                json_str(&right)
            )
        });
        if let Some(json) = json_opt {
            st.softkey_state_buffer = json.into_bytes();
            st.softkey_state_buffer.as_ptr()
        } else {
            st.softkey_state_buffer.clear();
            std::ptr::null()
        }
    })
}

/// Length in bytes of JSON softkey state buffer returned by `emu_get_softkey_state_ptr`
#[no_mangle]
pub extern "C" fn emu_get_softkey_state_len() -> usize {
    STATE.with(|s| s.borrow().softkey_state_buffer.len())
}

fn detect_jar_profile_impl(bytes: &[u8]) -> String {
    let jar = match j2me_core::jar::JarArchive::parse(bytes) {
        Ok(j) => j,
        Err(e) => return format!("{{\"error\":{}}}", json_str(&format!("Failed to parse JAR: {}", e))),
    };

    let mut name = "Unknown MIDlet".to_string();
    let mut vendor = "Unknown Vendor".to_string();
    let mut version = "1.0.0".to_string();
    let mut midlets_json = Vec::new();

    if let Some(ref m) = jar.manifest {
        if let Some(n) = m.midlet_name() {
            name = n.to_string();
        }
        if let Some(v) = m.midlet_vendor() {
            vendor = v.to_string();
        }
        if let Some(ver) = m.midlet_version() {
            version = ver.to_string();
        }

        for i in 1..=16 {
            if let Some((m_name, m_icon, m_cls)) = m.get_midlet_info(i) {
                midlets_json.push(format!(
                    "{{\"index\":{},\"name\":{},\"icon\":{},\"class\":{}}}",
                    i,
                    json_str(&m_name),
                    json_str(&m_icon),
                    json_str(&m_cls)
                ));
            }
        }
    }

    let detected = j2me_core::jar::ResolutionDetector::detect(
        jar.manifest.as_ref(),
        None,
        None,
        Some(&jar),
    );
    let suggested_w = detected.width;
    let suggested_h = detected.height;
    let res_source = format!("{}", detected.source);

    format!(
        "{{\"name\":{},\"vendor\":{},\"version\":{},\"midlets\":[{}],\"suggested_width\":{},\"suggested_height\":{},\"resolution_source\":{}}}",
        json_str(&name),
        json_str(&vendor),
        json_str(&version),
        midlets_json.join(","),
        suggested_w,
        suggested_h,
        json_str(&res_source)
    )
}

/// Analyze raw JAR byte buffer and extract manifest metadata and recommended resolution
#[no_mangle]
pub extern "C" fn detect_jar_profile(jar_ptr: *const u8, jar_len: usize) -> *const u8 {
    let bytes = match validate_slice(jar_ptr, jar_len) {
        Some(b) => b,
        None => return std::ptr::null(),
    };
    let json = detect_jar_profile_impl(bytes);
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.profile_buffer = json.into_bytes();
        st.profile_buffer.as_ptr()
    })
}

/// Length of JSON profile buffer returned by `detect_jar_profile`
#[no_mangle]
pub extern "C" fn detect_jar_profile_len() -> usize {
    STATE.with(|s| s.borrow().profile_buffer.len())
}

#[no_mangle]
pub extern "C" fn emu_set_device_profile(profile_id: u32) -> i32 {
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        if let Some(ref mut emu) = state.emulator {
            let profile = j2me_stdlib::emulator::DeviceProfile::from_id(profile_id);
            emu.set_device_profile(profile);
            1
        } else {
            0
        }
    })
}

#[no_mangle]
pub extern "C" fn emu_set_rewind_enabled(enabled: i32) {
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        if let Some(ref mut emu) = state.emulator {
            emu.enable_rewind(enabled != 0);
        }
    });
}

#[no_mangle]
pub extern "C" fn emu_rewind_available_ticks() -> u32 {
    STATE.with(|s| {
        let state = s.borrow();
        state
            .emulator
            .as_ref()
            .map(|e| e.rewind_available_ticks().min(u32::MAX as u64) as u32)
            .unwrap_or(0)
    })
}

#[no_mangle]
pub extern "C" fn emu_rewind_ticks(ticks_back: u32) -> i32 {
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        if let Some(ref mut emu) = state.emulator {
            match emu.rewind_ticks(ticks_back as u64) {
                Ok(restored_tick) => restored_tick.min(i32::MAX as u64) as i32,
                Err(_) => -1,
            }
        } else {
            -1
        }
    })
}

/// Polls the Tier-1 WASM JIT compiler queue for the next compiled method module.
/// Returns `method_id > 0` when a `.wasm` binary has been staged into the internal
/// JIT buffer (readable via `emu_get_jit_wasm_ptr` / `emu_get_jit_wasm_len`), or `0`
/// if no compiled jobs are pending.
#[no_mangle]
pub extern "C" fn emu_poll_jit_job() -> i32 {
    if let Some((method_id, wasm_bytes)) = j2me_core::vm::wasm_jit::poll_jit_job() {
        STATE.with(|s| {
            s.borrow_mut().jit_wasm_buffer = wasm_bytes;
        });
        method_id
    } else {
        0
    }
}

/// Returns a pointer to the currently staged JIT `.wasm` module bytes.
#[no_mangle]
pub extern "C" fn emu_get_jit_wasm_ptr() -> *const u8 {
    STATE.with(|s| {
        let st = s.borrow();
        if st.jit_wasm_buffer.is_empty() {
            std::ptr::null()
        } else {
            st.jit_wasm_buffer.as_ptr()
        }
    })
}

/// Returns the byte length of the currently staged JIT `.wasm` module.
#[no_mangle]
pub extern "C" fn emu_get_jit_wasm_len() -> usize {
    STATE.with(|s| s.borrow().jit_wasm_buffer.len())
}

/// Registers a host/browser-instantiated JIT table `slot` for `method_id`.
/// Pass `slot < 0` if browser compilation/instantiation failed so the method is not retried.
#[no_mangle]
pub extern "C" fn emu_register_jit_slot(method_id: i32, slot: i32) {
    j2me_core::vm::wasm_jit::register_jit_slot(method_id, slot);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wasm_abi_lifecycle_alloc_audio_pointer_and_destroy() {
        emu_init(240, 320, 44100);
        assert_eq!(emu_get_screen_width(), 240);
        assert_eq!(emu_get_screen_height(), 320);
        assert_eq!(emu_get_framebuffer_len(), 240 * 320 * 4);
        assert!(!emu_get_framebuffer_ptr().is_null());

        // Alloc/free safety & bounds checks
        assert!(emu_alloc_buffer(0).is_null());
        assert!(emu_alloc_buffer(MAX_ABI_BUFFER_SIZE + 1).is_null());
        let buf = emu_alloc_buffer(1024);
        assert!(!buf.is_null());
        // Valid confined memory R/W inside allocated buffer
        let u32_ptr = buf as *mut u32;
        emu_write_memory_u32(u32_ptr, 0xCAFEBABE);
        assert_eq!(emu_read_memory_u32(u32_ptr), 0xCAFEBABE);
        // Out-of-bounds / untracked pointer is rejected
        let rogue_val: u32 = 0x12345678;
        assert_eq!(emu_read_memory_u32(&rogue_val as *const u32), 0);
        emu_free_buffer(buf, 1024);

        // Screen resize protection against 0 and overflow
        emu_set_screen_size(0, 0);
        assert_eq!(emu_get_screen_width(), 240);
        emu_set_screen_size(65536, 65536);
        assert_eq!(emu_get_screen_width(), 240);
        emu_set_screen_size(176, 220);
        assert_eq!(emu_get_screen_width(), 176);
        assert_eq!(emu_get_screen_height(), 220);

        // Sample rate & audio clear
        emu_set_sample_rate(48000);
        emu_clear_audio();
        assert_eq!(emu_get_audio_queue_len(), 0);

        // Pointer & key events
        emu_pointer_event(0, 120, 160);
        emu_pointer_event(2, 125, 165);
        emu_pointer_event(1, 125, 165);
        emu_key_event(-6, 1);
        emu_key_event(-6, 0);

        // Export RMS and verify destroy clears buffers
        let rms_ptr = emu_export_rms();
        assert!(!rms_ptr.is_null());
        assert!(emu_export_rms_len() >= 8);

        emu_destroy();
        assert_eq!(emu_export_rms_len(), 0);
        assert_eq!(emu_get_framebuffer_len(), 0);
        assert!(emu_get_framebuffer_ptr().is_null());
    }

    #[test]
    fn test_wasm_abi_audio_and_stats_reject_untracked_unaligned_and_oob_pointers() {
        emu_init(240, 320, 44100);
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if let Some(ref mut emu) = st.emulator {
                emu.context.audio.write_sample(0.5);
                emu.context.audio.write_sample(-0.25);
            }
        });

        // 1. Untracked stack pointers MUST be rejected without writing
        let mut rogue_samples = [99.0f32; 4];
        assert_eq!(emu_read_audio_samples(rogue_samples.as_mut_ptr(), 4), 0);
        assert_eq!(rogue_samples[0], 99.0);

        let mut rogue_stats = [0xDEADBEEFu32; 5];
        emu_get_audio_stats(rogue_stats.as_mut_ptr());
        assert_eq!(rogue_stats[0], 0xDEADBEEF);

        // 2. Tracked buffer: OOB length and unaligned pointers rejected; in-bounds succeeds
        let audio_buf = emu_alloc_buffer(8 * std::mem::size_of::<f32>());
        assert!(!audio_buf.is_null());
        // OOB (requesting 9 samples in an 8-sample allocation) -> rejected
        assert_eq!(emu_read_audio_samples(audio_buf as *mut f32, 9), 0);
        // Unaligned (+1 byte) -> rejected
        assert_eq!(
            emu_read_audio_samples(unsafe { audio_buf.add(1) } as *mut f32, 2),
            0
        );
        // Valid in-bounds -> reads 2 queued samples
        assert_eq!(emu_read_audio_samples(audio_buf as *mut f32, 4), 2);

        let stats_buf = emu_alloc_buffer(5 * std::mem::size_of::<u32>());
        assert!(!stats_buf.is_null());
        emu_get_audio_stats(stats_buf as *mut u32);
        assert_eq!(emu_read_memory_u32(stats_buf as *const u32), 2); // 2 generated samples

        // 3. Sound mute/unmute & cumulative instruction count across reaped threads
        emu_set_sound(0);
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            let emu = st.emulator.as_mut().unwrap();
            assert!(!emu.context.sound_enabled);
            emu.scheduler.total_completed_instructions = 12345;
        });
        assert_eq!(emu_get_instructions_executed(), 12345);
        emu_set_sound(1);

        emu_free_buffer(audio_buf, 8 * std::mem::size_of::<f32>());
        emu_free_buffer(stats_buf, 5 * std::mem::size_of::<u32>());
        emu_destroy();
    }

    #[test]
    fn test_wasm_abi_destroy_clears_jit_and_export_buffers() {
        emu_init(240, 320, 44100);

        let rms_ptr = emu_export_rms();
        assert!(!rms_ptr.is_null());
        assert!(emu_export_rms_len() >= 8);

        let ss_ptr = emu_export_savestate();
        assert!(!ss_ptr.is_null());
        assert!(emu_export_savestate_len() >= 4);

        STATE.with(|s| {
            s.borrow_mut().jit_wasm_buffer = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
        });
        assert_eq!(emu_get_jit_wasm_len(), 8);
        assert!(!emu_get_jit_wasm_ptr().is_null());

        emu_destroy();

        assert_eq!(emu_export_rms_len(), 0);
        assert_eq!(emu_export_savestate_len(), 0);
        assert_eq!(emu_get_jit_wasm_len(), 0);
        assert!(emu_get_jit_wasm_ptr().is_null());
        assert_eq!(emu_poll_jit_job(), 0);
        assert!(emu_export_rms().is_null());
        assert!(emu_export_savestate().is_null());
    }

    #[test]
    fn test_wasm_abi_interleaved_rms_and_savestate_exports_do_not_alias() {
        emu_init(240, 320, 44100);

        let rms_ptr = emu_export_rms();
        let rms_len = emu_export_rms_len();
        assert!(!rms_ptr.is_null());
        assert!(rms_len >= 8);
        let rms_snapshot = unsafe { std::slice::from_raw_parts(rms_ptr, rms_len) }.to_vec();
        assert_eq!(&rms_snapshot[..4], b"RMS1");

        // Interleave savestate export and verify RMS buffer & length stay completely intact
        let ss_ptr = emu_export_savestate();
        let ss_len = emu_export_savestate_len();
        assert!(!ss_ptr.is_null());
        assert!(ss_len >= 4);
        assert_ne!(rms_ptr, ss_ptr);
        let ss_snapshot = unsafe { std::slice::from_raw_parts(ss_ptr, ss_len) }.to_vec();
        assert_eq!(&ss_snapshot[..4], b"J2SS");

        assert_eq!(emu_export_rms_len(), rms_len);
        let rms_after_savestate = unsafe { std::slice::from_raw_parts(rms_ptr, rms_len) };
        assert_eq!(rms_after_savestate, rms_snapshot.as_slice());

        // Interleave RMS export again and verify savestate buffer & length stay completely intact
        let rms_ptr_again = emu_export_rms();
        assert!(!rms_ptr_again.is_null());
        assert_eq!(emu_export_rms_len(), rms_len);
        assert_eq!(emu_export_savestate_len(), ss_len);
        let ss_after_rms = unsafe { std::slice::from_raw_parts(ss_ptr, ss_len) };
        assert_eq!(ss_after_rms, ss_snapshot.as_slice());

        emu_destroy();
    }

    #[test]
    fn test_wasm_abi_canvas_handles_pointer_and_softkey_state_json() {
        emu_destroy();
        // Uninitialized state returns 0 / null / 0
        assert_eq!(emu_canvas_handles_pointer(), 0);
        assert!(emu_get_softkey_state_ptr().is_null());
        assert_eq!(emu_get_softkey_state_len(), 0);

        emu_init(240, 320, 44100);
        assert_eq!(emu_canvas_handles_pointer(), 0);

        let ptr = emu_get_softkey_state_ptr();
        let len = emu_get_softkey_state_len();
        assert!(!ptr.is_null());
        let json = std::str::from_utf8(unsafe { std::slice::from_raw_parts(ptr, len) }).unwrap();
        assert_eq!(json, "{\"left\":\"\",\"right\":\"\"}");

        // Verify JSON escaping for quotes and backslashes + command_menu_open pointer detection
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            let emu = st.emulator.as_mut().unwrap();
            let canvas = emu.heap.alloc_instance("com/nokia/mid/ui/FullCanvas");
            emu.context.current_displayable = Some(canvas);
            emu.context.bottom_left_softkey = Some("Go \"1\"".to_string());
            emu.context.bottom_right_softkey = Some("Back\\X".to_string());
        });
        assert_eq!(emu_canvas_handles_pointer(), 0);

        let ptr = emu_get_softkey_state_ptr();
        let len = emu_get_softkey_state_len();
        assert!(!ptr.is_null());
        let raw = std::str::from_utf8(unsafe { std::slice::from_raw_parts(ptr, len) }).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed["left"], "Go \"1\"");
        assert_eq!(parsed["right"], "Back\\X");

        STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.emulator.as_mut().unwrap().context.command_menu_open = true;
        });
        assert_eq!(emu_canvas_handles_pointer(), 1);
        let ptr = emu_get_softkey_state_ptr();
        let len = emu_get_softkey_state_len();
        let raw = std::str::from_utf8(unsafe { std::slice::from_raw_parts(ptr, len) }).unwrap();
        assert_eq!(raw, "{\"left\":\"Select\",\"right\":\"Cancel\"}");

        emu_destroy();
        assert_eq!(emu_canvas_handles_pointer(), 0);
        assert!(emu_get_softkey_state_ptr().is_null());
        assert_eq!(emu_get_softkey_state_len(), 0);
    }
}
