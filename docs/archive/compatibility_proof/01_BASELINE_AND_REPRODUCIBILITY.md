> [!WARNING]
> **HISTORICAL / SUPERSEDED DOCUMENT**
> This report reflects an earlier development milestone and contains metrics or claims superseded by `docs/independent_verification/00_FINAL_VERDICT.md` and the canonical Omega specifications (`docs/00_OMEGA_VISION_AND_SCOPE.md` .. `docs/04_REVERSE_ROADMAP_AND_BACKLOG.md`).

# 01. Baseline & Reproducibility Guide
## Complete Technical Environment, Baseline Commits & Exact Reproduction Steps

---

## 1. Baseline Git Commits

Prior to modifications, both repositories were verified against their upstream origin main branches:

- **Project A — J2ME Market**:
  - Baseline Commit: `81b968de3321f0343f30f64aa6b77f6ed02342b8`
  - Repository URL: `https://github.com/VanoStrey/j2me_market`
  - Working Directory: `/Users/foolvan/Desktop/j2me_market`
  - Status: Clean baseline, verified against `origin/main`.

- **Project B — Rust J2ME Emulator**:
  - Baseline Commit: `7615e3c9f054c5845eac72985d94cd0c7595e01d`
  - Repository URL: `https://github.com/VanoStrey/Rust_j2me_emulator`
  - Working Directory: `/Users/foolvan/Desktop/Rust_j2me_emulator`
  - Status: Clean baseline, verified against `origin/main`.

---

## 2. Hardware and Software Environment

The verification and benchmarks were conducted on the following certified environment:

- **Operating System**: macOS (Darwin 24.6.0 arm64, Apple Silicon)
- **Rust Toolchain**: `rustc 1.91.0-nightly (a1e50529d 2025-08-05)` / `cargo 1.91.0-nightly`
- **Node.js Runtime**: `node v22.18.0`, `npm 10.9.2`
- **Python Runtime**: `Python 3.9.6` (standard macOS Python runtime)
- **Browser (Chrome)**: `Google Chrome 142.0.7444.175 (arm64)`
- **Browser (Safari)**: `Safari 27.0.1 (22625.1.29.11.28)` with `safaridriver`
- **WebAssembly Binaries**: `j2me_wasm.wasm` (2,825,346 bytes)

---

## 3. Step-by-Step Reproduction Commands

Every claim in this audit is fully reproducible using the commands detailed below.

### 3.1. Rust Emulator Full Unit & Integration Test Suite (205 tests)
```bash
cd /Users/foolvan/Desktop/Rust_j2me_emulator
cargo test --all-targets
```
*Expected Output*: `205 passed; 0 failed; 0 ignored; finished in ~1.86s`.

### 3.2. J2ME Market Backend Rust Test Suite (12 tests)
```bash
cd /Users/foolvan/Desktop/j2me_market/server_rust
cargo test
```
*Expected Output*: `12 passed; 0 failed; 0 ignored; finished in ~0.95s`.

### 3.3. J2ME Market Python Unit & Security Suite (37 tests)
```bash
cd /Users/foolvan/Desktop/j2me_market
python3 -m unittest discover -s scripts -p "test_*.py"
```
*Expected Output*: `Ran 11 tests in 0.001s ... OK`.

To execute the live HTTP security test against the active server:
```bash
python3 scripts/test_security.py
```
*Expected Output*: `26/26 PASSED` (verifying 403 on commercial ROMs, 401 on missing session token, 403 on cross-origin CSRF, and 400 on invalid host headers).

### 3.4. Commercial Game CLI Compatibility Scenarios (24 scenarios)
To execute all 24 automated scenarios across the 8 canonical titles:
```bash
cd /Users/foolvan/Desktop/Rust_j2me_emulator
for scenario in tests/scenarios/*.json; do
  cargo run --release -p j2me-cli -- scenario "$scenario"
done
```
*Expected Output*: All 24 scenarios output `[SCENARIO PASSED]` with `InpAff: True` on gameplay tests, non-black evolved framebuffer hashes, and 0 uncaught exceptions.

### 3.5. Headless Chrome Browser CDP E2E & Performance Benchmark (40 runs)
```bash
cd /Users/foolvan/Desktop/Rust_j2me_emulator
node scripts/benchmark_browser_performance.mjs
```
*Expected Output*: Launches Headless Chrome on CDP port 9260, runs 5 independent runs per game across all 8 games, generates `tests/results/compatibility_proof/browser_performance_benchmark.json`, and captures `tests/results/compatibility_proof/browser_performance_screenshot.png`.
