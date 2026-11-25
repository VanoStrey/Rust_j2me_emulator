# 04. Working-Backwards Roadmap & Executable Defect Backlog

> **Status**: Canonical Execution Plan  
> **Updated**: 2026-11-25  
> **Methodology**: Designed backwards from Point Omega (`Stage 5 -> Stage 1`), executed strictly bottom-up (`Stage 1 -> Stage 5`) via `Spec -> Failing Test -> Implementation -> Empirical Verification -> Doc Sync`.

---

## 1. Reverse Dependency Graph (Working Backwards)

```mermaid
flowchart TD
    S5["Stage 5: Corpus Closure & Portal Unification\n99% of 7,314 ROMs, Golden 100 Replays, 10s Rewind,\nDevice Profiles, 0% Cloud FreeJ2ME Fallback"]
    S4["Stage 4: Full 3D, Authentic Media & Peripherals\nM3G .m3g Loader + Full Pipeline, MascotCapsule v3,\nGM Wavetable/SF2 + IMA-ADPCM, Proportional Fonts, CustomItem, JSR-75"]
    S3["Stage 3: Zero-Alloc Hot Path & SIMD128\nSymbolId(u32) + FieldSlot(u16), Copy Bytecode,\nIncremental ClassLoader, Zero-Alloc Audio, WASM SIMD128, Event Sleep"]
    S2["Stage 2: Honest JVM Specification (strict_mode = true)\nHonest Class.forName / isInstance, Atomic <clinit>,\nHonest Monitors & Priorities, Unified Softbar, WASM Timers"]
    S1["Stage 1: Zero-Panic & Zero-Leak Foundation\n0 .unwrap() in Interpreter, Exact GC + Weak Native Peers,\nString Pool Sweep + Byte Budget, WASM C-ABI Guards + emu_set_sound"]

    S5 -->|Requires| S4
    S4 -->|Requires| S3
    S3 -->|Requires| S2
    S2 -->|Requires| S1
```

---

## 2. Stage-by-Stage Defect & Feature Backlog (Bottom-Up Execution)

### Stage 1 — Zero-Panic & Zero-Leak Foundation *(Immediate Execution)*

| ID | Defect / Requirement | Target Files & Baseline Lines | Verification Test & Gate | Status |
|---|---|---|---|---|
| **`STG1-GC-01`** | **Unconditional Native Peer Pinning**: `force_gc` pushes all keys of `lists`, `text_boxes`, `forms`, `string_items`, `tiled_layers`, `sprites`, `dates`, `volume_controls`, `player_volume_controls`, `m3g_children`, `message_digests`, `layer_managers`, and stopped `players` into `roots` prior to `GarbageCollector::collect`, turning `.retain(...)` into dead code and leaking all transient objects. | `crates/j2me-stdlib/src/emulator.rs` (`L1130–L1277`), `crates/j2me-core/src/gc/mod.rs`, `crates/j2me-core/src/heap/object.rs` | `tests/gc_native_memory.rs`: 50-cycle transient `Sprite`/`Form`/`List`/`Date`/`Group` soak -> `0` retained dead objects (`G-03`) | `TODO` |
| **`STG1-GC-02`** | **Missing Live Callback Roots & Conditional Native Edges**: `displayable_commands` (`CommandListener` + `Command`s), `ui_queue` (`callSerially` runnables), and active scheduled `TimerTask`s in `timers` are unrooted or untraced during GC, risking premature collection of live callbacks. | `crates/j2me-stdlib/src/emulator.rs`, `crates/j2me-stdlib/src/ui.rs`, `crates/j2me-stdlib/src/timer.rs` | `tests/gc_native_memory.rs`: `CommandListener`, `TimerTask`, and `callSerially` survive `force_gc()` while dead `Displayable` commands are purged (`G-03`) | `TODO` |
| **`STG1-GC-03`** | **Immortal `Heap::string_pool` & Missing Byte Budget**: `Heap::collect_garbage` unconditionally roots `self.string_pool.values()` (`object.rs:389`), leaking every transient string; GC trigger (`emulator.rs:1035`) counts only `live_objects()`, ignoring multi-megabyte `Image` / `byte[]` allocations. | `crates/j2me-core/src/heap/object.rs` (`L92–L98`, `L381–L426`), `crates/j2me-stdlib/src/emulator.rs` (`L1035–L1039`) | `tests/gc_native_memory.rs`: 10,000 transient strings + large `Image`/`byte[]` loops stay bounded under byte watermark (`G-03`) | `TODO` |
| **`STG1-VM-01`** | **Guest-Path `.unwrap()` under `panic = "abort"`**: `interpreter.rs` contains `104` `.unwrap()` sites on `pop_int`/`pop_long`/`pop_float`/`pop_double`/`pop_ref` and `call_stack.last()/pop()`. | `crates/j2me-core/src/vm/interpreter.rs` (`L48–L1624`, `L2123`), `crates/j2me-core/src/vm/frame.rs` | Static `0` `.unwrap()` gate in `agent_check.sh` + empty-stack / malformed bytecode regression tests (`G-02`) | `TODO` |
| **`STG1-WASM-01`** | **Unvalidated Raw Pointers & Missing WASM Exports**: `emu_read_audio_samples` (`lib.rs:305`) and `emu_get_audio_stats` (`lib.rs:712`) dereference raw pointers without `validate_mut_slice` / `is_valid_memory_range`; `emu_get_instructions_executed` (`lib.rs:534`) sums only live threads instead of cumulative scheduler instructions; `emu_set_sound` export is missing. | `crates/j2me-wasm/src/lib.rs`, `crates/j2me-core/src/threads/scheduler.rs`, `crates/j2me-stdlib/src/emulator.rs` | `crates/j2me-wasm/src/lib.rs` unit tests for OOB/unaligned/null pointers, cumulative instruction counter across terminated threads, and `emu_set_sound` (`G-04`) | `TODO` |

---

### Stage 2 — Honest JVM Specification (`strict_mode = true`)

| ID | Defect / Requirement | Target Files & Baseline Lines | Verification Test & Gate | Status |
|---|---|---|---|---|
| **`STG2-JVM-01`** | **Honest `Class.forName`, `Class.isInstance`, & `isAssignableFrom`**: Throw genuine `ClassNotFoundException` for unknown vendor classes instead of fabricating `Class` objects (`native_bridge.rs:632–639`); evaluate real runtime type hierarchy in `Class.isInstance` (`native_bridge.rs:695–697`); remove universal fake object fabrication under `strict_mode = true` (`native_bridge.rs:11483–11551`, default `strict_mode = true`). | `crates/j2me-stdlib/src/bridge/native_bridge.rs`, `crates/j2me-core/src/vm/class_loader.rs`, `crates/j2me-stdlib/src/bridge/context.rs` | Unit & MIDlet feature-probe tests verifying `catch (ClassNotFoundException)` fallback activation (`G-01`, `G-05`) | `TODO` |
| **`STG2-JVM-02`** | **Explicit Bytecode/CP Verification Errors**: Replace silent `Instruction::Nop` on unknown opcodes and `""` on corrupt CP indices with deterministic VM/Verifier errors. | `crates/j2me-core/src/vm/instruction.rs` (`L715–L840`), `crates/j2me-core/src/classfile/constant_pool.rs` | Malformed opcode & CP index negative tests (`G-02`) | `TODO` |
| **`STG2-JVM-03`** | **Atomic `<clinit>` Protocol**: Replace premature `mark_initialized` before `<clinit>` execution (`interpreter.rs:1826`) with `ClassInitState::{Uninitialized, BeingInitialized(ThreadId), Initialized, Erroneous}` and cross-thread wait gating. | `crates/j2me-core/src/vm/class_loader.rs`, `crates/j2me-core/src/vm/interpreter.rs`, `crates/j2me-core/src/threads/scheduler.rs` | Multi-thread `<clinit>` race & exception tests (`G-05`) | `TODO` |
| **`STG2-JVM-04`** | **Honest Monitors & Thread Priorities**: Remove destructive `break_deadlocks` (`scheduler.rs:245–261`) that steals monitor ownership; enforce `Thread.getPriority`/`setPriority` scheduling. | `crates/j2me-core/src/threads/scheduler.rs`, `crates/j2me-core/src/threads/green_thread.rs` | Contended monitor mutual-exclusion & priority ordering tests (`G-05`) | `TODO` |
| **`STG2-UI-01`** | **Unified Softbar Geometry & WASM Subsystem Timers**: Unify softbar height (`20` vs `22` vs `24` px) via `VmContext::softkey_bar_height()`; provide monotonic WASM timing counters (`delta_ms` / host perf hook) instead of returning `0` on `wasm32`. | `crates/j2me-stdlib/src/emulator.rs` (`L1314`, `L1456`), `crates/j2me-stdlib/src/bridge/context.rs`, `crates/j2me-stdlib/src/bridge/native_bridge.rs` (`L321`, `L4700`, `L4799`), `crates/j2me-wasm/src/lib.rs` (`L854`) | Canvas/List geometry parity test + WASM telemetry check (`G-05`) | `TODO` |

---

### Stage 3 — Zero-Alloc VM Hot Path & SIMD128

| ID | Defect / Requirement | Target Files | Verification Test & Gate | Status |
|---|---|---|---|---|
| **`STG3-PERF-01`** | **Interned `SymbolId(u32)` & Flat `FieldSlot(u16)` Layout**: Replace `InstanceData::fields: HashMap<String, JavaValue>` and `3× format!` in `Heap::get_field` with `SymbolTable` and per-class flat slot vectors. | `crates/j2me-core/src/heap/object.rs`, `crates/j2me-core/src/vm/class_loader.rs`, `crates/j2me-core/src/vm/interpreter.rs` | Allocation-counter benchmark: `0` heap allocs in 100k field ops + `J2SS` roundtrip (`G-05`, `G-06`) | `TODO` |
| **`STG3-PERF-02`** | **Compact `Copy` Bytecode & Incremental `ClassLoader` Caches**: Remove owned `String` from hot `Instruction` enum; replace full cache wipes in `ClassLoader::define_class` with incremental invalidation. | `crates/j2me-core/src/vm/instruction.rs`, `crates/j2me-core/src/vm/class_loader.rs` | `size_of::<CompactOp>() <= 16` static assert + benchmark (`G-05`) | `TODO` |
| **`STG3-PERF-03`** | **Zero-Alloc Idle Audio, WASM `simd128` Blitter, & Event-Driven Sleep**: Reuse pre-allocated audio scratch buffer in `J2meEmulator::tick`; vectorize 2D/3D scanlines with `wasm32::v128`; expose `emu_next_wake_ms()` for idle sleep. | `crates/j2me-stdlib/src/emulator.rs`, `crates/j2me-stdlib/src/midp/lcdui/graphics.rs`, `crates/j2me-stdlib/src/m3d/mod.rs`, `crates/j2me-wasm/src/lib.rs` | 3D frame `< 2 ms`, bitwise SIMD==scalar parity (`G-06`) | `TODO` |

---

### Stage 4 — Complete 3D, Authentic Media & Peripherals

| ID | Defect / Requirement | Target Files | Verification Test & Gate | Status |
|---|---|---|---|---|
| **`STG4-3D-01`** | **Full JSR-184 (M3G 1.1) Binary `.m3g` Loader & Pipeline**: Parse `.m3g` streams (zlib sections, object table) in `Loader.load`; implement `SkinnedMesh`, `MorphingMesh`, `Sprite3D`, `AnimationController`/`Track`/`KeyframeSequence`, `Light`, `Material`, `Fog`, `CompositingMode`, near-plane triangle clipping, and bilinear texture filtering. | `crates/j2me-stdlib/src/m3d/`, `crates/j2me-stdlib/src/bridge/native_bridge.rs` | Real `.m3g` asset scene render & near-plane clip tests (`G-01`, `G-06`) | `TODO` |
| **`STG4-3D-02`** | **Full MascotCapsule Micro3D v3**: Implement `.mbac` (`Figure`), `.mtra` (`ActionTable`), BMP/color-key `Texture`, `FigureLayout`, `Effect3D`, `Light`, and `Graphics3D.renderFigure`/`renderPrimitives`. | `crates/j2me-stdlib/src/m3d/`, `crates/j2me-stdlib/src/bridge/native_bridge.rs` | `.mbac`/`.mtra` skeletal posture & primitive rasterization tests (`G-01`, `G-06`) | `TODO` |
| **`STG4-MEDIA-01`** | **Embedded GM Wavetable/SF2 Synth & IMA-ADPCM WAV**: Upgrade `MidiSynthesizer` with compact embedded General MIDI wavetable + ADSR envelopes + percussion bank; add IMA-ADPCM WAV decoding. | `crates/j2me-stdlib/src/media/midi.rs`, `crates/j2me-stdlib/src/media/wav.rs` | Audio spectrum & ADPCM decode fidelity tests (`G-05`) | `TODO` |
| **`STG4-UI-IO-01`** | **Proportional Fonts, Complete LCDUI Items, JSR-75 & GCF Tunnel**: Proportional Latin + Cyrillic glyph width tables (`Font.charWidth`), `ChoiceGroup`/`DateField`/`CustomItem`/`Spacer`/`Ticker`, in-memory sandboxed `FileConnection` (`JSR-75`), and optional WebSocket `Connector` bridge. | `crates/j2me-stdlib/src/midp/lcdui/font.rs`, `crates/j2me-stdlib/src/bridge/native_bridge.rs` | Font metric width tests, `CustomItem` paint test, `FileConnection` CRUD test (`G-01`, `G-05`) | `TODO` |

---

### Stage 5 — Corpus Closure, Rewind & `j2me_market` Unification

| ID | Defect / Requirement | Target Files | Verification Test & Gate | Status |
|---|---|---|---|---|
| **`STG5-PORTAL-01`** | **`web/index.html` AudioWorklet & Multi-Tick Catchup + `j2me_market` Bridge**: Replace deprecated `createScriptProcessor` in `web/index.html` with `AudioWorklet` + bounded fixed-timestep accumulator; unify `localStorage['j2me_rms_<slug>']` JSON envelope between `j2me_wasm.js` and `cookie_rms.js`; wire `emu_load_jad`, `detect_jar_profile`, `emu_evaluate_observability`, and `emu_set_sound` in `WasmBridge.js`. | `web/index.html`, `/Users/foolvan/Desktop/j2me_market/market_ui/wasm/j2me_wasm.js`, `market_ui/js/emulator/WasmBridge.js`, `market_ui/cookie_rms.js` | Browser CDP verification + RMS cross-reader roundtrip (`G-04`, `G-06`) | `TODO` |
| **`STG5-REWIND-01`** | **Hardware Device Profiles & 10-Second Rewind Ring Buffer**: Expose `DeviceProfile` selection and `emu_rewind_ticks` backed by compact `J2SS` keyframe + input ring buffer. | `crates/j2me-stdlib/src/emulator.rs`, `crates/j2me-wasm/src/lib.rs` | Deterministic 10s rewind state-hash test (`G-06`) | `TODO` |
| **`STG5-OMEGA-01`** | **Golden 100 Causal Replays & `>= 99%` Corpus Closure**: Execute batch audit across all `7,314` ROMs (`>= 99%` pass) + author/verify Golden 100 Level-1 causal gameplay replays (`G-07`, `G-08`), retiring Cloud FreeJ2ME fallback (`0%`). | `crates/j2me-cli/src/market.rs`, `testing/`, `/Users/foolvan/Desktop/j2me_market/` | `G-07` & `G-08` full empirical sign-off | `TODO` |
