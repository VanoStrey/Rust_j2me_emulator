# Current Infrastructure Audit (`Rust_j2me_emulator` & `j2me_market` Integration)

> **Scope**: Strict read-only audit of existing exploration, observability, verification, differential testing, and autonomous triage components as of `2026-12-08`.  
> **Host Environment Fact**: MacBook Air M2 (`hw.ncpu = 8`, `hw.memsize = 8 GiB`).

---

## 1. Component Inventory & Capabilities (Verified Facts)

| Component | Location | Inputs | Outputs / Artifacts | J2SS / Minimization |
|---|---|---|---|---|
| **ChaosAgent** | `crates/j2me-cli/src/fuzzer/chaos_agent.rs` (`L110-393`) | `seed`, `tick`, `paint_calls_count`, `inspect_ui_snapshot()` | Injects `SingleTap`, `RapidFire`, `HoldKey`, `Conflict`, `LifecycleShock`; logs to `ReplayRecorder`; triggers `note_input_probe` every 35–65 ticks | None / None; never emits `pointer_event` |
| **WhiteBoxMenuDriver** | `crates/j2me-cli/src/fuzzer/menu_driver.rs` (`L33-211`) | `seed`, `tick`, `inspect_ui_snapshot()`, `last_frame_texts`, `last_framebuffer_hash` | Rule-based menu/sound/alert/list/canvas navigation avoiding exit labels | None / None; **bypasses `ReplayRecorder`** (`bench.rs:638-640`) |
| **Go-Explore (`Explorer`)** | `crates/j2me-cli/src/fuzzer/explorer.rs` (`L1576-2041`) | `ExplorerConfig`, `.jar` + `.jad`, `Strategy (Balanced\|MenuBreakthrough\|BugHunter)` | `ExploreSummary`, `<stem>_explore_crash.json`, `<stem>_precrash.j2ss`, G-07 scenario export | `export_savestate`/`import_savestate` per frontier cell; 2-probe tail-only suffix pruning (`L1422-1457`) |
| **AnomalySentinel** | `crates/j2me-cli/src/fuzzer/anomaly_sentinel.rs` (`L74-723`) | `tick`, `&mut J2meEmulator`, `audio_chunk`, input probes | `Option<AnomalyReport>`, `SentinelVerdict` (7 states), `unique_scene_hashes`, `causal_input_reactions`, `total_audio_energy` | None / None |
| **WhiteBox & Observability** | `crates/j2me-stdlib/src/bridge/whitebox.rs`, `emulator/observability.rs` | Opt-in (`VmContext.whitebox`); `WhiteBoxObserver` (`ExecutionObserver`) | `EdgeCoverageBitmap` (65,536 bits), `FrameTextEntry` (cap 256), `UiSnapshot`, 64-entry exception/unhandled ring buffers, `RuntimeObservabilityReport` | `J2SS` does not serialize `WhiteBoxState` |
| **ReplayRecorder & `run_replay`** | `crates/j2me-cli/src/fuzzer/replay_recorder.rs`, `fuzzer/mod.rs:170-264` | `ReplayEvent { tick, FuzzAction }` | `ReplayLog` JSON (`crashes/<game_id>_seed_<seed>.json`) | `run_replay` does not enable WhiteBox or accept `.j2ss` |
| **API Scanner (`scan-apis`)** | `crates/j2me-cli/src/fuzzer/api_scanner.rs` (`L11-196`) | Directory of `.jar`s, `--recursive`, `--jobs` | Global `ApiScanReport` JSON (MethodRef/InterfaceMethodRef counts across 12 prefixes) | N/A (static only) |
| **Root-Cause Clustering** | `crates/j2me-cli/src/fuzzer/clustering.rs` (`L1-498`) | `ClassificationInput` | `RootCauseClassification { failure_class, root_cause_key, subsystem }` | N/A |
| **Batch Runner (`fuzzer/batch.rs`) & `triage.rs`** | `crates/j2me-cli/src/fuzzer/{batch.rs,triage.rs}` | Corpus dir, `ChaosAgent` or `Explorer` | `BatchFuzzSummary`, Markdown/JSON reports, grey-zone uncertainty queue | Uses `std::thread::scope` + `catch_unwind` (in-process) |
| **Isolated Bench (`bench.rs`)** | `crates/j2me-cli/src/bench.rs` (`L30-812`) | `--dir` or `--manifest`, `--driver chaos\|menu`, `--strict` | Streaming `BenchRecord` JSONL (`--resume` supported), `uniform_color_stuck`, `geometry_anomaly` | Spawns `--bench-worker` subprocesses with `timeout_ms` kill; no crash replay/J2SS saved |
| **Differential Testing** | `scripts/differential_testing/{reference_runner.mjs,engine.mjs,metrics.mjs,visual_diff.mjs}` | `tests/scenarios/*_init.json` (5 hardcoded in `run_with_oracle.mjs`) | `.raw`/`.ppm` frames, pixel/SSIM diff metrics (`analyzeVisualDiff`) | Relies on Chrome CDP + external CheerpJ CDN (`cjrtnc.leaningtech.com`) |
| **Autonomous Loop** | `scripts/autonomous/{sync_prod_signals.py,emu_triage.py,build_golden_suite.py,anti_cheat_diff.py,emu_verify.py,visual_oracle.py,autopilot_loop.py}` | `bench` JSONL, `archive_index.json`, `golden_suite_v2.json` | `triage_queue.json`, `triage_report.md`, `autopilot/*` git commits | Runs in primary repo checkout (`git reset --hard` on failure) |

---

## 2. Duplicated Functionality Identified

1. **Two Root-Cause Classifiers**: `clustering::classify_root_cause` (`clustering.rs:160`, used by `bench.rs`) vs `batch::classify_crash_cluster` (`batch.rs:800-855`).
2. **Duplicate UI Keyword Guards**: `menu_driver.rs:213-328` (`is_exit_label`, `is_positive_label`, `is_softkey_safe`) vs `explorer.rs:687-762` (`is_dangerous_exit_label`, `is_dangerous_command`, `is_positive_start_label`) have divergent keyword sets.
3. **Duplicate Platform Prefix Tables**: `api_scanner.rs:27-40` (12 prefixes, missing `com/jblend/`, `com/sun/`), `clustering.rs:41-56`, and `batch.rs:782-798`.
4. **Duplicate JAR Discovery / JAD Loading / Stem Sanitization**: `api_scanner.rs:42-53`, `batch.rs:113,131-149`, `bench.rs:97-115` (`bench.rs` omits recursive scan and `.jad` loading), `explorer.rs:1367`.
5. **Divergent Metric Definitions**:
   - `anomaly_sentinel.rs:342` computes `total_audio_energy` as `sum(s * s)` while `explorer.rs:241` computes `sum(|s|)`.
   - `batch.rs:950` assigns `ExploreSummary::branches_explored` to `BatchGameRecord.causal_probes`.
6. **Manual `ReplayLog` Serialization**: `ReplayRecorder::save_crash_report` hardcodes `"crashes/"`, so `batch.rs:694-705` and `explorer.rs:1483-1495` duplicate JSON serialization.

---

## 3. Critical Architectural & Verification Gaps

### A. Verification & Oracle Gaps
- **No `L0..L8` stage vector in `bench.rs` / `fuzzer/`**: `AnomalySentinel::evaluate_verdict` outputs a 7-value verdict where `MenuReachedPass` and `FullGameplayPass` lack negative-control verification and genre/gameplay progression proofs.
- **Dead `AnomalyKind` variants**: `AnomalyKind::SplashLoopStuck` and `AnomalyKind::InputDecoupledIgnored` (`anomaly_sentinel.rs:25-26`) are never constructed in `check_tick_inner`.
- **Unreplayable `bench --driver menu` failures**: `WhiteBoxMenuDriver` does not log to `ReplayRecorder`, and `bench.rs` discards crash replays and `.j2ss` snapshots.

### B. Static/Dynamic Intelligence Gaps
- `api_scanner.rs` emits global `jar_count` only — no per-JAR fingerprint (`jar_sha256`), no `FieldRef`/`Class`/inheritance/manifest extraction, and no mapping to `j2me-stdlib` `REAL`/`STUB` status.
- `bench.rs` truncates `unhandled_natives` to 16 entries and does not record called-API histograms.
- No join exists between static API usage and dynamic failure clusters.

### C. Minimization & Differential Gaps
- `explorer.rs:minimize_crash_trace` only tests 2 tail probes (`&[]`, `&suffix[..len/2]`) on hard crashes `<= 45` ticks from `parent_cell`; no `ddmin` over `prefix_events`, no idle-tick compaction, and no exact failure-signature predicate.
- `scripts/differential_testing/` is disconnected from CI and `emu_verify.py`, uses wall-clock sleeps instead of lockstep virtual ticks, depends on external CheerpJ CDN, hardcodes `/Users/foolvan/...` and `/Applications/Google Chrome.app`, and only diffs pixels on 5 `*_init.json` scenarios.

### D. Autonomous Loop & Hardware Governance Gaps
- **8 GB M2 contention**: Default `--jobs 8` across `bench`, `build_golden_suite.py`, `emu_verify.py`, `autopilot_loop.py`, and `agent_check.sh` competes on 8 GiB unified RAM without RSS caps.
- **False-positive cluster fix gate**: `emu_verify.py:167-170` marks a cluster ROM "fixed" whenever `root_cause_key` changes and `failure_class` is not `BlackScreen`/`HostPanic`/`WallTimeout` — allowing regressions into `FatalGuestException` or `DeadlockOrInfiniteLoop` to count as fixes.
- **Noisy attribution**: `clustering.rs` prioritizes highest-count `unhandled_natives` on crashes/freezes and strips method descriptors in `normalize_platform_anchor`.
- **Unsafe isolation & anti-cheat blind spots**: `autopilot_loop.py` mutates the main checkout (`git reset --hard && git clean -fd`), `anti_cheat_diff.py` misses untracked files (`git diff` only) and multi-line stub arms, and `sync_prod_signals.py` currently finds none of its 3 target files in `j2me_market/data/`.
