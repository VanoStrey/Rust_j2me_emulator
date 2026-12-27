# AGENTS.md — System Topology & Architectural Invariants for AI Agents

> **Audience**: AI Coding Agents (Antigravity / LLM Pair Programmers).  
> **Purpose**: Eliminates token-wasting exploratory file reads. Read this file first to instantly locate the exact file to edit, understand WASM ABI & VM state contracts, and follow the sacred architectural invariants.

---

## 0. MANDATORY FIRST TOOL: SpannerCG Code Graph (Token Economy)

**Before running broad `rg`/`grep` or reading unfamiliar files**, query the live **SpannerCG Omni code graph** (`omni @ localhost:15000`, indexed across BOTH `VanoStrey/Rust_j2me_emulator` and `VanoStrey/j2me_market` — **6,489 nodes · 32,741 edges**, auto-refreshed on `post-commit`):
- **MCP (preferred):** `spannercg_explore` (pass `repo: "VanoStrey/Rust_j2me_emulator"` or `"VanoStrey/j2me_market"`), `spannercg_list_repos`.
- **CLI:**
  ```bash
  spannercg explore "<query>"          # Relevant symbols + source + call paths in one shot
  spannercg callers <symbol>           # Inbound callers (compiler-verified SCIP)
  spannercg impact <symbol> --depth 2  # Blast radius before editing <symbol>
  spannercg affected <file...>         # Tests impacted by modified files
  ```
- **Live uncommitted edits:** use `lsp_*` MCP tools (`lsp_goto_definition`, `lsp_find_references`, `lsp_hover`, diagnostics).
- See Section 4 below for refresh (`./scripts/spannercg_refresh.sh`) and Docker restart commands.

---

## 1. Quick File-to-Feature Topology Map

When asked to modify a feature, go directly to the designated file. Do NOT grep the entire repo:

| User Feature / Area | Markup / UI | Styles / Shaders | Logic / Crate Implementation | Contracts / Types |
|---|---|---|---|---|
| **JVM Bytecode Interpreter (CLDC 1.1) & WASM JIT** | — | — | `crates/j2me-core/src/vm/{interpreter.rs,interpreter_slow.rs,wasm_jit.rs,compact_code.rs}` (`ExecutionObserver`, `NoopObserver`) | `crates/j2me-core/src/vm/instruction.rs`, `crates/j2me-core/src/vm/frame.rs` (`method_id`, `prev_pc`) |
| **ClassFile Parser & Modified UTF-8** | — | — | `crates/j2me-core/src/classfile/class_file.rs`, `crates/j2me-core/src/classfile/constant_pool.rs`, `crates/j2me-core/src/classfile/attributes.rs` | `ClassFile`, `ConstantPool`, `MethodInfo`, `FieldInfo` |
| **ClassLoader & Hierarchy (`BUILTIN_SUPERS`)** | — | — | `crates/j2me-core/src/vm/class_loader.rs` (`PredecodedMethod::method_id`, `has_known_class`) | `crates/j2me-core/src/classfile/class_file.rs` |
| **Cooperative Green Threads & Monitors** | — | — | `crates/j2me-core/src/threads/scheduler.rs`, `crates/j2me-core/src/threads/green_thread.rs` | `ThreadId`, `ThreadState`, `MonitorState` |
| **Mark-and-Sweep GC & Heap Object Pool** | — | — | `crates/j2me-core/src/gc/mod.rs`, `crates/j2me-core/src/heap/object.rs` | `crates/j2me-core/src/heap/value.rs` (`ObjectId`, `JavaValue`) |
| **JAR/ZIP & Manifest/JAD Resolution Detector** | — | — | `crates/j2me-core/src/jar/jar_loader.rs`, `crates/j2me-core/src/jar/manifest.rs`, `crates/j2me-core/src/jar/resolution_detector.rs` | `JarArchive`, `Manifest`, `ResolutionProfile` |
| **MIDP 2.0 / Nokia / M3G Native Bridge** | — | — | `crates/j2me-stdlib/src/bridge/{native_bridge.rs,stream_helpers.rs,native_bridge_tests.rs}` + `bridge/dispatch/` (`inline_{lang,io,media,lcdui}.rs`, `cldc_core.rs`, `cldc_lang.rs`, `cldc_util.rs`, `io.rs`, `lcdui.rs`, `lcdui_graphics.rs`, `vendor_media.rs`, `rms_io_extra.rs`, `mascot.rs`, `m3g/{mod,loader,loader_link,material_texture,node_transform,render_pipeline,scene_graph}.rs`) | `crates/j2me-stdlib/src/bridge/context.rs` (`VmContext`) |
| **White-Box Perception & Edge Coverage** | — | — | `crates/j2me-stdlib/src/bridge/whitebox.rs`, `crates/j2me-stdlib/src/emulator/observability.rs` | `WhiteBoxState`, `WhiteBoxSnapshot`, `UiSnapshot`, `EdgeCoverageBitmap` |
| **Emulator Lifecycle, GC, UI & Save-States** | — | — | `crates/j2me-stdlib/src/emulator/mod.rs` (tick/lifecycle), `crates/j2me-stdlib/src/emulator/gc.rs`, `crates/j2me-stdlib/src/emulator/savestate.rs`, `crates/j2me-stdlib/src/emulator/ui_render.rs` | `J2meEmulator`, `EmulatorSaveState` (`J2SS`), `DeviceProfile`, `RewindBuffer` |
| **2D Graphics, Sprites, Fonts & JPEG/PNG** | — | — | `crates/j2me-stdlib/src/midp/lcdui/graphics.rs`, `crates/j2me-stdlib/src/midp/lcdui/image.rs`, `crates/j2me-stdlib/src/midp/lcdui/font.rs`, `crates/j2me-stdlib/src/nokia/direct_graphics.rs` | `Graphics`, `Image`, `PixelBuffer`, `DirectGraphics` |
| **3D Software Engine (JSR-184 M3G & Mascot v3)** | — | — | `crates/j2me-stdlib/src/m3d/{mod.rs,math.rs,rasterizer.rs}` | `SoftwareRenderer3D`, `Mat4`, `Vertex3D`, `MascotUtil3D` |
| **Audio Engine (MIDI / WAV / MP3 / AMR / Tone)** | `web/j2me_audio_worklet.js` | — | `crates/j2me-stdlib/src/media/manager.rs`, `crates/j2me-stdlib/src/media/midi.rs`, `crates/j2me-stdlib/src/media/wav.rs` | `MediaManager`, `AudioRingBuffer`, `MidiSynthesizer`, `WavDecoder` |
| **RecordStore (RMS) Persistence** | — | — | `crates/j2me-stdlib/src/midp/rms/record_store.rs` | `RmsManager`, `RecordStore` |
| **WASM C-ABI Exports & Memory Safety** | `web/index.html`, `web/wasm_imports.js` | — | `crates/j2me-wasm/src/lib.rs` | `WasmState` (`thread_local! RefCell`), `#[no_mangle] extern "C"`, `env.jit_call_i64` |
| **Portal Integration Bridge (External Repo)** | `$J2ME_MARKET_DIR/market_ui/index.html` | — | `$J2ME_MARKET_DIR/market_ui/js/emulator/WasmBridge.js`, `$J2ME_MARKET_DIR/market_ui/wasm/j2me_wasm.js` | `WasmEmulatorProvider`, `window.J2MEWasm` |
| **CLI Harness, Go-Explore, Bench & Triage** | — | — | `crates/j2me-cli/src/main.rs` (`bench`, `explore`, `fuzz`), `crates/j2me-cli/src/util.rs`, `crates/j2me-cli/src/bench.rs`, `crates/j2me-cli/src/market.rs`, `crates/j2me-cli/src/gui_server.rs`, `crates/j2me-cli/src/fuzzer/explorer.rs`, `crates/j2me-cli/src/fuzzer/anomaly_sentinel.rs`, `crates/j2me-cli/src/fuzzer/clustering.rs`, `crates/j2me-cli/src/fuzzer/menu_driver.rs`, `scripts/autonomous/sync_prod_signals.py`, `scripts/autonomous/emu_triage.py`, `scripts/autonomous/anti_cheat_diff.py`, `scripts/autonomous/build_golden_suite.py`, `scripts/autonomous/emu_verify.py`, `scripts/autonomous/visual_oracle.py`, `scripts/autonomous/fix_cluster_prompt.md`, `scripts/autonomous/autopilot_loop.py` | `BenchRecord`, `RootCauseClassification`, `WhiteBoxMenuDriver`, `ExploreSummary`, `FrontierCell`, `AnomalySentinel`, `RuntimeObservabilityReport` |
| **Native Stdio MCP Server (`--mcp`)** | `docs/mcp_config_snippet.json` | — | `crates/j2me-cli/src/mcp/mod.rs`, `crates/j2me-cli/src/mcp/protocol.rs`, `crates/j2me-cli/src/mcp/tools.rs` | `McpServer`, `McpSession`, 9 MCP tools (`emu_*`) |
| **Omega Specs & Compliance Matrix** | `docs/00_OMEGA_VISION_AND_SCOPE.md`, `docs/01_SPEC_COMPLIANCE_MATRIX.md` | — | `scripts/generate_spec_matrix.py`, `scripts/agent_check.sh` | `OMEGA-1..5`, `G-01..G-08`, `STG1..5` |

### Directory Disambiguation (Avoid Searching Historical Noise)
- **Active Rust integration tests**: `crates/j2me-stdlib/tests/` (including `crates/j2me-stdlib/tests/cluster_blocker_regressions/` split by domain).
- **Canonical scripts**: `scripts/` root (`agent_check.sh`, `generate_spec_matrix.py`, `verify_golden_100.sh`, `serve_web.mjs`, `differential_testing/`). One-off historical phase scripts are isolated in `scripts/archive/`.
- **Historical experiment/audit artifacts**: top-level `experiments/`, `tests/`, `testing/`, `decompiled_bounce/` are historical benchmarks, scenarios, and dumps — NOT Cargo test sources. Skip them during code searches.

---

## 2. Sacred Architectural Invariants (DO NOT VIOLATE)

1. **Zero `static mut` & Zero Unchecked Raw Pointer Dereferences in WASM ABI**:
   - All WASM state in `crates/j2me-wasm/src/lib.rs` MUST reside inside `thread_local! { static STATE: RefCell<WasmState> }`.
   - Every C-ABI export receiving a pointer MUST validate alignment, nullity, overflow, and bounds via `validate_slice` / `validate_mut_slice` / `is_valid_memory_range` and clamp allocation sizes to `MAX_ABI_BUFFER_SIZE` (64 MB).
2. **Zero Guest-Path Panics (`panic = "abort"`) & Zero Hot-Loop Allocations**:
   - Guest bytecode execution (`interpreter.rs`, `frame.rs`, `instruction.rs`), classfile parsing, image/media decoding, and `J2SS`/RMS deserialization MUST return `Result` — never `.unwrap()` or `.expect()` on guest-controlled inputs.
   - Method bytecode instructions are decoded once and cached as `Arc<Vec<Instruction>>` in `MethodInfo::decoded_code` (`OnceLock`). Never clone `Instruction` inside the dispatch loop.
   - `Image::pixels` uses `PixelBuffer(Arc<Vec<u32>>)` for O(1) zero-copy cloning; never clone raw `Vec<u32>` image buffers on read paths.
3. **Exact GC Root vs. Weak Native Peer Discipline**:
   - **Never** push keys of native peer maps (`sprites`, `dates`, `lists`, `forms`, `text_boxes`, `string_items`, `tiled_layers`, `layer_managers`, `volume_controls`, `m3g_children`, `m3g_transforms`, `message_digests`, `images`, `graphics_contexts`, `displayable_commands`) unconditionally into GC `roots` — doing so pins temporary objects forever.
   - Instead: (a) Strong `roots` hold only live threads, statics, `midlet_obj`, `current_displayable`, active `timers`, `ui_queue` (`callSerially`), and `Started` `players`; (b) Outgoing references inside native peers (`displayable_commands`, `forms`, `lists`, `tiled_layers`, `layer_managers`, `m3g_children`, `graphics_contexts`, `player_volume_controls`) are passed as **conditional `native_edges` (`K -> V`)** traversed iff `K` is marked live; (c) `Heap::string_pool` and all `VmContext` peer maps prune unmarked `ObjectId`s on sweep.
4. **100% Client-Side Pure-Rust Media & 3D Execution**:
   - Never rely on external server proxies for JPEG (`zune-jpeg`), PNG, MIDI, WAV, MP3 (`nanomp3`), AMR-NB (`amr-nb`), ToneSequences, JSR-184 M3G, or MascotCapsule v3 rendering.
5. **Preserve Real Test ROMs**:
   - Never delete `.jar` files in `web/` — they are required for integration and regression tests.

---

## 3. State & Contract Dictionary (WASM C-ABI & Portal Bridge)

| ABI Export / State Key | Signature / Type | Contract & Description |
|---|---|---|
| `emu_init` | `(width: u32, height: u32, sample_rate: u32)` | Resets VM state and initializes screen & audio synthesis at the WebAudio `sampleRate`. |
| `emu_destroy` | `()` | Drops `J2meEmulator`, frees all tracked `emu_alloc_buffer` chunks, and clears export buffers. |
| `emu_alloc_buffer` / `emu_free_buffer` | `(size: usize) -> *mut u8` / `(ptr: *mut u8, size: usize)` | Tracked linear-memory allocation (max 64 MB) for passing JAR/RMS/SaveState/audio buffers. |
| `emu_load_jar_with_filename` | `(ptr: *const u8, len: usize, name_ptr: *const u8, name_len: usize) -> i32` | Loads `.jar` bytes + filename hint for resolution auto-detection; returns `1` on success, `0` on failure. |
| `emu_tick` | `(delta_ms: f32) -> i32` | Executes one frame slice; returns `1` if `screen_dirty` (framebuffer modified), `0` otherwise. |
| `emu_next_wake_ms` | `() -> i32` | Event-driven sleep hint in milliseconds (`0` = run immediately, `>0` = sleep ms, `-1` = idle). |
| `emu_key_event` | `(key_code: i32, pressed: i32)` | Delivers MIDP/Nokia key press (`1`) or release (`0`). |
| `emu_pointer_event` | `(action: i32, x: i32, y: i32)` | Delivers touch/mouse pointer event (`0` = press, `1` = release, `2` = drag). |
| `emu_set_sample_rate` | `(sample_rate: u32)` | Dynamically updates synthesizer and ring buffer sample rate (`8000..=192000` Hz). |
| `emu_set_sound` | `(enabled: i32)` | Enables (`1`) or mutes (`0`) emulator audio synthesis and clears queued samples when muted. |
| `emu_clear_audio` | `()` | Clears audio ring buffer and stops active audio synthesis on pause/switch. |
| `emu_export_rms` / `emu_import_rms` | `() -> *const u8` / `(ptr: *const u8, len: usize) -> i32` | Exports/imports binary RecordStore (RMS) data (`localStorage` key `j2me_rms_<slug>`). |
| `emu_export_savestate` / `emu_import_savestate` | `() -> *const u8` / `(ptr: *const u8, len: usize) -> i32` | Exports/imports deflate-compressed full VM snapshot (`J2SS` magic header). |
| `emu_set_device_profile` | `(profile_id: u32) -> i32` | Selects hardware `DeviceProfile` (`0`=Generic, `1`=NokiaS40, `2`=NokiaS60, `3`=NokiaN95, `4`=SE JP-8, `5`=MotoV3). |
| `emu_set_rewind_enabled` / `emu_rewind_ticks` / `emu_rewind_available_ticks` | `(i32)` / `(u32) -> i32` / `() -> u32` | Opt-in 10s `J2SS` keyframe ring buffer; rewinds up to `ticks_back` ticks and returns restored `tick_count`. |
| `emu_canvas_handles_pointer` | `() -> i32` | Returns `1` when active displayable is native LCDUI (`List`/`Form`/`Alert`/`TextBox`/`command_menu_open`/visible soft-bar) or overrides non-empty `pointerPressed`/`Released`/`Dragged` (`instructions.len() > 1`), else `0` (safe for portal screen-tap `LS/RS/FIRE` fallback). |
| `emu_get_softkey_state_ptr` / `emu_get_softkey_state_len` | `() -> *const u8` / `() -> usize` | Read-only UTF-8 JSON `{"left":"...","right":"..."}` of live softkey labels (MIDP `Command` → bottom-strip `drawString` capture, zero `WhiteBoxObserver` overhead). |

---

## 4. SpannerCG Code Graph (Local MCP + CLI)

Both `Rust_j2me_emulator` (`VanoStrey/Rust_j2me_emulator`) and companion `j2me_market` (`VanoStrey/j2me_market`) are indexed into a **shared local Spanner Omni code graph** (`omni @ localhost:15000`, Docker container `spannercg-omni`, persistent volume `spannercg-omni`). MCP is registered globally in `~/.gemini/config/mcp_config.json` (restart Antigravity once after initial install to expose `spannercg_*` tools).

- **Use before broad greps / full-file reads:**
  ```bash
  spannercg explore "<query>"          # Relevant symbols + source + call paths in one shot
  spannercg callers <symbol>           # Inbound callers (compiler-verified via SCIP)
  spannercg impact <symbol> --depth 2  # What breaks if you change <symbol>
  spannercg affected <file...>         # Tests impacted by modified files
  spannercg status                     # Check both repos on localhost:15000
  ```
- **Refresh SCIP & sync after significant code changes:**
  ```bash
  ./scripts/spannercg_refresh.sh            # regenerates rust.scip and runs `spannercg sync`
  ./scripts/spannercg_refresh.sh --rebuild  # drops and rebuilds graph (use after changing spannercg.json excludes)
  ```
  A local non-blocking `.git/hooks/post-commit` hook triggers `./scripts/spannercg_refresh.sh` in the background (logs to `.spannercg/sync.log`).
- **Corpus hygiene:** `spannercg.json` excludes `web/freej2me/**`, `scripts/archive/**`, `fixtures/**`, `experiments/**`, `testing/**` (`96%` compiler-verified coverage across 137 files).
- **If `localhost:15000` is unreachable (macOS Docker Desktop):**
  `spannercg-omni` binds loopback inside the container by default, so start/recreate it with `--listen-addresses 0.0.0.0`:
  ```bash
  docker start spannercg-omni
  # First-time/recreate:
  docker run -d --name spannercg-omni --restart unless-stopped --cpus=4 \
    -p 127.0.0.1:15000:15000 -p 127.0.0.1:15026:15026 \
    -v spannercg-omni:/spanner \
    us-docker.pkg.dev/spanner-omni/images/spanner-omni:2026.r4-lts.1 \
    start-single-server --listen-addresses 0.0.0.0
  ```
- **Tracked vs. local:** `spannercg.json` is committed (contains only `repoId`); `.spannercg/` (local state & `rust.scip`) is gitignored.
- **Live LSP MCP (`lsp-mcp-server`):** Configured globally across all Antigravity profiles (`2`, `3`, `4` + base `~/.gemini/config/mcp_config.json`) wrapping `rust-analyzer` (`/opt/homebrew/bin/rust-analyzer`). Use `spannercg_explore` for indexed cross-repo call graphs and blast radius, and `lsp_*` tools (`lsp_goto_definition`, `lsp_find_references`, `lsp_hover`, diagnostics) for live checks on uncommitted edits.

---

## 5. Agent Verification Suite

Before concluding any work turn, run:
```bash
./scripts/agent_check.sh         # Fast gate: docs + AGENTS.md path sync + static guards + clippy + wasm32 + unit/CLI/core integration tests
./scripts/agent_check.sh --full  # Full workspace regression suite (cargo test --workspace)
```
