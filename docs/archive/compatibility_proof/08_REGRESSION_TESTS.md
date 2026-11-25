> [!WARNING]
> **HISTORICAL / SUPERSEDED DOCUMENT**
> This report reflects an earlier development milestone and contains metrics or claims superseded by `docs/independent_verification/00_FINAL_VERDICT.md` and the canonical Omega specifications (`docs/00_OMEGA_VISION_AND_SCOPE.md` .. `docs/04_REVERSE_ROADMAP_AND_BACKLOG.md`).

# 08. Regression Test Catalog
## Detailed Inventory of Automated Unit, Integration, Scenario & Security Tests

---

## 1. Test Suite Summary & Reconciliation of Test Counts

### Test Count Reconciliation
In previous audit notes, an arithmetic discrepancy appeared between "243" and "254" tests:
- The count of **243** was derived by summing: 205 (Rust emulator) + 12 (Rust backend) + 26 (Python security tests) = 243. This mistakenly omitted the **11 unit tests** in `j2me_market/scripts/test_unit.py` (243 + 11 = 254).
- During this hardening phase, **3 new regression tests** were authored in `Rust_j2me_emulator`:
  1. `test_rms_deserialize_malformed_truncated_rejected` in `record_store.rs`
  2. `test_rms_crud_and_enumeration` in `record_store.rs`
  3. `test_emu_tick_advances_virtual_clock_by_milliseconds` in `runtime_observability_tests.rs`

The reconciled, verified test inventory across both projects is:
- **Rust J2ME Emulator Workspace (`cargo test --workspace`)**: **208 tests** (0 failed, 1 ignored)
- **J2ME Market Backend Rust (`cargo test` in `server_rust`)**: **12 tests** (0 failed)
- **J2ME Market Python Unit Suite (`unittest` in `scripts/test_unit.py`)**: **11 tests** (0 failed)
- **Subtotal Automated Unit & Integration Tests**: **231 tests** (100% pass)
- **J2ME Market Live Security Suite (`python3 scripts/test_security.py`)**: **26 tests** (29 assertions, 100% pass)
- **Total Automated Test Assertions**: **257 test assertions** (100% pass)
- **Automated Differential Scenarios (`j2me-cli scenario`)**: **24 scenarios** (100% pass)

---

## 2. Rust Emulator Test Inventory (208 tests)

### 2.1. `j2me-core` (27 unit tests)
- Classfile parsing, constant pool resolution, bytecode verification, interpreter instructions (`iadd`, `imul`, `invokevirtual`, `lookupswitch`), green thread context switching, monitor synchronization, rational clock accumulation without drift over 216,000 frames.

### 2.2. `j2me-stdlib` (83 unit tests)
- CLDC 1.1 standard library (`java.lang`, `java.util`, `java.io`), MIDP 2.0 (`javax.microedition.midlet`, `javax.microedition.lcdui`), Record Management System (`javax.microedition.rms`), Nokia UI APIs (`com.nokia.mid.ui.DirectGraphics`, `FullCanvas`).
- **NEW**: `test_rms_deserialize_malformed_truncated_rejected`: Proves strict bounds checking and explicit error propagation on truncated records.
- **NEW**: `test_rms_crud_and_enumeration`: Proves RecordStore create, read, update, delete, and enumeration consistency.

### 2.3. `j2me-cli` (18 unit tests)
- CLI argument parsing, scenario schema validation, headless runner initialization, checkpoint comparator, fuzzer agent reproducibility, chaos monkey inputs.

### 2.4. Integration Regression Suites (80 tests)
- `crates/j2me-stdlib/tests/cluster_blocker_regressions.rs` (48 tests):
  - Comprehensive regressions covering sprite transforms, clipping rectangles, text wrap boundaries, and color math.
- `crates/j2me-stdlib/tests/runtime_observability_tests.rs` (9 tests):
  - `test_framebuffer_published_vs_changed_distinction`
  - `test_input_delivered_vs_input_affected_game_state_distinction`
  - `test_auto_healing_recorded_and_prevents_false_pass`
  - `test_guest_exception_preserves_full_stack_trace_and_bytecode_pc`
  - `test_strict_mode_prevents_auto_healing_and_returns_unhandled_exception`
  - `test_gameplay_scenario_requires_input_reaction_and_progress_for_pass`
  - `test_rms_observability_true_round_trip`
  - `test_sprite_set_transform_preserves_reference_pixel_position`
  - **NEW**: `test_emu_tick_advances_virtual_clock_by_milliseconds`: Proves that `emu_tick(16.66667)` advances the virtual clock by milliseconds (~16ms per frame, 60 ticks = exactly 1000ms), catching unit mismatch regressions.
- `crates/j2me-stdlib/tests/exception_classification.rs` (6 tests)
- `crates/j2me-stdlib/tests/host_crash_regressions.rs` (6 tests)
- `crates/j2me-stdlib/tests/resource_resolution.rs` (6 tests)
- `crates/j2me-stdlib/tests/sprite_transform_table_test.rs` (4 tests)
- `crates/j2me-stdlib/tests/gc_native_memory.rs` (1 test)

---

## 3. J2ME Market Backend Tests (12 tests)

### `server_rust/src/util.rs` & `server_rust/src/state.rs`:
1. `test_canonical_slug`: URL alias normalization.
2. `test_serve_file_secure_blocks_traversal_and_hidden`: Path traversal (`../`, `..\\`, null bytes, dotfiles) prevention.
3. `test_rand_u64_entropy`: Randomness entropy check.
4. `test_expand_includes`: HTML component pipeline templating.
5. `test_process_asset_hashes`: Cache busting asset SHA-256 generation.
6. `test_ssr_xss_prevention_in_title_and_meta`: SSR HTML sanitization against XSS.
7. `test_generate_secure_token`: **CSPRNG session token validation (64-char hex strictly from `/dev/urandom` without fallbacks)**.
8. `test_constant_time_eq`: Constant-time string equality preventing timing side-channel attacks.
9. `test_is_allowed_host`: Host header validation preventing DNS rebinding.
10. `test_is_allowed_origin`: Strict Origin header parsing and validation.
11. `test_is_allowed_public_rom`: Public ROM distribution allowlist enforcement.
12. `test_session_token_validation`: Session token lifecycle and unauthorized token rejection.

---

## 4. J2ME Market Python Unit Tests (11 tests)

Located in `scripts/test_unit.py`:
1. `test_slug_generation_and_aliases`: Verifies canonical slug generation across 7,296 catalog titles.
2. `test_jad_parsing_with_bom_and_continuations`: Verifies JAD line unfolding and UTF-8 BOM stripping.
3. `test_manifest_fallback_extraction`: Verifies manifest parser fallbacks.
4. `test_resolution_detection_hierarchy`: Verifies detection hierarchy: JAD -> Manifest -> Nokia UI -> Assets -> Fallback.
5. `test_unified_index_integrity`: Validates 0 missing JARs or malformed entries in the unified index.
6. `test_byor_instructions_payload`: Validates BYOR guidance formatting on 403 responses.
7. `test_rms_path_sanitization`: Verifies directory boundary enforcement on RMS paths.
8. `test_mime_type_resolution`: Validates correct Content-Type for `.wasm`, `.jar`, `.jad`.
9. `test_server_timing_headers`: Verifies execution timing telemetry injection.
10. `test_etag_cache_validation`: Verifies 304 Not Modified conditional requests.
11. `test_freej2me_isolation`: Verifies that FreeJ2ME fallback does not corrupt WASM state.

---

## 5. J2ME Market Python Live Security Suite (26 tests, 29 assertions)

Located in `scripts/test_security.py`:
- Static File Traversal & Sensitive File Exposure (11 tests): Blocks `/run_market.py`, `scripts/`, `rms/`, `roms/`, `.git`, encoded traversals.
- API Parameter & Injection Validation (4 tests): Directory traversal in slug, shell metacharacters, space encoding, non-existent slugs.
- Key Input Validation (4 tests): Out-of-bounds keycodes, non-integer codes, invalid actions.
- Cross-Origin & DNS Rebinding Defenses (3 tests): Evil origin rejection, cross-site fetch rejection, spoofed Host header rejection.
- Sound API Validation (1 test): Invalid sound actions.
- Commercial ROM Public Distribution Shutdown (4 tests): **HTTP 403 Forbidden verification on `/roms/cyberpunk.jar`**, `/roms/bounce_tales.jar`, `/roms/allods.jar`, `/roms/god_of_war.jar`.
- Session-Bound RMS Authorization (2 tests): **Rejection of `/api/rms/export` without valid session token (HTTP 401)**.
- Security Headers Verification: Confirms `nosniff`, `SAMEORIGIN`, `strict-origin-when-cross-origin` on responses.
