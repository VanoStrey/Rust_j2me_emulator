#!/usr/bin/env bash
set -eo pipefail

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

# 4. Zero production `.unwrap()` / `.expect()` across j2me-core, j2me-stdlib, and j2me-wasm
panic_sites = []
for crate in ("crates/j2me-core/src", "crates/j2me-stdlib/src", "crates/j2me-wasm/src"):
    for rs in sorted(Path(crate).rglob("*.rs")):
        prod = rs.read_text(encoding="utf-8").split("#[cfg(test)]")[0]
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

print("OK: Static guards passed (0 production .unwrap()/.expect() across core/stdlib/wasm, 0 unvalidated WASM ptrs, 0 static mut).")
PY

echo "=== [3/5] Gate G-05a: Workspace Clippy & Type Check (-D warnings) ==="
cargo clippy --workspace --all-targets --message-format=short -- -D warnings

echo "=== [4/5] Gate G-05b: WASM Target Compilation Check (wasm32-unknown-unknown) ==="
cargo check -p j2me-wasm --target wasm32-unknown-unknown --message-format=short

echo "=== [5/5] Gate G-05c: Core, Stdlib & WASM Unit Tests ==="
cargo test -p j2me-core --lib --quiet
cargo test -p j2me-stdlib --lib --quiet
cargo test -p j2me-wasm --lib --quiet

echo "=== Verification Suite Passed ==="
