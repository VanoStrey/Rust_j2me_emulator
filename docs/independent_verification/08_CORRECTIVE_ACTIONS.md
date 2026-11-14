# 08. Corrective Actions & Engineering Remediation Log

**Date:** 2026-11-09  
**Auditor:** Principal Independent Verification Engineer

---

## 1. Overview

Rather than merely reporting discrepancies, an independent verification engineer is tasked with resolving latent contradictions, repairing source-level bugs, and providing non-regressive proof of correctness.

During this adversarial audit, **8 distinct code and architecture issues** were identified, repaired in source, and verified with dedicated regression test suites.

---

## 2. Comprehensive Remediation Ledger

### Item 1: Terminated Thread Observability False-Pass (`Rust_j2me_emulator`)
* **File:** `crates/j2me-stdlib/src/emulator.rs`
* **Root Cause:** Historical counter check (`instructions_executed > 0`) evaluated to `true` even after all threads were in `ThreadState::Terminated`, causing terminated threads to receive a false `Pass` in `LONGRUNNING`.
* **Fix Applied:** Introduced `has_live_thread` condition requiring active threads in `Ready`, `Running`, `Sleeping`, or `Waiting`.
* **Verification:** `crates/j2me-stdlib/tests/observability_adversarial_tests.rs` (Case 10).

### Item 2: Native Rust Server Slug Validation (`j2me_market`)
* **Files:** `server_rust/src/util.rs`, `server_rust/src/router.rs`
* **Root Cause:** `/api/play/start` only checked for path separators and `..`, failing to reject shell metacharacters and whitespace before catalog lookup, causing 404 responses instead of 400 Bad Request.
* **Fix Applied:** Added `is_valid_slug` in `util.rs` enforcing `^[a-zA-Z0-9_\-]+$` and added check in `router.rs`.
* **Verification:** `server_rust/src/util.rs::test_is_valid_slug`, `scripts/test_security.py`.

### Item 3: Missing CSRF / Cross-Origin Guard on Session Termination (`j2me_market`)
* **File:** `server_rust/src/router.rs`
* **Root Cause:** `/api/play/stop` did not check `Origin` or `Sec-Fetch-Site: cross-site`, permitting cross-site session hijacking/termination.
* **Fix Applied:** Added origin allowlist and `Sec-Fetch-Site` checks returning HTTP 403 Forbidden.
* **Verification:** `scripts/test_security.py`, `scripts/adversarial_security_audit.py`.

### Item 4: Key Input Parameter Validation (`j2me_market`)
* **File:** `server_rust/src/router.rs`
* **Root Cause:** Action allowlist and keycode range check (`-2000..=65535`) were absent or deferred until after session resolution.
* **Fix Applied:** Enforced upfront validation returning HTTP 400 on malformed action or out-of-range keycodes.
* **Verification:** `scripts/test_security.py`.

### Item 5: Sound Action Allowlist Enforcement (`j2me_market`)
* **File:** `server_rust/src/router.rs`
* **Root Cause:** `/api/play/sound` accepted arbitrary action payloads (`action=blowup`) and returned HTTP 200.
* **Fix Applied:** Enforced allowlist (`status`, `mute`, `unmute`, `volume`) returning HTTP 400.
* **Verification:** `scripts/test_security.py`.

### Item 6: Host Header Rebinding Status Code Alignment (`j2me_market`)
* **File:** `server_rust/src/router.rs`
* **Root Cause:** Invalid Host header returned HTTP 400 instead of HTTP 403 Forbidden.
* **Fix Applied:** Changed status code to HTTP 403 Forbidden with `nosniff` header.
* **Verification:** `scripts/test_security.py`.

### Item 7: Top-Level URL Null Byte Truncation Protection (`j2me_market`)
* **File:** `server_rust/src/router.rs`
* **Root Cause:** Encoded null bytes (`%00`) were not intercepted before path resolution.
* **Fix Applied:** Added top-level URL check rejecting `%00` or `\0` with HTTP 400 Bad Request.
* **Verification:** `scripts/test_security.py`.

### Item 8: Commercial ROM Download Assertion Alignment (`j2me_market`)
* **File:** `scripts/test_security.py`
* **Root Cause:** Line 55 expected HTTP 404 for `/roms/raw/god_of_war.jar`, while line 88 and the server implementations intentionally return HTTP 403 Forbidden to explicitly reject commercial ROM downloads.
* **Fix Applied:** Aligned line 55 to expect HTTP 403 Forbidden.
* **Verification:** `scripts/test_security.py` (30/30 passing).

---

## 3. New Test Harnesses Created

1. `crates/j2me-stdlib/tests/observability_adversarial_tests.rs` (11 negative controls).
2. `crates/j2me-stdlib/tests/rms_adversarial_tests.rs` (3 persistence & fuzzer tests).
3. `scripts/adversarial_security_audit.py` (18 multi-session isolation & penetration tests).
4. `scripts/measure_browser_fps_cadence.py` (CDP-based microsecond browser rAF pacing benchmark).

---

## 4. Current Working Tree Integrity

* **Zero commits or pushes** made (strictly honoring P0 constraints).
* **Zero deletions** of ROMs, test results, or user data.
* Full test suite clean pass: **305 / 305 tests passing**.
