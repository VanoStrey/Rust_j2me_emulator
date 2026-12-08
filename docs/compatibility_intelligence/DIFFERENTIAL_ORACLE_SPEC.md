# Differential Oracle & Delta-Debugging Failure Minimizer Spec

> **Goal**: Eliminate self-referential oracle bias via targeted reference runtime comparison, and automatically shrink multi-hundred-tick failures into minimal deterministic regression fixtures.

---

## Part A: Differential Oracle Specification

### 1. Current State & Gaps (Verified Facts)
- `scripts/differential_testing/reference_runner.mjs` runs `FreeJ2ME` via headless Chrome + external CheerpJ CDN (`cjrtnc.leaningtech.com`) with wall-clock sleeps (`setTimeout(5)`).
- `run_with_oracle.mjs` only checks 5 hardcoded `*_init.json` boot scenarios; `engine.mjs` and `metrics.mjs` only compare pixels (`SSIM`, `MAE`, `RMSE`, `percentageChangedPixels`).
- `scripts/autonomous/visual_oracle.py` (`L137-151`) has an unintegrated `--freej2me` mode calling local OpenJDK + `/Users/foolvan/Desktop/j2me_market/tools/freej2me/build/freej2me.jar` (`HeadlessRunner`), comparing up to 4 frames by 16-bin histogram + dHash.
- Neither tool compares lifecycle events, exceptions, API call traces, audio PCM, or RMS state.

### 2. Proposed `reference_oracle` Architecture
1. **Local Deterministic Execution (No External CDN)**:
   - Prefer local headless JVM (`java -jar .../freej2me.jar`, `org.recompile.freej2me.HeadlessRunner`) over CheerpJ CDN for speed and offline determinism.
   - Support optional secondary oracles (`phoneME Feature`, `MicroEmulator`) behind a common adapter interface (`run(jar, profile, replay_events) -> OracleTrace`).
   - Remove all hardcoded `/Users/foolvan/...` and `/Applications/Google Chrome.app` paths; resolve via env vars (`FREEJ2ME_JAR`, `JAVA_BIN`, `CHROME_BIN`).
2. **Multi-Signal Comparison Matrix & Confidence Tiers**:
   Every comparison output MUST carry a confidence tier reflecting device-profile and implementation compatibility:
   - **`EXACT`**: Identical spec contract and comparable conditions (e.g., CLDC math/string, RMS byte payloads, uncaught `NoSuchMethodError`).
   - **`NORMALIZED`**: Implementation differences are expected and normalized (e.g., font metrics, anti-aliasing, frame timing).
   - **`ADVISORY`**: Diagnostic hint only (e.g., MIDI audio synthesis amplitude, Nokia/Siemens vendor quirks).
   - **`INCOMPARABLE`**: Reference runtime lacks the profile/API (e.g., unsupported M3G/MascotCapsule or vendor-locked JAR).

   | Signal | Comparison Method | Default Tier / Caveats |
   |---|---|---|
   | **Lifecycle & Stage (`L0..L5`)** | Compare `startApp` completion, active `Displayable` transitions, clean exit vs crash | Account for vendor `DeviceProfile` differences |
   | **Exceptions / Missing APIs** | Compare uncaught exceptions & `NoSuchMethodError` | If FreeJ2ME + phoneME pass and Rust throws `NoSuchMethodError` -> high-confidence `MISSING_API` |
   | **Input Response** | Feed identical `(tick, key)` `ReplayLog` sequence; compare whether scene/state transitions occur | Virtual-tick alignment (`delta_ms` matched to reference FPS) |
   | **Framebuffer** | Normalized `SSIM` + structural `visual_diff.mjs` categories | Font metrics, anti-aliasing, and vendor skin differences are **warnings**, not automatic Rust bugs |
   | **Audio** | Non-zero RMS energy presence & duration envelope when `JSR-135` invoked | Do not require sample-exact MIDI synthesis parity |
   | **RMS Persistence** | Record count & byte payloads per store name | Byte-exact match expected for standard `RecordStore` ops |
3. **Usage Scope**: Run `reference_oracle` on **targeted diagnostic samples** (top `API Impact Ranking` clusters and disputed `Golden 100` / `L6` candidates), NOT all 7,292 ROMs per commit.

---

## Part B: Delta-Debugging Failure Minimizer (`ddmin`)

### 1. Current State & Gaps (Verified Facts)
- `explorer.rs:1422-1457` (`minimize_crash_trace`) only handles hard crashes within `<= 45` ticks of `parent_cell`, attempting just 2 probes (`&[]` and `&suffix[..len/2]`).
- `ChaosAgent`, `WhiteBoxMenuDriver`, `bench.rs`, and `ReplayRecorder` have no minimization at all.

### 2. Proposed `ddmin` Pipeline (`crates/j2me-cli/src/fuzzer/minimizer.rs`)
1. **Unified Input Capture**:
   - Ensure `WhiteBoxMenuDriver` (`menu_driver.rs`) and `bench.rs` record every event into `ReplayRecorder` when reproducer capture is enabled.
2. **Exact Failure-Signature Equivalence Predicate**:
   - Minimization MUST preserve the exact failure signature `(FailureClass, root_cause_key, anomaly_kind_tag, uncaught_exception_class)` — never accept a trace that fails for a *different* reason.
3. **Two-Phase Delta Debugging**:
   - **Phase 1 — Event Sequence `ddmin`**: Starting from `n = 2` chunks over `ReplayLog.events` (preserving `Key(Pressed)`/`Key(Released)` pairs as atomic units when possible), iteratively drop complement/subset chunks while `reproduces_exact_signature(...)` holds, increasing granularity `n -> 2n`.
   - **Phase 2 — Timeline & Prefix Compaction**: Binary-search inter-event idle gaps (`tick` deltas) and total horizon `ticks` down to the minimum tick count that still triggers the failure; optionally anchor from a `.j2ss` pre-crash snapshot if tick-0 replay exceeds budget.
4. **Isolation & Output**:
   - Execute probes via `--bench-worker`-style subprocesses (with `timeout_ms`) when minimizing `HostCrash` / `WallTimeout` so a host abort cannot kill the minimizer.
   - Emit `<stem>_min_replay.json` (`ReplayLog` + `rom_sha256` + `device_profile` + `root_cause_key`) and an optional Rust `#[test]` regression skeleton for `crates/j2me-stdlib/tests/`.
