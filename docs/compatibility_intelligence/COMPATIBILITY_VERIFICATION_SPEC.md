# Compatibility Verification Specification (`L0..L8` & Controls)

> **Goal**: Replace single-scalar `FULL_GAMEPLAY_PASS` heuristics with an objective, multi-level compatibility vector (`L0..L8`) backed by positive and negative controls.

---

## 1. Multi-Level Compatibility Taxonomy

Every dynamic evaluation (`bench`, `explore`, `verify_golden_100`) SHALL emit a structured stage vector rather than relying on a single binary pass/fail:

### Primary Progression Stages (Monotonic `L0` → `L6`)
| Level | ID | Objective Pass Criteria (Using Existing + Proposed Signals) |
|---|---|---|
| **L0** | `JAR_LOAD` | `JarArchive::parse` succeeds, `Manifest` parsed, `MIDlet-1` main class resolved without `LoadError`. |
| **L1** | `MIDLET_BOOT` | Main class `<clinit>` + `<init>` complete; `host_panics == 0`; `fatal_guest_exception.is_none()`; `startApp()` entered (`Lifecycle-startApp` spawned). |
| **L2** | `DISPLAY_READY` | `current_displayable.is_some()`, `paint_calls_count >= 1`, `fb_publishes_count >= 1`, `max_non_black_pixels >= 500` (not `uniform_color_stuck`). |
| **L3** | `INPUT_SMOKE` | At least 1 input probe delivered (`causal_probes_sent >= 1`) after `DISPLAY_READY`, and `input_affected_game_state` or `causal_input_reactions >= 1` within probe window. |
| **L4** | `MENU_BREAKTHROUGH` | `UiSnapshot` / `last_frame_texts` / `current_displayable` transitions across `>= 2` distinct UI states OR `causal_input_reactions >= 2` with `unique_scene_hashes.len() >= 3`. |
| **L5** | `ACTIVE_LOOP` | Sustained execution (`ticks_executed >= 200`), active thread/timer heartbeat (`active_threads >= 1` or timer/UI events active), `critical_swallowed_exceptions < 50`, zero `DeadlockOrInfiniteLoop` / `CpuSpin` / `HeapLeak`. |
| **L6** | `PROVEN_GAMEPLAY` | **All of L0–L5 PLUS Positive/Negative Control Proof** (Section 2) and genre-appropriate state progression (Section 3). |

### Orthogonal Capability Dimensions (`L7`, `L8`)
Games without audio or RMS persistence MUST NOT be penalized in `L0..L6`. Instead, `L7` and `L8` are reported orthogonally (building on `observability.rs:CompatibilityDimensionsReport`):
- **`L7` (`AUDIO_VERIFIED`)**: `audio_api_invoked == true` AND `total_audio_energy > 1e-6` AND zero `AudioAnomaly` (no NaN/Inf, `< 1500` consecutive clipped samples). Reported as `Pass | Silent | NotUsed`.
- **`L8` (`RMS_VERIFIED`)**: `rms_writes >= 1` AND `rms_errors == 0` AND `J2SS` / `RmsManager` round-trip (`export_rms` -> `import_rms` or `RecordStore.getRecord`) preserves written bytes. Reported as `Pass | Failed | NotUsed`.

---

## 2. Positive & Negative Controls (Mandatory for `L6: PROVEN_GAMEPLAY`)

Framebuffer hash changes alone (e.g., animated splash screens, blinking cursors, or cycling menu demos) MUST NOT award `PROVEN_GAMEPLAY`.

### Negative Control (Zero-Input Baseline)
1. Boot the ROM from tick `0` to `T_ctrl` (e.g., `250` ticks) with **zero** user inputs (`key_event` / `pointer_event` disabled).
2. Record baseline tuple: `(ctrl_scenes, ctrl_final_hash, ctrl_coverage_edges, ctrl_displayable_seq, ctrl_max_ticks)`.

### Positive Control (Guided Gameplay Replay / Exploration)
1. Boot the same ROM with identical `DeviceProfile`, `seed`, and `T_ctrl` ticks using the candidate input script (`ReplayLog` or `Explorer` trace).
2. Record active tuple: `(act_scenes, act_final_hash, act_coverage_edges, act_displayable_seq, act_reactions, act_non_menu_ticks)`.

### `PROVEN_GAMEPLAY` Acceptance Gate
`L6` is awarded **if and only if**:
1. **Control Divergence**: `act_final_hash != ctrl_final_hash` OR `act_coverage_edges > ctrl_coverage_edges + delta_min` (proving input caused execution/state unreachable without input).
2. **Mandatory Progression Witness**: At least one scenario- or genre-specific state progression witness is observed beyond input-driven animation (e.g., HUD/score/HP/level/coordinate token change in `last_frame_texts`, `Displayable`/level transition after menu exit, or sustained post-menu state divergence across `>= 2` checkpoints).
3. **Sustained Post-Menu Activity**: After the last LCDUI `List`/`Form`/`Alert` transition (or initial title screen), the active `Canvas`/`GameCanvas` executes `>= 100` ticks with `>= 2` distinct causal input reactions (`causal_input_reactions >= 3` overall) and `framebuffer_changes_count >= 5`.
4. **Clean Runtime**: `anomalies.is_empty()`, `critical_swallowed_exceptions < 50`, `last_uncaught_exception.is_none()`.

### Exploration Cost Metric
Every stage result MUST also record `wall_ms` (`exploration_cost_ms`) and `ticks_executed` so triage and `Explorer` can distinguish fast-to-verify ROMs (e.g., 30s) from heavy/slow ROMs and avoid starving complex titles.

*(Assumption: A small set of demo/idle-animated games may differ slightly in hash by timer jitter; requiring both `act_coverage_edges > ctrl_coverage_edges` and `causal_input_reactions >= 3` prevents timer-only false positives.)*

---

## 3. Genre-Specific Gameplay Signals (Proposal)

Using existing `WhiteBoxState` (`FrameTextEntry`, `EdgeCoverageBitmap`, `UiSnapshot`) + lightweight telemetry counters:
- **Action / Platformer / Shooter**: Directional + Fire probes produce `>= 2` distinct post-menu scene hashes and new bytecode edges in `Canvas.paint` / game loop.
- **RPG / Strategy / Menu-Heavy**: `List`/`Form` selections change `last_frame_texts` numeric/HUD tokens (HP, level, score, coordinates) or transition to a `Canvas` map/battle scene.
- **3D / Racing (M3G / MascotCapsule)**: `m3d` draw calls (`render` / `flush`) > 0 with non-uniform framebuffer (`!uniform_color_stuck`) and camera/steering input changing scene hash.

---

## 4. Upgrading `Golden 100` & `scripts/verify_golden_100.sh` (Gate G-07)

1. **Portable Manifest**: Store relative paths (`Games/<rom>.jar`) in `testing/golden_100_manifest.json` resolved via `J2ME_ROMS_DIR` (implemented in `verify_golden_100.sh`).
2. **Per-ROM Control Check**: Each Golden ROM entry SHOULD store its deterministic `ReplayLog` (or `Explorer` seed + horizon) AND its negative-control baseline (`ctrl_coverage_edges`, `ctrl_final_hash`) so `G-07` verifies **both** positive gameplay progression and negative-control divergence, rather than only CLI exit status or unvalidated scene counts.
3. **Metric Ratchet**: `testing/golden_baseline.json` MUST ratchet upward monotonically when a Golden ROM improves from `L(k)` to `L(k+1)`, while still blocking any regression.
