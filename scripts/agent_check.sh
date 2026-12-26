#!/usr/bin/env bash
set -eo pipefail

FULL_MODE=0
if [ "${1:-}" = "--full" ]; then
  FULL_MODE=1
fi

# Ensure rustup toolchain (with wasm32-unknown-unknown target) takes precedence over Homebrew cargo/rustc
if command -v rustup >/dev/null 2>&1; then
  RUSTUP_BIN_DIR="$(dirname "$(rustup which cargo)")"
  export PATH="${RUSTUP_BIN_DIR}:${PATH}"
fi

echo "=== [1/5] Gate G-01: Canonical Docs & Spec Matrix Sync ==="
for doc in \
  "AGENTS.md" \
  "README.md" \
  "docs/00_OMEGA_VISION_AND_SCOPE.md" \
  "docs/01_SPEC_COMPLIANCE_MATRIX.md" \
  "docs/02_VM_MEMORY_AND_HOTPATH_SPEC.md" \
  "docs/03_VERIFICATION_GATES_AND_ORACLE.md" \
  "docs/04_REVERSE_ROADMAP_AND_BACKLOG.md" \
  "docs/independent_verification/00_FINAL_VERDICT.md"; do
  if [ ! -s "$doc" ]; then
    echo "FAIL [G-01]: Missing or empty canonical document: $doc" >&2
    exit 1
  fi
done
python3 scripts/generate_spec_matrix.py --check

echo "=== [2/5] Gates G-02 & G-04: Static Architectural Guards ==="
python3 - <<'PY'
import re
import sys
from pathlib import Path

# 1. Archive hygiene: every markdown file in docs/archive must carry HISTORICAL / SUPERSEDED
for md in Path("docs/archive").rglob("*.md"):
    head = md.read_text(encoding="utf-8")[:500]
    if "HISTORICAL / SUPERSEDED" not in head:
        print(f"FAIL [G-01]: Archived file missing HISTORICAL / SUPERSEDED header: {md}", file=sys.stderr)
        sys.exit(1)

# 1b. AGENTS.md topology path integrity: every repo-local backtick path must exist
agents_text = Path("AGENTS.md").read_text(encoding="utf-8")
missing_agents_paths = []
for raw_p in sorted(set(re.findall(r"`((?:crates|docs|scripts|web)/[^`\s,{}\*]+)`", agents_text))):
    if not Path(raw_p).exists():
        missing_agents_paths.append(raw_p)
if missing_agents_paths:
    print(
        f"FAIL [G-01]: AGENTS.md references non-existent paths ({len(missing_agents_paths)}: {missing_agents_paths})",
        file=sys.stderr,
    )
    sys.exit(1)

# 2. Zero `static mut` in j2me-wasm
wasm_src = Path("crates/j2me-wasm/src/lib.rs").read_text(encoding="utf-8")
wasm_prod = wasm_src.split("#[cfg(test)]")[0]
if re.search(r"\bstatic\s+mut\b", wasm_prod):
    print("FAIL [G-04]: Forbidden `static mut` detected in crates/j2me-wasm/src/lib.rs", file=sys.stderr)
    sys.exit(1)

# 3. Zero unvalidated pointer C-ABI exports in j2me-wasm
unvalidated = []
for ch in wasm_prod.split("#[no_mangle]")[1:]:
    m = re.search(r'pub extern "C" fn ([a-zA-Z0-9_]+)\(([^)]*)\)', ch)
    if not m:
        continue
    fn_name, params = m.group(1), m.group(2)
    if ("*const" in params or "*mut" in params) and fn_name != "emu_free_buffer":
        if not any(
            tok in ch
            for tok in ("validate_slice", "validate_mut_slice", "is_valid_memory_range", "emu_load_jar_with_filename")
        ):
            unvalidated.append(fn_name)
if unvalidated:
    print(
        f"FAIL [G-04]: Unvalidated WASM pointer exports forbidden ({len(unvalidated)}: {unvalidated})",
        file=sys.stderr,
    )
    sys.exit(1)

# 4. Zero production `.unwrap()` / `.expect()` across j2me-core, j2me-stdlib, j2me-wasm, and j2me-cli/mcp
panic_sites = []
for crate in (
    "crates/j2me-core/src",
    "crates/j2me-stdlib/src",
    "crates/j2me-wasm/src",
    "crates/j2me-cli/src/mcp",
):
    for rs in sorted(Path(crate).rglob("*.rs")):
        text = rs.read_text(encoding="utf-8")
        if text.lstrip().startswith("#![cfg(test)]"):
            continue
        prod = text.split("#[cfg(test)]")[0]
        for idx, line in enumerate(prod.splitlines(), start=1):
            code = line.split("//")[0]
            if ".unwrap()" in code or ".expect(" in code:
                panic_sites.append(f"{rs}:{idx}: {line.strip()}")

if panic_sites:
    print(
        f"FAIL [G-02]: Forbidden production .unwrap()/.expect() found ({len(panic_sites)} sites):\n  "
        + "\n  ".join(panic_sites[:10]),
        file=sys.stderr,
    )
    sys.exit(1)

# 5. Zero hardcoded personal machine paths in tracked code (crates/, scripts/, testing/)
import subprocess
forbidden_prefix = "/Users/" + "foolvan"
tracked_files = subprocess.check_output(
    ["git", "ls-files", "crates/", "scripts/", "testing/"],
    text=True,
).splitlines()
hardcoded_path_hits = []
for rel in tracked_files:
    p = Path(rel)
    if not p.is_file() or p.suffix == ".pyc" or "__pycache__" in p.parts:
        continue
    try:
        text = p.read_text(encoding="utf-8", errors="ignore")
    except OSError:
        continue
    for idx, line in enumerate(text.splitlines(), start=1):
        if forbidden_prefix in line:
            hardcoded_path_hits.append(f"{rel}:{idx}: {line.strip()[:120]}")

if hardcoded_path_hits:
    print(
        f"FAIL [G-02]: Hardcoded non-portable user paths found ({len(hardcoded_path_hits)} sites):\n  "
        + "\n  ".join(hardcoded_path_hits[:10]),
        file=sys.stderr,
    )
    sys.exit(1)

print("OK: Static guards passed (AGENTS.md paths valid, 0 production .unwrap()/.expect() across core/stdlib/wasm/mcp, 0 unvalidated WASM ptrs, 0 static mut, 0 hardcoded user paths).")
PY

echo "=== [3/5] Gate G-05a: Workspace Clippy & Type Check (-D warnings) ==="
cargo clippy --workspace --all-targets --message-format=short -- -D warnings

echo "=== [4/5] Gate G-05b: WASM Target Compilation Check (wasm32-unknown-unknown) ==="
cargo check -p j2me-wasm --target wasm32-unknown-unknown --message-format=short

echo "=== [5/5] Gate G-05c: Unit, MCP/CLI & Core Integration Tests ==="
if [ "$FULL_MODE" -eq 1 ]; then
  cargo test --workspace --quiet
else
  cargo test -p j2me-core --lib --quiet
  cargo test -p j2me-stdlib --lib --quiet
  cargo test -p j2me-wasm --lib --quiet
  cargo test -p j2me-cli --bins --quiet -- --skip test_live_go_explore_on_bounce_tales_and_j2ss_roundtrip
  cargo test -p j2me-stdlib \
    --test gc_native_memory \
    --test stage2_strict_jvm_spec \
    --test stage3_hotpath_perf \
    --test stage4_media_3d_fonts \
    --test stage4_missing_apis \
    --test stage5_rewind_and_profiles \
    --test active_rendering_fixtures \
    --test observability_adversarial_tests \
    --test runtime_observability_tests \
    --test sprite_transform_table_test \
    --test whitebox_perception_tests \
    --test audio_excellence_suite \
    --test m3d_excellence_suite \
    --test rms_adversarial_tests \
    --test host_crash_regressions \
    --test cluster_blocker_regressions \
    --test wave1_hardening_regressions \
    --quiet
fi

echo "=== Verification Suite Passed ==="
