#!/usr/bin/env bash
set -eo pipefail

# Ensure rustup toolchain (with wasm32-unknown-unknown target) takes precedence over Homebrew cargo/rustc
if command -v rustup >/dev/null 2>&1; then
  RUSTUP_BIN_DIR="$(dirname "$(rustup which cargo)")"
  export PATH="${RUSTUP_BIN_DIR}:${PATH}"
fi

echo "=== [1/3] Workspace Clippy & Type Check (-D warnings) ==="
cargo clippy --workspace --all-targets --message-format=short -- -D warnings

echo "=== [2/3] WASM Target Compilation Check (wasm32-unknown-unknown) ==="
cargo check -p j2me-wasm --target wasm32-unknown-unknown --message-format=short

echo "=== [3/3] Core & Stdlib Unit Tests ==="
cargo test -p j2me-core --lib --quiet
cargo test -p j2me-stdlib --lib --quiet
cargo test -p j2me-wasm --lib --quiet

echo "=== Verification Suite Passed ==="
