#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

REBUILD=0
if [[ "${1:-}" == "--rebuild" ]]; then
  REBUILD=1
fi

mkdir -p .spannercg

RA="$(rustup which rust-analyzer 2>/dev/null || command -v rust-analyzer || true)"
if [[ -z "$RA" ]]; then
  echo "error: rust-analyzer not found (install via: rustup component add rust-analyzer)" >&2
  exit 1
fi
if ! command -v spannercg >/dev/null 2>&1; then
  echo "error: spannercg CLI not found" >&2
  exit 1
fi

echo "[1/2] Generating Rust SCIP (workspace)..."
"$RA" scip . --output .spannercg/rust.scip --exclude-vendored-libraries

if [[ "$REBUILD" -eq 1 ]]; then
  echo "[2/2] Rebuilding Rust_j2me_emulator in SpannerCG..."
  spannercg drop-repo VanoStrey/Rust_j2me_emulator --yes 2>/dev/null || spannercg drop-repo VanoStrey/Rust_j2me_emulator
  spannercg index --scip .spannercg/rust.scip --store-source
else
  echo "[2/2] Syncing Rust_j2me_emulator into SpannerCG..."
  spannercg sync --scip .spannercg/rust.scip
fi
