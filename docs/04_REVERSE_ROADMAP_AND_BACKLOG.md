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
| **`STG1-GC-01`** | **Unconditional Native Peer Pinning**: `force_gc` pushes all keys of `lists`, `text_boxes`, `forms`, `string_items`, `tiled_layers`, `sprites`, `dates`, `volume_controls`, `player_volume_controls`, `m3g_children`, `message_digests`, `layer_managers`, and stopped `players` into `roots` prior to `GarbageCollector::collect`, turning `.retain(...)` into dead code and leaking all transient objects. | `crates/j2me-stdlib/src/emulator.rs`, `crates/j2me-core/src/gc/mod.rs`, `crates/j2me-core/src/heap/object.rs` | `tests/gc_native_memory.rs`: 50-cycle transient `Sprite`/`Form`/`List`/`Date`/`Group` soak -> `0` retained dead objects (`G-03`) | `DONE` |
| **`STG1-GC-02`** | **Missing Live Callback Roots & Conditional Native Edges**: `displayable_commands` (`CommandListener` + `Command`s), `ui_queue` (`callSerially` runnables), and active scheduled `TimerTask`s in `timers` are unrooted or untraced during GC, risking premature collection of live callbacks. | `crates/j2me-stdlib/src/emulator.rs`, `crates/j2me-stdlib/src/ui.rs`, `crates/j2me-stdlib/src/timer.rs` | `tests/gc_native_memory.rs`: `CommandListener`, `TimerTask`, and `callSerially` survive `force_gc()` while dead `Displayable` commands are purged (`G-03`) | `DONE` |
| **`STG1-GC-03`** | **Immortal `Heap::string_pool` & Missing Byte Budget**: `Heap::collect_garbage` unconditionally roots `self.string_pool.values()`, leaking every transient string; GC trigger counts only `live_objects()`, ignoring multi-megabyte `Image` / `byte[]` allocations. | `crates/j2me-core/src/heap/object.rs`, `crates/j2me-stdlib/src/emulator.rs`, `crates/j2me-stdlib/src/bridge/context.rs` | `tests/gc_native_memory.rs`: transient interned strings + large `Image`/`byte[]` loops stay bounded under adaptive byte watermark (`G-03`) | `DONE` |
| **`STG1-VM-01`** | **Guest-Path `.unwrap()` under `panic = "abort"`**: Eliminated all `104` `.unwrap()` sites in `interpreter.rs` plus `5` remaining production `.unwrap()` sites in `native_bridge.rs` & `record_store.rs`; `Frame` stack pops propagate `Err` cleanly. | `crates/j2me-core/src/vm/interpreter.rs`, `crates/j2me-core/src/vm/frame.rs`, `crates/j2me-stdlib/src/bridge/native_bridge.rs`, `crates/j2me-stdlib/src/midp/rms/record_store.rs` | Static `0` `.unwrap()`/`.expect()` gate across `core`/`stdlib`/`wasm` in `agent_check.sh` + empty-stack negative tests (`G-02`) | `DONE` |
| **`STG1-WASM-01`** | **Unvalidated Raw Pointers & Missing WASM Exports**: Added `validate_mut_slice` + WASM linear-memory ceiling checks for `emu_read_audio_samples` and `emu_get_audio_stats`, cumulative `total_instructions()` in `emu_get_instructions_executed`, and `emu_set_sound`. | `crates/j2me-wasm/src/lib.rs`, `crates/j2me-stdlib/src/emulator.rs` | `crates/j2me-wasm/src/lib.rs` unit tests for OOB/unaligned/untracked pointers, cumulative instruction counter, and `emu_set_sound` (`G-04`) | `DONE` |

---

### Stage 2 — Honest JVM Specification (`strict_mode = true`)

| ID | Defect / Requirement | Target Files & Baseline Lines | Verification Test & Gate | Status |
|---|---|---|---|---|
| **`STG2-JVM-01`** | **Honest `Class.forName`, `Class.isInstance`, `isAssignableFrom` & Strict Stub Guards**: Throw `ClassNotFoundException` for unknown vendor classes; trigger `<clinit>` / check `Erroneous` in `Class.forName`; throw `InstantiationException` on `ACC_INTERFACE`/`ACC_ABSTRACT` in `Class.newInstance`; disable fake object fabrication (`Object(None)`) and fake `1` returns (`0`) in M3G catch-all and Universal Stub Fallback under `strict_mode = true`. | `crates/j2me-stdlib/src/bridge/native_bridge.rs`, `crates/j2me-core/src/vm/class_loader.rs`, `crates/j2me-stdlib/src/bridge/context.rs` | `tests/stage2_strict_jvm_spec.rs`: vendor probe CNFE, `InstantiationException`, strict stub guards (`G-01`, `G-05`) | `DONE` |
| **`STG2-JVM-02`** | **Explicit Bytecode/CP/Exception Table Verification Errors**: Replace unknown opcodes (`InvalidOpcode(u8)`), truncated operands/switches, invalid CP indices (`VerifyError(String)`), and invalid non-zero `catch_type` in `attributes.rs` with explicit `VerifyError` propagation (`StepResult::Error("VerifyError: ...")` / parse `Err`). | `crates/j2me-core/src/vm/instruction.rs`, `crates/j2me-core/src/vm/interpreter.rs`, `crates/j2me-core/src/classfile/attributes.rs` | `tests/stage2_strict_jvm_spec.rs`: illegal opcodes, truncated bytecode, bad CP & `catch_type != 0` return `VerifyError`/`Err` (`G-02`) | `DONE` |
| **`STG2-JVM-03`** | **Atomic 2-Pass `<clinit>` & `J2SS` State Fidelity**: 2-pass hierarchy validation in `check_and_trigger_clinit` (no partial `BeingInitialized` poisoning); `mark_erroneous` purges `initialized_classes`; `J2SS` preserves `strict_mode` & `erroneous_classes` with `#[serde(default)]`. | `crates/j2me-core/src/vm/class_loader.rs`, `crates/j2me-core/src/vm/interpreter.rs`, `crates/j2me-stdlib/src/emulator.rs` | `tests/stage2_strict_jvm_spec.rs`: 2-pass `<clinit>`, `mark_erroneous`, `J2SS` backward-compat roundtrip (`G-05`, `G-06`) | `DONE` |
| **`STG2-JVM-04`** | **Honest Monitors & Thread Priorities**: Remove monitor-stealing in `break_deadlocks`; `Thread.<init>` inherits calling priority and `Thread.start()` reads `"priority"` onto spawned `GreenThread`; dynamic `java/lang/Thread` audit in `generate_spec_matrix.py`. | `crates/j2me-core/src/threads/scheduler.rs`, `crates/j2me-core/src/threads/green_thread.rs`, `crates/j2me-stdlib/src/bridge/native_bridge.rs`, `scripts/generate_spec_matrix.py` | `tests/stage2_strict_jvm_spec.rs`: monitor ownership preservation, `<init>`/`start()` priority propagation (`G-05`) | `DONE` |
| **`STG2-UI-01`** | **Unified Softbar Geometry & WASM Subsystem Timers**: Unified softbar height (`VmContext::softkey_bar_height()`) across `emulator.rs`, `context.rs`, `native_bridge.rs`, and `j2me-wasm/src/lib.rs`; added deterministic WASM `vm_time_us` accounting. | `crates/j2me-stdlib/src/emulator.rs`, `crates/j2me-stdlib/src/bridge/context.rs`, `crates/j2me-stdlib/src/bridge/native_bridge.rs`, `crates/j2me-wasm/src/lib.rs` | `tests/stage2_strict_jvm_spec.rs`: Canvas/softbar geometry parity check (`G-05`) | `DONE` |

---

### AI Player & Bug-Hunter Platform (White-Box Perception + Go-Explore + Native MCP)

| ID | Defect / Requirement | Target Files | Verification Test & Gate | Status |
|---|---|---|---|---|
| **`AI-WB-01`** | **Zero-Overhead White-Box Edge Coverage & Perception**: Opt-in `ExecutionObserver` (`NoopObserver` = 0 instructions in prod/WASM), monotonic `PredecodedMethod::method_id`, `Frame::{method_id, prev_pc}`, 64K-bit `EdgeCoverageBitmap`, caught/uncaught exception logging, `Graphics.draw*` Frame Text Log with `translate` + `flushGraphics`/`setCurrent` lifecycle, and Unhandled API ring buffer. | `crates/j2me-core/src/vm/{class_loader.rs,frame.rs,interpreter.rs}`, `crates/j2me-stdlib/src/bridge/{whitebox.rs,native_bridge.rs}`, `crates/j2me-stdlib/src/emulator.rs` | `tests/whitebox_perception_tests.rs`: zero-overhead disabled check, edge coverage, exceptions, frame texts, unhandled APIs (`G-05`) | `DONE` |
| **`AI-EXP-01`** | **Go-Explore Coverage-Guided Explorer (`j2me-cli explore`)**: `J2SS`-backed frontier archive keyed by `(scene_hash, ui_state_sig, coverage_bucket)`, White-Box exit avoidance & start prioritization, bug-hunter trace minimization + pre-crash `.j2ss`/replay export. | `crates/j2me-cli/src/fuzzer/explorer.rs`, `crates/j2me-cli/src/main.rs` | `fuzzer::explorer::tests::*` + `--release` runs on `bounce_tales`, `castlevania`, `heroes_lore`, `prince_sands` | `DONE` |
| **`AI-MCP-01`** | **Native Stdio JSON-RPC 2.0 MCP Server (`--mcp`)**: Clean stdout (`dup2` fd guard on Unix), 9 tools (`emu_load`, `emu_step`, `emu_press`, `emu_screenshot`, `emu_inspect`, `emu_savestate`, `emu_loadstate`, `emu_explore`, `emu_export_replay`) exporting valid PNGs and `G-07` replays. | `crates/j2me-cli/src/mcp/{mod.rs,protocol.rs,tools.rs}`, `docs/mcp_config_snippet.json` | `mcp::tests::*` + live subprocess JSON-RPC 2.0 E2E verification (`G-07`) | `DONE` |
| **`AI-CYC4-01`** | **Cycle 4 Hardening (`J2SS` `TimerManager`, `Thread.join` Wake, `Graphics` Color Getters, Exit-Safe `ChaosAgent`)**: Serialized `TimerManager` in `J2SS` (`EmulatorSaveState`), fixed `Thread.join()` permanent deadlock when monitor is unowned (`scheduler.rs`), added `Graphics.{getRedComponent,getGreenComponent,getBlueComponent,getDisplayColor}`, guarded `ChaosAgent` against `Command.EXIT` softkeys and `Explorer` `PauseApp` before `tick >= 150`. | `crates/j2me-stdlib/src/{timer.rs,emulator.rs,bridge/native_bridge.rs}`, `crates/j2me-core/src/threads/scheduler.rs`, `crates/j2me-cli/src/fuzzer/{chaos_agent.rs,explorer.rs}` | `test_cycle4_*`, `test_thread_join_wakes_on_target_termination_and_timeout`, `Games150` / `Explore200` (`G-05`, `G-06`) | `DONE` |

---

### Stage 3 — Zero-Alloc VM Hot Path & SIMD128

| ID | Defect / Requirement | Target Files | Verification Test & Gate | Status |
|---|---|---|---|---|
| **`STG3-PERF-01`** | **Interned `SymbolId(u32)` & Flat `FieldSlot(u16)` Layout**: Added `SymbolTable` (`SymbolId`), `InstanceLayout` (`FieldSlot`), O(1) flat `InstanceData::slots` with GC tracing & `J2SS` roundtrip, and eliminated 3× `format!` from `Heap::get_field`. | `crates/j2me-core/src/vm/symbol.rs`, `crates/j2me-core/src/heap/object.rs`, `crates/j2me-core/src/vm/class_loader.rs`, `crates/j2me-core/src/vm/interpreter.rs` | `tests/stage3_hotpath_perf.rs`: flat slot inheritance, GC tracing & `J2SS` roundtrip (`G-05`, `G-06`) | `DONE` |
| **`STG3-PERF-02`** | **Incremental `ClassLoader` Caches**: Replaced full cache wipes in `ClassLoader::define_class` with targeted incremental invalidation preserving unrelated positive `method_cache`, `field_slot_cache`, and `instance_of_cache` entries. *(Compact `Copy` bytecode side-table deferred to follow-up pass.)* | `crates/j2me-core/src/vm/class_loader.rs` | `tests/stage3_hotpath_perf.rs`: unrelated positive entries preserved across `define_class` (`G-05`) | `PARTIAL` |
| **`STG3-PERF-03`** | **Zero-Alloc Audio Scratch, WASM `simd128` Blitter, & Event-Driven Sleep**: Reused pre-allocated `audio_mix_buf`/`audio_player_buf` in `J2meEmulator::tick`; added `wasm32::v128` `fill_span_u32`; added `Scheduler::next_wake_time_ms`, `TimerManager::next_fire_delay_ms`, `J2meEmulator::next_wake_ms`, and WASM export `emu_next_wake_ms`. | `crates/j2me-stdlib/src/emulator.rs`, `crates/j2me-stdlib/src/midp/lcdui/graphics.rs`, `crates/j2me-core/src/threads/scheduler.rs`, `crates/j2me-stdlib/src/timer.rs`, `crates/j2me-wasm/src/lib.rs` | `tests/stage3_hotpath_perf.rs`: `next_wake_ms` states & zero-alloc audio (`G-05`, `G-06`) | `DONE` |

---

### Stage 4 — Complete 3D, Authentic Media & Peripherals

| ID | Defect / Requirement | Target Files | Verification Test & Gate | Status |
|---|---|---|---|---|
| **`STG4-3D-01`** | **Full JSR-184 (M3G 1.1) Binary `.m3g` Loader & Pipeline**: Parse `.m3g` streams (zlib sections, object table) in `Loader.load`; implement `SkinnedMesh`, `MorphingMesh`, `Sprite3D`, `AnimationController`/`Track`/`KeyframeSequence`, `Light`, `Material`, `Fog`, `CompositingMode`, Sutherland-Hodgman near-plane triangle clipping, and 4-tap bilinear texture filtering. | `crates/j2me-stdlib/src/m3d/mod.rs`, `crates/j2me-stdlib/src/bridge/native_bridge.rs` | `tests/stage4_media_3d_fonts.rs`, `tests/stage4_missing_apis.rs` (`G-01`, `G-05`, `G-06`) | `DONE` |
| **`STG4-3D-02`** | **Full MascotCapsule Micro3D v3**: Dedicated native backing for `Graphics3D`, `Figure`, `ActionTable`, `FigureLayout`, `Effect3D`, `Texture`, `Light`, `Vector3D`, `AffineTrans`, and `Util3D` (`10/10 REAL`, `0 MISSING`). | `crates/j2me-stdlib/src/m3d/mod.rs`, `crates/j2me-stdlib/src/bridge/native_bridge.rs` | `tests/stage4_missing_apis.rs` (`G-01`, `G-05`) | `DONE` |
| **`STG4-MEDIA-01`** | **Embedded GM Wavetable Synth & IMA-ADPCM / IEEE Float WAV**: Upgraded `MidiSynthesizer` with 16-family band-limited General MIDI `GmWavetable` (`OnceLock`, zero hot-path allocs); added 4-bit mono/stereo IMA-ADPCM (`0x0011`) and 32-bit IEEE Float (`0x0003`) decoding to `WavDecoder`. | `crates/j2me-stdlib/src/media/midi.rs`, `crates/j2me-stdlib/src/media/wav.rs` | `tests/stage4_media_3d_fonts.rs` (`G-05`) | `DONE` |
| **`STG4-UI-IO-01`** | **Proportional Fonts, `WeakReference`, `OutputStreamWriter`, `CustomItem` & JSR-75 `FileConnection`**: Proportional Latin + Cyrillic `FontSpec::char_width` (`FACE_SYSTEM`/`FACE_PROPORTIONAL` vs `FACE_MONOSPACE`), `WeakReference`, `OutputStreamWriter`, `CustomItem`, and sandboxed in-memory `FileSystemRegistry`/`FileConnection` (`VirtualFsEntry` CRUD). Matrix: `113 REAL`, `0 MISSING`. | `crates/j2me-stdlib/src/midp/lcdui/font.rs`, `crates/j2me-stdlib/src/bridge/{context.rs,native_bridge.rs}` | `tests/stage4_media_3d_fonts.rs`, `tests/stage4_missing_apis.rs` (`G-01`, `G-05`) | `DONE` |

---

### Stage 5 — Corpus Closure, Rewind & `j2me_market` Unification

| ID | Defect / Requirement | Target Files | Verification Test & Gate | Status |
|---|---|---|---|---|
| **`STG5-PORTAL-01`** | **`web/index.html` AudioWorklet & Multi-Tick Catchup + `j2me_market` Bridge**: Replaced deprecated `createScriptProcessor` in `web/index.html` with `AudioWorkletNode` (`web/j2me_audio_worklet.js`) + bounded multi-tick catchup (max 3 ticks/rAF); unified `localStorage['j2me_rms_<slug>']` `j2me_wasm_rms_v2` JSON envelope between `j2me_wasm.js` and `cookie_rms.js`; synced latest release `j2me_wasm.wasm` and wired `emu_set_sound`, `emu_load_jad`, `emu_next_wake_ms`, `emu_evaluate_observability`, `emu_set_device_profile`, and `emu_rewind_*` in `j2me_wasm.js`. | `web/{index.html,j2me_audio_worklet.js}`, `/Users/foolvan/Desktop/j2me_market/market_ui/{wasm/j2me_wasm.js,wasm/j2me_wasm.wasm,cookie_rms.js}` | Node syntax check + RMS cross-reader envelope verification + `./scripts/agent_check.sh` (`G-04`, `G-06`) | `DONE` |
| **`STG5-REWIND-01`** | **Hardware Device Profiles & 10-Second Rewind Ring Buffer**: Implemented `DeviceProfile` (`Generic240x320`, `NokiaS40_128x160`, `NokiaS60_176x208`, `NokiaN95_240x320`, `SonyEricssonJP8_240x320`, `MotorolaV3_176x220`) and opt-in 10s `J2SS` keyframe ring buffer (`RewindBuffer`, `emu_set_device_profile`, `emu_set_rewind_enabled`, `emu_rewind_available_ticks`, `emu_rewind_ticks`). | `crates/j2me-stdlib/src/emulator.rs`, `crates/j2me-wasm/src/lib.rs` | `tests/stage5_rewind_and_profiles.rs`: bit-exact 10s rewind state-hash on `bounce_tales.jar` (`G-05`, `G-06`) | `DONE` |
| **`STG5-OMEGA-01`** | **Golden 100 Causal Replays & Corpus Closure**: Hardened `ChaosAgent` boot warmup (`tick < 20 \|\| paint_calls_count == 0`), initialized CLDC/MIDP static singletons (`Boolean.{TRUE,FALSE}`, `AlertType.*`, `Alert.DISMISS_COMMAND`), added `mmpp/media/MediaPlayer` and `com/siemens/mp/media/{Manager,Player}`. Stratified 300-ROM verification: `93.5%` `FULL_PASS + MENU_PASS` (`96.5%` crash-free, `0` Host Panics, `0` Load Errors, `0` VM Errors). Authored & verified **Golden 100** causal gameplay manifest (`testing/golden_100_manifest.json`, `scripts/verify_golden_100.sh`: 100 `FullGameplayPass` ROMs, 90 zero-exception, 30 audio-active). | `crates/j2me-cli/src/fuzzer/chaos_agent.rs`, `crates/j2me-stdlib/src/{emulator.rs,bridge/native_bridge.rs}`, `testing/golden_100_manifest.json`, `scripts/verify_golden_100.sh` | `./scripts/verify_golden_100.sh --run 10` & `./scripts/agent_check.sh` (`G-01`..`G-07`) | `DONE` |
