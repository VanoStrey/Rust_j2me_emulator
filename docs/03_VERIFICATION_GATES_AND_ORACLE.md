# 03. Verification Gates & Adversarial Oracle Specification (`G-01..G-08`)

> **Status**: Canonical Specification  
> **Updated**: 2026-11-25  
> **Enforcement**: `./scripts/agent_check.sh` (fast local gate) & `j2me-cli --release` (corpus & replay oracle)

---

## 1. Automated Gate Matrix (`G-01..G-08`)

Every code change MUST pass the applicable automated gates with fresh exit code `0` **after** the final edit. Self-reported claims without reproducible gate execution are invalid.

| Gate ID | Gate Name | Scope & Enforcement Mechanism | Negative Control Requirement |
|---|---|---|---|
| **`G-01`** | **Doc-First & Spec Sync Gate** | Verifies canonical docs `docs/00..04` exist, archived docs carry `HISTORICAL / SUPERSEDED`, and `python3 scripts/generate_spec_matrix.py --check` confirms zero drift against `crates/`. | Modifying `native_bridge.rs`, `interpreter.rs`, or `j2me-wasm/src/lib.rs` without regenerating `01_SPEC_COMPLIANCE_MATRIX.md` MUST fail `agent_check.sh` with exit code `1`. |
| **`G-02`** | **Zero-Panic Guest Path Gate** | Static AST/regex check + adversarial bytecode/JAR/image/J2SS fuzzer verifying `0` `.unwrap()` / `.expect()` on guest-controlled paths in `interpreter.rs`, `frame.rs`, `instruction.rs`, `reader.rs`, and media/image decoders. | Feeding truncated `.class`, empty operand stack opcodes (`IAdd` on empty stack), corrupt `J2SS`, and 0-byte `.png`/`.jpg` MUST return `Err`/`StepResult::Error`, never panic. |
| **`G-03`** | **Exact GC Zero-Leak & Live Callback Gate** | Multi-cycle soak test (`>= 50` GC cycles) allocating transient `Sprite`, `Image`, `Form`, `List`, `Date`, `String`, `Group`, and `ByteArray` objects while keeping active `TimerTask`, `CommandListener` (`displayable_commands`), and `callSerially` (`ui_queue`) callbacks registered. | **1.** Post-GC live object count, `VmContext` map sizes, and `Heap::string_pool` size MUST converge to `O(1)` baseline (`0` monotonic growth).<br>**2.** Registered `CommandListener`, `TimerTask`, and `callSerially` MUST fire after `force_gc()`. |
| **`G-04`** | **WASM C-ABI Boundary Safety Gate** | Static check + unit fuzz suite on `crates/j2me-wasm/src/lib.rs` ensuring every `extern "C"` export accepting `*const T` or `*mut T` validates nullity, alignment, `checked_add` overflow, and tracked range (`validate_slice` / `validate_mut_slice`). | Passing `null`, `usize::MAX`, unaligned `0x1`, or untracked out-of-bounds pointers to `emu_read_audio_samples`, `emu_get_audio_stats`, `emu_load_jar`, `emu_import_rms`, or `emu_import_savestate` MUST safely return `0`/`null` without UB or trap. |
| **`G-05`** | **Workspace Type, Clippy & WASM Target Gate** | `cargo clippy --workspace --all-targets -- -D warnings` + `cargo check -p j2me-wasm --target wasm32-unknown-unknown` + unit/integration test suites across `j2me-core`, `j2me-stdlib`, `j2me-wasm`, and `j2me-cli`. | Any compiler warning, dead code, or `wasm32` `std::time::Instant` / host-only leak fails immediately. |
| **`G-06`** | **Bitwise Determinism & `J2SS` Roundtrip Gate** | Runs canonical `.jar` + deterministic input script for `N` ticks twice from cold boot AND once via mid-run `export_savestate` -> fresh VM `import_savestate` -> resume to tick `N`. | Framebuffer FNV-1a/SHA-256 hash at tick `N` across Run 1, Run 2, and Restored Run MUST match bit-for-bit; altering 1 input tick MUST change the final hash. |
| **`G-07`** | **Causal `PROVEN GAMEPLAY` Oracle** | Executes a title's Level-1 replay script (`Run_Positive`) alongside an identical-duration idle control (`Run_Negative` with `inputs: []` after boot/menu or zero gameplay inputs) in `--release`. | A title earns `PROVEN GAMEPLAY` **iff**:<br>1. `has_live_thread == true` & `uncaught_exceptions == 0` (`strict_mode = true`)<br>2. Visual entropy / non-blank pixels pass threshold inside Level 1 (past menus)<br>3. `FrameHash(Run_Positive) != FrameHash(Run_Negative)` AND `Run_Negative` fails the scenario's level-progression assertion. |
| **`G-08`** | **Batch Corpus Closure Gate** | Runs `j2me-cli --release` batch audit across the `j2me_market/roms/` corpus (`7,314` `.jar` files) recording crash/panic (`0` allowed), boot liveness, `strict_mode` exceptions, and framebuffer non-emptiness. | Terminated threads (`has_live_thread == false`), all-black/all-white framebuffers, or `Auto-Healing` fallbacks MUST be classified `FAIL` (never `PASS`). |

---

## 2. Classification Taxonomy for Game Compatibility

To prevent any recurrence of inflated compatibility reporting (see `docs/independent_verification/00_FINAL_VERDICT.md`), every tested ROM is assigned the highest strictly proven tier:

1. **`CRASH / FAIL`**: Host error, uncaught guest exception in `strict_mode`, zero live threads, or blank screen.
2. **`BOOT_VISUAL`**: MIDlet reaches non-blank rendered `Canvas`/`Form` with live threads for `>= 300` ticks, `0` uncaught exceptions.
3. **`PROVEN INPUT_SMOKE`**: Causal frame delta (`Hash_Input != Hash_Idle`) proven in title screen, language selector, or menu navigation, without yet entering interactive Level-1 simulation.
4. **`PROVEN GAMEPLAY`**: Causal frame delta + state progression proven **inside interactive Level 1 / match / race**, verified against a failing `inputs: []` negative control (`G-07`), deterministic across `3/3` runs (`G-06`), with valid audio synthesis where applicable.

### Current Verified Baseline (Pre-Stage 1, per `00_FINAL_VERDICT.md`)
- **`PROVEN GAMEPLAY` (3)**: `bounce_tales`, `gravity_defied`, `doom_rpg`.
- **`PROVEN INPUT_SMOKE` (5)**: `castlevania_oos`, `cyberpunk`, `heroes_lore`, `prince_of_persia_tt`, `allods`.

---

## 3. Standard Execution Commands

```bash
# Fast local gate (< 5s incremental): Docs + Static Guards + Clippy + WASM Check + Unit Tests
./scripts/agent_check.sh

# Full workspace regression suite (including integration & host-crash/GC suites)
cargo test --workspace

# Release WASM build & size audit
cargo build -p j2me-wasm --target wasm32-unknown-unknown --release
ls -lh target/wasm32-unknown-unknown/release/j2me_wasm.wasm

# Release CLI scenario verification with input causality
cargo run --release -p j2me-cli -- web/bounce_tales.jar --ticks 700 --input "60:down:FIRE,65:up:FIRE"
```
