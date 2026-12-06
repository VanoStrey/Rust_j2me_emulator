#!/usr/bin/env bash
set -euo pipefail

# Gate G-07: Golden 100 Causal Gameplay Manifest & Regression Verifier
# Usage:
#   ./scripts/verify_golden_100.sh          # Validate manifest schema & ROM presence
#   ./scripts/verify_golden_100.sh --run 10 # Also execute top 10 Golden ROMs via release j2me-cli

MANIFEST="testing/golden_100_manifest.json"
RUN_LIMIT=0
if [ "${1:-}" = "--run" ]; then
  RUN_LIMIT="${2:-10}"
fi

if [ ! -s "$MANIFEST" ]; then
  echo "FAIL [G-07]: Missing $MANIFEST" >&2
  exit 1
fi

python3 - "$MANIFEST" "$RUN_LIMIT" <<'PY'
import json, os, subprocess, sys

manifest_path = sys.argv[1]
run_limit = int(sys.argv[2])

m = json.load(open(manifest_path, encoding="utf-8"))
roms = m.get("roms", [])
assert len(roms) == 100, f"Expected 100 Golden ROMs, found {len(roms)}"

missing = []
for r in roms:
    assert r["verdict"] == "FullGameplayPass", f"{r['game_id']} verdict is {r['verdict']}"
    assert r["causal_reactions"] >= 1, f"{r['game_id']} has 0 causal reactions"
    assert r["unique_scenes"] >= 2, f"{r['game_id']} has < 2 scenes"
    if not os.path.isfile(r["jar_path"]):
        missing.append(r["jar_path"])

print(f"OK [G-07]: Manifest valid ({len(roms)} Golden ROMs, {m.get('zero_exception_roms')} zero-exception, {m.get('audio_active_roms')} audio-active).")
if missing:
    print(f"WARN [G-07]: {len(missing)} ROM paths not found locally (skipping live run if missing).")
    if run_limit > 0:
        sys.exit(1)

if run_limit > 0:
    cli = "./target/release/j2me-cli"
    if not os.path.isfile(cli):
        print(f"FAIL [G-07]: Release CLI binary not found at {cli}. Run `cargo build -p j2me-cli --release` first.", file=sys.stderr)
        sys.exit(1)
    subset = roms[:run_limit]
    passed = 0
    for idx, r in enumerate(subset, 1):
        res = subprocess.run(
            [cli, r["jar_path"], "--ticks", "120", "--dump-dir", f"target/audit/g07_{r['game_id']}"],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=60,
        )
        if res.returncode != 0:
            print(f"FAIL [G-07] [{idx}/{len(subset)}] {r['game_id']} exited with {res.returncode}")
            print(res.stdout[-500:])
            sys.exit(1)
        passed += 1
        print(f"  PASS [G-07] [{idx:02d}/{len(subset)}] {r['game_id']}")
    print(f"=== Gate G-07 Live Replay Verification Passed ({passed}/{len(subset)}) ===")
PY
