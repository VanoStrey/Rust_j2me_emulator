# Compatibility Intelligence Pipeline — Architecture & Roadmap

> **Status**: Design Specification (Phase 1–7 Read-Only Audit Deliverable)  
> **Primary Metric**: Stage transitions across `L0..L8` (`PROVEN_GAMEPLAY` and orthogonal `AUDIO_VERIFIED` / `RMS_VERIFIED`), **never** inflated `FULL_GAMEPLAY_PASS` counts.  
> **Fact/Proposal Convention**: Items referencing existing files/symbols are **Verified Facts** from the 2026-12-08 codebase audit; target components and schemas are **Proposals**.

---

## 1. Architectural Shift

The current repository already contains strong exploration, observability, triage, and verification primitives (`Explorer`, `ChaosAgent`, `WhiteBoxMenuDriver`, `AnomalySentinel`, `WhiteBoxState`, `api_scanner.rs`, `clustering.rs`, `bench.rs`, `scripts/differential_testing/`, `scripts/autonomous/`). However, they operate as loosely coupled tools optimizing an overly permissive `FULL_GAMEPLAY_PASS` proxy.

The **Compatibility Intelligence Pipeline** closes the loop around **measurable stage progression**:

```
ROM Corpus (7,292 JARs + JADs)
   │
   ▼
[1. Static Compatibility Fingerprinter] ──► Per-JAR Fingerprint + Static API Graph
   │                                           (reuses/extends api_scanner.rs + JarArchive + Manifest)
   ▼
[2. Multi-Stage Dynamic Explorer] ────────► L0..L8 Stage Vector + WhiteBox Trace + ReplayLog
   │   ├─ Semantic Menu Explorer               (reuses/unifies WhiteBoxMenuDriver + Explorer)
   │   ├─ Gameplay Explorer + Negative Control (extends Explorer + J2SS savestate branching)
   │   └─ Optional LLM Planner (ambiguous UI)  (consumes WhiteBox UiSnapshot JSON)
   ▼
[3. Root-Cause Diagnosis & Ranking] ──────► 11-Class Failure Taxonomy + API Impact Score
   │                                           (unifies clustering.rs + batch.rs + static/dynamic join)
   ▼
[4. Failure Minimizer (ddmin)] ───────────► Minimal Deterministic Reproducer + Regression Fixture
   │                                           (extends ReplayRecorder + J2SS + exact signature oracle)
   ▼
[5. Differential Oracle (Targeted)] ──────► FreeJ2ME / phoneME Comparison Packet
   │                                           (upgrades scripts/differential_testing/ + visual_oracle.py)
   ▼
[6. Agentic Engineering Loop] ────────────► Isolated Worktree Fix + Independent Adversarial QA
   │                                           (upgrades scripts/autonomous/autopilot_loop.py + emu_verify.py)
   ▼
[7. Corpus Verification & Ratchet] ───────► Delta Report: how many ROMs moved L(k) -> L(k+1)?
```

---

## 2. Reuse vs. Missing Functionality Matrix

| Pipeline Layer | Existing Reusable Code | Exact Missing Functionality |
|---|---|---|
| **1. Static Fingerprinter** | `crates/j2me-core/src/jar/{jar_loader.rs,manifest.rs,resolution_detector.rs}`, `crates/j2me-cli/src/fuzzer/api_scanner.rs` | Per-JAR JSON fingerprint keyed by `jar_sha256`; `FieldRef` / `Class` ref / superclass scanning; CLDC/MIDP/JSR feature extraction; cross-reference against implemented vs `STUB` APIs in `j2me-stdlib` |
| **2. Dynamic Explorer** | `crates/j2me-cli/src/fuzzer/{explorer.rs,menu_driver.rs,chaos_agent.rs}`, `crates/j2me-stdlib/src/bridge/whitebox.rs`, `savestate.rs` (`J2SS`) | Unified `WhiteBoxMenuDriver` + `Explorer` exit/positive-label guards; recording `WhiteBoxMenuDriver` inputs to `ReplayRecorder`; negative-control (zero-input) baseline run; genre/gameplay progression signals beyond framebuffer hash |
| **3. Verification Oracle** | `crates/j2me-cli/src/fuzzer/anomaly_sentinel.rs`, `crates/j2me-stdlib/src/emulator/observability.rs` (`CompatibilityDimensionsReport`) | Multi-level `L0..L8` stage vector (`JAR_LOAD`..`RMS_VERIFIED`); positive/negative control delta gate for `PROVEN_GAMEPLAY`; implementing `SplashLoopStuck` & `InputDecoupledIgnored`; unifying `total_audio_energy` formula |
| **4. Diagnosis & Ranking** | `crates/j2me-cli/src/fuzzer/clustering.rs`, `crates/j2me-cli/src/bench.rs`, `scripts/autonomous/emu_triage.py` | Single unified classifier (retiring `batch.rs:classify_crash_cluster`); distinguishing `MISSING_API` vs `API_SEMANTICS`; keeping full method descriptors in anchors; join of static fingerprint + dynamic `BenchRecord`; `Priority` score (`AffectedROMs * Severity * Confidence / FixCost`) |
| **5. Failure Minimizer** | `crates/j2me-cli/src/fuzzer/replay_recorder.rs`, `explorer.rs:minimize_crash_trace`, `J2SS` | Full iterative `ddmin` over `ReplayLog` (`FuzzAction` + idle-tick compaction) from tick 0 or `.j2ss`; exact failure-signature equivalence predicate; subprocess isolation for host panics |
| **6. Differential Oracle** | `scripts/differential_testing/{reference_runner.mjs,engine.mjs,metrics.mjs,visual_diff.mjs}`, `scripts/autonomous/visual_oracle.py` | Lockstep virtual-tick & input alignment with headless FreeJ2ME (`tools/freej2me/build/freej2me.jar`, no external CDN); non-pixel diffing (lifecycle, exceptions, APIs, audio, RMS); removal of hardcoded user paths |
| **7. Agentic Workflow** | `scripts/autonomous/{autopilot_loop.py,emu_verify.py,anti_cheat_diff.py,build_golden_suite.py,sync_prod_signals.py}` | Isolated `git worktree` per task (replacing destructive `git reset --hard` on main workspace); untracked-file & multi-line stub detection in `anti_cheat_diff.py`; re-triage between iterations; monotonic golden ratchet; M2 8GB RAM concurrency governor (`--jobs 2..3`) |

---

## 3. Prioritized Implementation Roadmap

### P0 — Fix the Measuring Stick & Static Visibility (Do First)
1. **Multi-level Compatibility Oracle (`L0..L8`)**: Replace binary `FULL_GAMEPLAY_PASS` reliance with the 8-stage taxonomy in `COMPATIBILITY_VERIFICATION_SPEC.md`, including mandatory negative-control comparison for `PROVEN_GAMEPLAY`.
2. **Audit & Upgrade `Golden 100`**: Require deterministic `G-07` replay checkpoints with positive/negative control separation and relative ROM paths.
3. **Compatibility Fingerprint & API Impact Ranking**: Extend `api_scanner.rs` to emit per-JAR fingerprints and join them with `bench.rs` dynamic telemetry to rank missing/broken APIs by deduplicated title impact.
4. **M2 8GB Resource Governor**: Change default `--jobs` in `bench.rs`, `build_golden_suite.py`, `emu_verify.py`, `autopilot_loop.py` from `8` to `2`–`3` (with RSS ceiling checks) so parallel Rust/JVM runs never thrash 8 GiB unified memory.

### P1 — Reproducibility & Independent Ground Truth
5. **Delta-Debugging Failure Minimizer (`ddmin`)**: Upgrade `ReplayRecorder` + `explorer.rs` minimization into a general `ddmin` pass that emits minimal reproducers + permanent `j2me-stdlib` regression tests.
6. **Differential Oracle Runner**: Build a deterministic local `FreeJ2ME` (OpenJDK headless) + optional `phoneME` differential runner covering lifecycle, exceptions, audio, RMS, and normalized framebuffer comparison.
7. **Unify Duplicate Code Paths**: Consolidate `clustering.rs` vs `batch.rs` classifiers, `menu_driver.rs` vs `explorer.rs` keyword guards, and `api_scanner.rs` vs `clustering.rs` platform prefix lists.

### P2 — Smarter Exploration & Closed Agentic Loop
8. **Semantic + Gameplay Explorer (+ Optional LLM Escalation)**: Feed `UiSnapshot` + `FrameTextEntry` into context-aware menu/gameplay policies, escalating only stuck/ambiguous UI states to an LLM planner with emulator-verified execution.
9. **Worktree-Isolated Multi-Agent Pipeline**: Upgrade `autopilot_loop.py` to role-separated execution (`Corpus Analyst` -> `Runtime Investigator` -> `Spec Researcher` -> `Implementation Engineer` -> `Independent Adversarial QA`) in `git worktree`s with hardened `anti_cheat_diff.py`.
