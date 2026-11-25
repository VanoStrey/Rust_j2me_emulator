# 00. Omega Vision, Scope & Anti-Stub Engineering Charter

> **Status**: Canonical Specification (Single Source of Truth)  
> **Updated**: 2026-11-25  
> **Scope**: `Rust_j2me_emulator` (`crates/j2me-core`, `crates/j2me-stdlib`, `crates/j2me-wasm`, `crates/j2me-cli`) & `j2me_market` WASM Portal Bridge

---

## 1. Definition of Done: "Point Omega" (`OMEGA-1..OMEGA-5`)

Development of the Rust J2ME emulator reaches **Point Omega** when the server-side Cloud FreeJ2ME fallback in `j2me_market` can be permanently deleted (`0% server fallback`), and all five measurable closure criteria hold simultaneously:

| Criterion ID | Domain | Measurable Acceptance Contract | Verification Gate |
|---|---|---|---|
| **`OMEGA-1`** | **Empirical Corpus Closure** | **1.** `>= 99.0%` of the `j2me_market` ROM archive (`7,314` `.jar` files on disk across `roms/Games/` and `roms/raw/`, `7,543` catalog entries) pass strict batch execution in `j2me-cli --release` without host panic, deadlocked/terminated live threads, blank framebuffer, or uncaught guest exceptions.<br>**2.** **Golden 100** representative titles spanning every commercial engine family (*Gameloft 2D/3D, Fishlabs ABYSS M3G, MascotCapsule v3, Digital Chocolate, EA Mobile, Rovio, Herocraft, Qplaze, HandyGames, id Software RPG*) pass deterministic Level-1 gameplay replays with causal input proof (`FrameHash_Input != FrameHash_Idle`), `SSIM >= 0.98` vs reference oracle, and non-silent valid PCM audio spectrum. | `G-07`, `G-08` |
| **`OMEGA-2`** | **Honest Spec Completeness (`strict_mode = true`)** | **1.** `strict_mode = true` is the sole execution mode: zero fabricated classes in `Class.forName` (must throw `ClassNotFoundException` for unknown vendor classes), exact `Class.isInstance` / `isAssignableFrom` type checks, zero silent `Instruction::Nop` substitution on invalid opcodes, and zero null-reference or uncaught-exception "Auto-Healing".<br>**2.** Complete **Sony Ericsson JP-8 + Nokia S40/S60** profile: 100% CLDC 1.1 (`java.lang`, `java.io`, `java.util`, `java.lang.ref.WeakReference`, IEEE-754 float/double, atomic `<clinit>`, priority-aware monitors), full MIDP 2.0 (`Canvas`, `GameCanvas`, `Form`, `List`, `TextBox`, `Alert`, `ChoiceGroup`, `DateField`, `CustomItem`, proportional Latin/Cyrillic fonts), full `com.nokia.mid.ui` (`FullCanvas`, all `DirectGraphics` pixel formats, `DeviceControl`) + `Siemens`/`Motorola` adapters, full **JSR-184 M3G 1.1** (`.m3g` binary loader + scene graph + near-plane clipping + bilinear filtering), full **MascotCapsule Micro3D v3** (`.mbac`/`.mtra`/color-key textures + `Figure`/`ActionTable`/`Effect3D`/`FigureLayout`/`Graphics3D`), full **JSR-135 MMAPI** (compact embedded GM Wavetable/SF2 synth, PCM/IMA-ADPCM WAV, MP3, AMR-NB, `ToneControl`), sandboxed **JSR-75 (`FileConnection`)**, and optional WebSocket GCF tunnel (`Connector`). | `G-01`, `G-05`, `G-06` |
| **`OMEGA-3`** | **Zero-Panic, Zero-Leak & Bitwise Determinism** | **1.** `0` host/WASM panics (`panic = "abort"`) across arbitrary malformed/fuzzed `.jar`, `.class`, `.png`, `.jpeg`, `.m3g`, `.mbac`, RMS, and `J2SS` inputs (`0` unchecked `.unwrap()`/`.expect()` on guest-controlled paths).<br>**2.** Continuous 72-hour soak within a fixed `8–16 MiB` guest heap ceiling: exact GC reclaims all unreachable heap slots, unreferenced interned strings in `Heap::string_pool`, and dead native peers in `VmContext`, while strictly preserving live `TimerTask`, `CommandListener`, `CallSerially`, and active `Player` callbacks.<br>**3.** Bitwise-identical RGBA framebuffer hash and `J2SS` snapshot payload at tick `10,000` for any deterministic `.jar` + input script across `aarch64`, `x86_64`, and `wasm32-unknown-unknown`. | `G-02`, `G-03`, `G-04`, `G-06` |
| **`OMEGA-4`** | **Zero-Alloc Hot Path & Binary Budget** | **1.** `0` heap allocations per executed instruction and per steady-state frame: interned `SymbolId(u32)` and flat `FieldSlot(u16)` array indexing instead of `HashMap<String, JavaValue>` and `format!`, compact `Copy` bytecode instructions without owned `String`, incremental `ClassLoader` caches, and pre-allocated audio scratch buffers.<br>**2.** WASM `simd128` acceleration in 2D blitting and 3D scanline rasterization; heavy 3D frame time `< 2.0 ms`; event-driven `next_wake_ms()` timer sleep (`~0%` idle CPU); Brotli-compressed `j2me_wasm.wasm.br < 500 KB`. | `G-05`, Perf Bench |
| **`OMEGA-5`** | **Hardware Authenticity & Portal Unification** | **1.** Authentic device profiles (resolution, softbar geometry, Nokia/SE keycodes, system properties, target FPS pacing).<br>**2.** Ring buffer of delta/compact `J2SS` snapshots enabling **10-second instant Rewind**, glitch-free `AudioWorklet` pipeline, and full `j2me_market` integration (`emu_load_jad`, `detect_jar_profile`, `emu_evaluate_observability`, `emu_set_sound`, and unified JSON/binary RMS persistence between `j2me_wasm.js` and `cookie_rms.js`). | `G-04`, `G-08` |

---

## 2. Target Hardware Device Profiles

Every MIDlet executes against an explicit, deterministic `DeviceProfile` (auto-selected by `jar::resolution_detector` from JAD/Manifest/asset heuristics or explicitly chosen by the user):

| Profile ID | Reference Handset | Screen (`W×H`) | Non-FullCanvas Softbar | Keycode Layout | System Properties (`microedition.*`) | Default Cadence |
|---|---|---:|---:|---|---|---:|
| `SE_K800I` *(240×320 Default)* | Sony Ericsson K800i (JP-7/JP-8) | `240×320` | `24 px` (`canvas_h = 296`) | MIDP + Nokia (`-6`/`-7` softkeys, `-5` fire) | `MIDP-2.0`, `CLDC-1.1`, `m3g=1.1`, `mascotv3`, `jsr75=1.0`, `locale=ru-RU`, `encoding=UTF-8` | `60 FPS` |
| `NOKIA_N95` | Nokia N95 (S60v3 FP1) | `240×320` | `24 px` (`canvas_h = 296`) | S60 (`-6`/`-7` softkeys, `-5` select, `-8` clear) | `MIDP-2.0`, `CLDC-1.1`, `com.nokia.mid.ui.version=1.4`, `m3g=1.1`, `jsr135=1.1` | `60 FPS` |
| `NOKIA_6230I` | Nokia 6230i (S40v2) | `208×208` | `20 px` (`canvas_h = 188`) | S40 (`-6`/`-7` softkeys) | `MIDP-2.0`, `CLDC-1.1`, `Nokia6230i/3.40` | `30 FPS` |
| `SE_K750I` | Sony Ericsson K750i / W800i | `176×220` | `20 px` (`canvas_h = 200`) | SE JP-5 (`-6`/`-7` softkeys) | `MIDP-2.0`, `CLDC-1.1`, `m3g=1.0`, `mascotv3` | `30 FPS` |
| `NOKIA_6600` | Nokia 6600 / N-Gage (S60v2) | `176×208` | `20 px` (`canvas_h = 188`) | S60 (`-6`/`-7` softkeys) | `MIDP-2.0`, `CLDC-1.0`, `Nokia6600/4.09.1` | `30 FPS` |
| `NOKIA_7210` | Nokia 7210 / 3510i (S40v1) | `128×128` | `16 px` (`canvas_h = 112`) | S40 (`-6`/`-7` softkeys) | `MIDP-1.0`, `CLDC-1.0`, `Nokia7210/4.18` | `20 FPS` |
| `SE_T610` | Sony Ericsson T610 / K500i | `128×160` | `18 px` (`canvas_h = 142`) | SE (`-6`/`-7` softkeys) | `MIDP-2.0`, `CLDC-1.1`, `mascotv3` | `25 FPS` |
| `NOKIA_5800` | Nokia 5800 XpressMusic (S60v5 Touch) | `360×640` | `0 px` (Touch / OSD) | Pointer events (`hasPointerEvents = true`) + virtual bar | `MIDP-2.1`, `CLDC-1.1`, `m3g=1.1` | `60 FPS` |

> **Single Softbar Source-of-Truth (`REQ-UI-SOFTBAR`)**: Softbar height MUST come solely from `VmContext::softkey_bar_height()` (derived from the active `DeviceProfile`, defaulting to `24 px` on `>= 240×320` and `20 px` on smaller screens). Hardcoded `20` vs `22` vs `24` discrepancies across `emulator.rs`, `context.rs`, `native_bridge.rs`, and `j2me-wasm` are strictly prohibited.

---

## 3. Anti-Stub & Honest Failure Policy

Commercial J2ME titles routinely probe optional APIs at startup via:
```java
try {
    Class.forName("com.motorola.funlight.FunLight");
    useMotorolaLights = true;
} catch (ClassNotFoundException e) {
    useMotorolaLights = false; // clean MIDP fallback!
}
```
Fabricating fake `Class` objects in `Class.forName`, returning hardcoded `true` in `Class.isInstance`, or silently replacing unimplemented native calls with dummy object allocations **tricks games into entering broken vendor-specific code paths** instead of using their tested standard MIDP 2.0 fallback.

Therefore, the Omega architecture enforces four non-negotiable rules:
1. **`REQ-STRICT-CLASS-PROBE`**: `Class.forName(name)` MUST succeed if and only if `name` exists in the loaded `.jar` archive OR in the explicit registry of implemented platform classes (`ClassLoader::is_registered_platform_class`). Otherwise it MUST throw a genuine `java.lang.ClassNotFoundException`.
2. **`REQ-STRICT-TYPE-CHECK`**: `Class.isInstance(obj)` and `Class.isAssignableFrom(cls)` MUST evaluate actual runtime hierarchy (`ClassLoader::is_instance_of`) including array covariance and interfaces.
3. **`REQ-NO-SILENT-NOP`**: Unknown bytecode opcodes or corrupt constant-pool indices MUST surface deterministic VM/Verifier errors (`java.lang.VerifyError` / `VirtualMachineError`), never `Instruction::Nop`.
4. **`REQ-NO-FAKE-GAMEPLAY`**: No compatibility status may be upgraded to `PROVEN GAMEPLAY` unless backed by an automated scenario with a negative control (`inputs: []`) proving causal input state divergence inside interactive gameplay (see `docs/03_VERIFICATION_GATES_AND_ORACLE.md`).

---

## 4. Canonical Documentation Topology

| Document | Role |
|---|---|
| `AGENTS.md` | Fast file-to-feature navigation map, sacred invariants, and C-ABI dictionary for AI/human engineers. |
| `docs/00_OMEGA_VISION_AND_SCOPE.md` | This charter: `OMEGA-1..5` criteria, hardware profiles, and anti-stub policy. |
| `docs/01_SPEC_COMPLIANCE_MATRIX.md` | Auto-generated class/method/ABI/VM telemetry matrix (`scripts/generate_spec_matrix.py`). |
| `docs/02_VM_MEMORY_AND_HOTPATH_SPEC.md` | Technical specification for panic-free interpreter, exact GC + weak native peers, `<clinit>`, monitors, `SymbolId`/`FieldSlot`, and `J2SS`. |
| `docs/03_VERIFICATION_GATES_AND_ORACLE.md` | Automated gates `G-01..G-08`, fuzzing contracts, determinism oracle, and `PROVEN GAMEPLAY` rules. |
| `docs/04_REVERSE_ROADMAP_AND_BACKLOG.md` | Working-backwards execution plan (`Stage 1` -> `Stage 5`) with defect-to-file-to-gate traceability. |
| `docs/independent_verification/` | Pre-Omega adversarial audit baseline (`00_FINAL_VERDICT.md`..`08_CORRECTIVE_ACTIONS.md`). |
| `docs/archive/` | Superseded historical milestone reports (preserved with `HISTORICAL / SUPERSEDED` banners). |
