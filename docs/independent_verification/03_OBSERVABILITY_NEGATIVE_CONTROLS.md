# 03. Observability Architecture & Adversarial Negative Controls

**Date:** 2026-11-09  
**Auditor:** Principal Independent Verification Engineer

---

## 1. Adversarial Scope & Threat Model

The previous audit claimed that the observability reporting system (`evaluate_observability`, `evaluate_observability_for_scenario`) had achieved mathematical rigor and eliminated false `Pass` evaluations.

To aggressively challenge this assertion, a dedicated negative-control test suite was developed in:
`crates/j2me-stdlib/tests/observability_adversarial_tests.rs`

The test suite systematically constructed 11 synthetic edge-case environments to test whether corrupted, partial, deadlocked, or terminated execution states could trick the observability evaluator into awarding an unwarranted `Pass`.

---

## 2. The 11 Adversarial Negative Controls

| Case # | Scenario Under Test | Expected Strict Verdict | Actual Initial Result | Defect Found? |
| :---: | :--- | :---: | :---: | :---: |
| **Case 01** | `GAMEPLAY` scenario without defined checkpoints | `Partial` | `Partial` | None |
| **Case 02** | `GAMEPLAY` scenario with undelivered inputs | `Partial` | `Partial` | None |
| **Case 03** | Inputs delivered to queue but unread by MIDlet | `Partial` | `Partial` | None |
| **Case 04** | Inputs read by MIDlet but produced no state delta | `Partial` | `Partial` | None |
| **Case 05** | Passive animation running without input consumption | `Partial` | `Partial` | None |
| **Case 06** | `INIT` scenario with valid non-black splash buffer | `Pass` | `Pass` | None |
| **Case 07** | `INIT` scenario with 100% black screen | `Partial` | `Partial` | None |
| **Case 08** | `INPUT_SMOKE` without input consumption | `Partial` | `Partial` | None |
| **Case 09** | `LONGRUNNING` with deadlocked guest thread | `Fail` | `Fail` | None |
| **Case 10** | `LONGRUNNING` with terminated thread | **`Partial`** | **`Pass` (CRITICAL DEFECT)** | **BUG FOUND** |
| **Case 11** | Strict mode with uncaught guest exception | `Fail` | `Fail` | None |

---

## 3. Root Cause Analysis: Bug #1 in `emulator.rs`

### The Vulnerability
During execution of `test_case_10_longrunning_with_empty_polling_terminated_thread_yields_partial`, the assertion failed:
```text
assertion `left == right` failed
  left: Pass
 right: Partial
```
The test constructed an emulator where a guest thread ran during initialization, executed some instructions, and subsequently terminated (`ThreadState::Terminated`). No other active threads existed in the virtual machine.

### Flawed Source Code (`crates/j2me-stdlib/src/emulator.rs`):
```rust
let thread_running = self.scheduler.threads.iter().any(|t| t.instructions_executed > 0)
    || self.scheduler.total_instructions() > 0;
```
Because `total_instructions() > 0` or `t.instructions_executed > 0` checks cumulative historical counters, `thread_running` evaluated to `true` forever, even if all threads were dead!

In the subsequent stability evaluation:
```rust
let stability_success = thread_running && !deadlock_suspected && ...;
```
Because `deadlock_suspected` was `false` (no threads were waiting on monitors) and `thread_running` was `true`, `stability_success` evaluated to `true`, and the scenario was falsely awarded `Pass`!

### The Fix
In `crates/j2me-stdlib/src/emulator.rs`:
```rust
// A thread is only actively running if it is in an executable, sleeping, or waiting state.
// Terminated threads must NOT count towards active stability.
let has_live_thread = self.scheduler.threads.iter().any(|t| {
    matches!(
        t.state,
        ThreadState::Ready | ThreadState::Running | ThreadState::Sleeping { .. } | ThreadState::Waiting { .. }
    )
});

let thread_running = (self.scheduler.threads.iter().any(|t| t.instructions_executed > 0)
    || self.scheduler.total_instructions() > 0)
    && has_live_thread;

let stability_success = has_live_thread && thread_running && !deadlock_suspected
    && (has_changed_frames || self.frame_count > 0);
```

### Verification of Resolution
After applying this fix, `cargo test --test observability_adversarial_tests` passed with **11/11 tests green**. A dead or terminated thread now correctly downgrades the verdict to `Partial` or `Fail`.
