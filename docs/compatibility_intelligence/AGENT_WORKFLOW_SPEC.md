# Agentic Engineering Workflow & Resource Governance Spec

> **Goal**: Replace single-agent, main-branch mutation with an isolated, evidence-driven multi-agent pipeline guarded by independent QA and tuned for 8 GiB Apple Silicon hardware.

---

## 1. Current Workflow Gaps (Verified Facts)

- `scripts/autonomous/autopilot_loop.py`:
  - Checks out `autopilot/*` in the **primary working tree** (`L177`) and runs `git reset --hard && git clean -fd` on failure (`L287-288`, `L346-347`).
  - Runs `bench` + `emu_triage.py` only once at startup (`L190-235`); queue goes stale after commits.
  - Defaults to `--jobs 8` (`L147`, matching `bench.rs` and `emu_verify.py`) on an 8 GiB MacBook Air M2 (`hw.ncpu=8, hw.memsize=8 GiB`), risking memory pressure.
- `scripts/autonomous/emu_verify.py`:
  - `verify_target_cluster` (`L167-170`) accepts a fix if `root_cause_key` merely changes to *any* failure other than `BlackScreen`/`HostPanic`/`WallTimeout` (e.g., shifting into `FatalGuestException` passes).
  - Never invokes `visual_oracle.py` or `differential_testing`.
- `scripts/autonomous/anti_cheat_diff.py`:
  - Uses `git diff --unified=0` (`L45-51`), which is blind to **newly created untracked files** committed via `git add -A` (`autopilot_loop.py:325`).
  - `TRIVIAL_STUB_RE` (`L34-37`) only matches single-line arms inside `bridge/dispatch/*.rs`.

---

## 2. Specialized Multi-Agent Roles (Proposal)

| Role | Responsibility | Allowed Actions | Forbidden Actions |
|---|---|---|---|
| **Orchestrator** | Selects top `API Impact Ranking` issue package, provisions isolated `git worktree`, enforces budgets & stage gates | Manage worktrees, dispatch agents, trigger `emu_verify.py`, merge on QA sign-off | Never edits emulator source directly |
| **1. Corpus Analyst** | Joins static `Compatibility Fingerprint` + dynamic `bench` telemetry; refreshes `triage_queue.json` after merges | Read-only corpus/telemetry analysis | Never modifies emulator/tests |
| **2. Runtime Investigator** | Runs `ddmin` Failure Minimizer, captures `WhiteBox` traces, produces minimal reproducer + root-cause hypothesis | Read-only VM/trace inspection + running CLI reproducers | Never writes production fixes |
| **3. Spec Researcher** | Verifies CLDC/MIDP/JSR/vendor contracts and runs `reference_oracle` (FreeJ2ME/phoneME) on the minimal reproducer | Read docs/specs, run reference oracle | Never edits Rust crates |
| **4. Implementation Engineer** | Writes failing regression test first (`Spec -> Failing Test -> Fix`), implements **one** systemic root-cause fix in an isolated `git worktree` | Edit crates + tests inside assigned worktree only (single writer on `NativeBridge`) | Never edits `PROTECTED_ORACLE_FILES` or relaxes assertions |
| **5. Independent Adversarial QA** | Audits diff (`anti_cheat_diff.py` incl. untracked files), checks `L0..L8` stage deltas, runs `agent_check.sh`, `Golden 100`, and `visual_oracle` | Run verification suites, reject & return to Engineer | Never edits the implementation under test |

---

## 3. Hardened Verification & Anti-Cheat Rules

1. **Git Worktree Isolation**: Each issue runs in `git worktree add ../wt_<issue_id> -b fix/<issue_id>`. On failure, remove the worktree (`git worktree remove --force`) without ever touching the primary checkout.
2. **Stage-Transition Acceptance Gate** (replacing `emu_verify.py:167-170`):
   - A cluster fix is accepted **only if**:
     - `>= min(2, len(reps))` representative ROMs strictly **increase** their `L0..L8` stage (`stage_after > stage_before`) OR eliminate the target `root_cause_key` **and** reach a strictly better `FailureClass` (`Pass` or higher stage without introducing any `FatalGuestException`, `SilentExceptionLoop`, `DeadlockOrInfiniteLoop`, or `BlackScreen`).
     - Zero regressions in `golden_suite_v2` / `Golden 100` (`stage_after >= stage_before` on all Golden ROMs).
     - `anti_cheat_diff.py` checks **both** modified tracked files (`git diff`) and **all untracked files** (`git ls-files --others --exclude-standard`), plus multi-line empty/constant stub blocks in `crates/j2me-stdlib/src/`.
3. **Single-Writer Lock on `NativeBridge`**: Never run two `Implementation Engineer` agents concurrently on `crates/j2me-stdlib/src/bridge/dispatch/`.

4. **Human-Gated Merge Policy (No Auto-Merge to `main`)**: Agents MUST NOT automatically merge fixes into `main`. All fixes land in isolated branches/worktrees for human review until at least **10 consecutive** end-to-end cycles (`detection -> reproducer -> hypothesis -> fix -> independent QA`) pass cleanly without regressions.

---

## 4. Agent Quality & Efficiency Metrics (Proposal)

Track per-cycle agent telemetry to ensure engineering throughput rather than busywork:
- `hypothesis_confirmation_rate`: % of `Runtime Investigator` root-cause hypotheses confirmed by `Implementation Engineer` + `Adversarial QA`.
- `fix_acceptance_rate`: % of candidate patches passing `Independent Adversarial QA` on first submission.
- `regressions_per_fix`: count of Golden / corpus stage regressions introduced per merged fix.
- `roms_stage_improved_count`: net ROMs transitioning `L(k) -> L(k+1)` per accepted fix.
- `cost_per_accepted_fix`: wall-clock duration and token budget spent per accepted fix.

---

## 5. MacBook Air M2 (8 GiB RAM) Resource Governance

- **Default Concurrency**: Set default `--jobs 2` (max `3`) for `j2me-cli bench`, `build_golden_suite.py`, `emu_verify.py`, and `autopilot_loop.py` on 8 GiB hosts.
- **Cargo Build Budget**: Cap `CARGO_BUILD_JOBS=2` during autonomous `agent_check.sh` / release builds when concurrent workers or browser/JVM processes are active.
- **Worker Memory Guard**: Add per-worker RSS monitoring in `bench.rs` (terminate worker if RSS exceeds configurable threshold, e.g., `512 MB`) and avoid running headless Chrome/FreeJ2ME concurrently with Cargo LTO builds.
- **Incremental Re-Triage**: Re-run `emu_triage.py` on affected clusters after every 3–5 merged fixes so the priority queue stays synchronized with actual `L0..L8` gains.
