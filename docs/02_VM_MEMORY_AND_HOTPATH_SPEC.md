# 02. VM, Exact GC, Concurrency & Zero-Alloc Hot-Path Specification

> **Status**: Canonical Specification  
> **Updated**: 2026-11-25  
> **Applies To**: `crates/j2me-core`, `crates/j2me-stdlib`, `crates/j2me-wasm`

---

## 1. Panic-Free Bytecode Execution (`INV-NO-GUEST-PANIC`)

Because release and WASM builds compile with `panic = "abort"` (`Cargo.toml`), any Rust panic inside bytecode decoding, constant-pool resolution, stack manipulation, or C-ABI boundaries immediately terminates the entire host process or bricks the browser WASM instance.

### 1.1 Interpreter & Frame Error Contract
- **`REQ-VM-STACK-RESULT`**: Every operand stack pop (`pop`, `pop_int`, `pop_long`, `pop_float`, `pop_double`, `pop_ref`) and local variable read/write in `Frame` (`crates/j2me-core/src/vm/frame.rs`) MUST return `Result<T, VmError>` (or `StepResult::Error` at the dispatch boundary) without `.unwrap()` or `.expect()`.
- **`REQ-VM-STRICT-STACK`**: Under `strict_mode = true`, stack underflow or type mismatch MUST NOT silently return `0` / `0.0` / `null`; it MUST raise a deterministic `StepResult::Error` (`VerifyError` / `VirtualMachineError`).
- **`REQ-VM-OPCODE-DECODE`**: Unknown primary opcodes, invalid `wide` sub-opcodes, out-of-bounds branch targets, and corrupt `ConstantPool` indices in `instruction.rs` MUST decode into an explicit `Instruction::InvalidOpcode(u8)` / `DecodeError` rather than `Instruction::Nop` or `""`.

---

## 2. Exact Mark-and-Sweep GC & Native Peer Model

### 2.1 Root vs. Conditional Native Edge Separation (`INV-GC-EXACT-ROOTS`, `INV-GC-WEAK-PEERS`)
A recurring anti-pattern in hybrid VMs is pushing all keys of native side-tables (`VmContext::sprites`, `forms`, `lists`, `dates`, `m3g_children`, etc.) into GC `roots`, which pins every temporary object forever and turns post-GC `.retain(...)` into dead code.

Instead, every `ObjectId` reference in the emulator belongs to exactly one of three categories:

```mermaid
flowchart LR
    R["Strong Roots\n(Threads, Statics, MIDlet,\ncurrent_displayable, Active Timers,\nUiEventQueue, Started Players)"] --> M["Mark Worklist (BFS)"]
    M -->|"Heap Fields & Reference Arrays"| M
    M -->|"Conditional Native Edges (K -> V)\nif K is marked live"| M
    M -.->|"Unmarked Slots"| S["Sweep:\n1. Prune weak string_pool\n2. Free unmarked Heap slots\n3. Retain VmContext peer maps"]
```

1. **Strong Roots (`roots: Vec<ObjectId>`)** — unconditionally live:
   - Non-terminated `GreenThread`s (`java_thread_obj`, `Waiting`/`Blocked` monitor IDs, `pending_monitor_releases`, all frames' `sync_monitor`, `stack`, and `locals`).
   - `ClassLoader::static_fields` reference values and `ClassLoader::class_objects` (`java.lang.Class` instances).
   - `J2meEmulator::midlet_obj` and `VmContext::current_displayable`.
   - Scheduled, non-cancelled `TimerTask` objects in `VmContext::timers`.
   - Queued `Runnable` (`callSerially`) and event targets in `VmContext::ui_queue`.
   - `Player` objects in `VmContext::players` currently in `PlayerState::Started` (actively synthesizing audio), plus `m3g_bound_target` while bound.

2. **Conditional Native Edges (`native_edges: Vec<(ObjectId, ObjectId)>`)** — traversed **if and only if** parent `K` is marked live:
   - `displayable_commands[K]` -> `K -> listener`, `K -> cmd_id` (preserves `CommandListener` and `Command`s for any reachable `Displayable`, while freeing both when the `Displayable` becomes unreachable).
   - `forms[K]` -> `K -> item_id` for each item.
   - `lists[K]` -> `K -> select_command`, `K -> elem.image_part`.
   - `tiled_layers[K]` -> `K -> image_id`.
   - `sprites[K]` -> `K -> source_image_id` (if stored natively).
   - `layer_managers[K]` -> `K -> layer_id`.
   - `m3g_children[K]` -> `K -> child_id`.
   - `graphics_contexts[K]` -> `K -> Image(img_id) | GameCanvas(cid)`.
   - `dg_to_graphics[K]` -> `K -> g_id`.
   - `player_volume_controls[K]` -> `K -> vc_id` and `vc_id -> K`.

3. **Weak Native Peer Maps & Weak `string_pool` (`INV-GC-STRING-SWEEP`)**:
   - `Heap::string_pool` (`HashMap<String, ObjectId>`) MUST NOT push its values into `roots`. After BFS marking completes, `string_pool.retain(|_, id| is_marked(*id))` runs before sweeping `Heap::slots`, reclaiming transient strings without breaking `String.intern()` identity among live strings.
   - Post-sweep in `J2meEmulator::force_gc()`, every `ObjectId`-keyed map in `VmContext` (`images`, `graphics_contexts`, `dg_to_graphics`, `lists`, `text_boxes`, `forms`, `string_items`, `tiled_layers`, `sprites`, `dates`, `layer_managers`, `m3g_transforms`, `m3g_children`, `volume_controls`, `player_volume_controls`, `message_digests`, `displayable_commands`, stopped `players`, `game_canvas_buffers`, `game_canvas_suppress_keys`) and `Scheduler::monitors` MUST prune entries whose `ObjectId` is no longer live in `Heap`.

### 2.2 Byte-Weighted Heap & Native Pixel Accounting (`INV-GC-BYTE-BUDGET`)
- `Heap` tracks `live_bytes: usize` across object headers, field tables, and primitive/reference array payloads (`byte[]`, `int[]`, `char[]`, etc.).
- `VmContext` reports `native_pixel_bytes()` summing unique `PixelBuffer` RGBA allocations in `images` and `game_canvas_buffers`.
- GC triggers automatically when `heap.live_bytes() + context.native_pixel_bytes() >= gc_watermark_bytes` (adaptive soft watermark starting at `4 MiB`, hard ceiling `16 MiB`), preventing `Image` / `byte[]` OOMs even when object count is `< 500`.

---

## 3. Class Initialization (`<clinit>`) & Monitor Semantics

### 3.1 Atomic `<clinit>` State Machine (`REQ-CLINIT-ATOMIC`)
Per JVM / CLDC 1.1 §2.17.5, each loaded class tracks `InitState`:
```rust
pub enum ClassInitState {
    Uninitialized,
    BeingInitialized { owner: ThreadId },
    Initialized,
    Erroneous,
}
```
1. Calling `mark_initialized` *before* `<clinit>` finishes is forbidden: if thread `T1` is executing `Foo.<clinit>`, a re-entrant reference to `Foo` by `T1` proceeds immediately, whereas a concurrent reference by `T2` transitions `T2` into `ThreadState::WaitingClassInit(cls_id)` until `T1` completes `<clinit>`.
2. Normal `Return` of `<clinit>` transitions `BeingInitialized -> Initialized` and wakes waiting threads.
3. Uncaught exception exiting `<clinit>` transitions `BeingInitialized -> Erroneous` (raising `NoClassDefFoundError` / `Error` per CLDC 1.1).

### 3.2 Honest Monitors & Priority Scheduling (`REQ-SCHED-HONEST`)
- `MonitorState` tracks `{ owner: Option<ThreadId>, recursion: u32, entry_queue: VecDeque<ThreadId>, wait_set: VecDeque<ThreadId> }`.
- `break_deadlocks` (forcibly stealing `mon.owner` from another live thread) MUST be removed: genuine deadlocks are surfaced by `RuntimeObservabilityReport` rather than corrupting mutual exclusion invariants.
- `Scheduler` dispatches `Ready` threads using priority-weighted round-robin (`Thread.MIN_PRIORITY = 1 .. MAX_PRIORITY = 10`, starvation-bounded aging) and exposes `next_wake_time_ms() -> Option<u64>` so host/WASM timers can sleep with `~0%` CPU when all threads are `Sleeping` or `Waiting`.

---

## 4. Zero-Alloc Hot Path Architecture (Stage 3 Target)

To eliminate the current `HashMap<String, JavaValue>` field lookups (`3× format!` per miss) and `String`-owning `Instruction` variants:

| Subsystem | Legacy Representation | Omega Zero-Alloc Representation |
|---|---|---|
| **Identifiers** | `String` (`class_name`, `field_name`, `descriptor`) | `SymbolId(u32)` interned in `SymbolTable` (`FxHashMap<Box<str>, SymbolId>` + `Vec<Box<str>>`) |
| **Instance Fields** | `HashMap<String, JavaValue>` | `ResolvedClass::instance_layout` assigns contiguous `FieldSlot(u16)`; `InstanceData { class_id: ClassId, slots: Box<[JavaValue]> }` (`O(1)` direct slice indexing) |
| **Static Fields** | `HashMap<String, JavaValue>` on `ClassLoader` | `ResolvedClass::static_slots: Vec<JavaValue>` indexed by `StaticSlot(u16)` |
| **Decoded Bytecode** | `Instruction` (`> 48 B`, owns `String`, `Vec`) | `CompactOp` (`16 B` `Copy` enum referencing `SymbolId`, `FieldRefId(u32)`, `MethodRefId(u32)`, and side-table `SwitchTableId(u16)`) |
| **Audio Tick** | Per-tick `Vec<f32>` allocation in `tick()` | Pre-allocated scratch slice `audio_mix_buf: Vec<f32>` reused across ticks; skipped entirely when `players` and `tones` are idle |
| **2D / 3D Blit** | Scalar pixel loops | `core::arch::wasm32::v128` SIMD128 alpha-over & scanline depth/UV interpolation (`#[cfg(target_feature = "simd128")]` + scalar portable fallback ensuring identical rounding) |

---

## 5. `J2SS` SaveState & Rewind Contract (`INV-J2SS-DETERMINISM`)

### 5.1 Binary Envelope (`J2SS v2`)
```text
Offset  Size  Field
0x00    4 B   Magic: b"J2SS"
0x04    4 B   Uncompressed byte length (little-endian u32, max 128 MiB)
0x08    N B   DEFLATE payload (miniz_oxide level 6; deterministic framing)
```
- **Validation**: `import_savestate` MUST reject truncated headers (`< 8 B`), bad magic, `uncompressed_len > MAX_SAVESTATE_UNCOMPRESSED (128 MiB)`, corrupt DEFLATE streams, unknown `version`, or out-of-bounds `ObjectId` / `pc` indices with `Err(String)` — `0` panics.
- **Rewind Ring Buffer (Stage 5)**: `RewindBuffer` stores keyframe `J2SS` snapshots every `60` ticks (`1.0 s`) + compact input log (`(tick, event)`), bounding memory for a full 10-second rewind window to `< 4 MiB`.
