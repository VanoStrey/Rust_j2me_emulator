#!/usr/bin/env bash
set -euo pipefail

# Gate G-07: Golden 100 Causal Gameplay Manifest & Regression Verifier
# Usage:
#   ./scripts/verify_golden_100.sh          # Validate manifest schema & portable paths
#   ./scripts/verify_golden_100.sh --run 10 # Also execute top 10 Golden ROMs via release `j2me-cli explore`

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
import json, os, re, subprocess, sys

manifest_path = sys.argv[1]
run_limit = int(sys.argv[2])

m = json.load(open(manifest_path, encoding="utf-8"))
roms = m.get("roms", [])
assert len(roms) == 100, f"Expected 100 Golden ROMs, found {len(roms)}"

# Portable ROM root resolution: J2ME_ROMS_DIR -> ../j2me_market/roms -> ./roms -> .
roms_root = os.environ.get("J2ME_ROMS_DIR")
if not roms_root:
    for candidate in ("../j2me_market/roms", "roms", "."):
        if os.path.isdir(candidate):
            roms_root = candidate
            break
    else:
        roms_root = "."

def resolve_jar(raw_path: str) -> str:
    if os.path.isabs(raw_path):
        return raw_path
    return os.path.join(roms_root, raw_path)

missing = []
resolved = []
for r in roms:
    assert r["verdict"] == "FullGameplayPass", f"{r['game_id']} verdict is {r['verdict']}"
    assert r["causal_reactions"] >= 1, f"{r['game_id']} has 0 causal reactions"
    assert r["unique_scenes"] >= 2, f"{r['game_id']} has < 2 scenes"
    assert not os.path.isabs(r["jar_path"]), f"{r['game_id']} uses non-portable absolute jar_path: {r['jar_path']}"
    jar_abs = resolve_jar(r["jar_path"])
    resolved.append((r, jar_abs))
    if not os.path.isfile(jar_abs):
        missing.append(jar_abs)

print(f"OK [G-07]: Manifest valid ({len(roms)} Golden ROMs, {m.get('zero_exception_roms')} zero-exception, {m.get('audio_active_roms')} audio-active, portable relative paths).")
if missing:
    print(f"INFO [G-07]: {len(missing)} ROM files not present under J2ME_ROMS_DIR='{roms_root}' (skipping live replay if --run not requested).")
    if run_limit > 0:
        sys.exit(1)

if run_limit > 0:
    cli = "./target/release/j2me-cli"
    if not os.path.isfile(cli):
        print(f"FAIL [G-07]: Release CLI binary not found at {cli}. Run `cargo build -p j2me-cli --release` first.", file=sys.stderr)
        sys.exit(1)
    subset = resolved[:run_limit]
    passed = 0
    for idx, (r, jar_abs) in enumerate(subset, 1):
        res = subprocess.run(
            [cli, "explore", jar_abs, "--ticks", "250", "--seed", "42"],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=90,
        )
        if res.returncode != 0:
            print(f"FAIL [G-07] [{idx}/{len(subset)}] {r['game_id']} exited with {res.returncode}")
            print(res.stdout[-500:])
            sys.exit(1)
        out = res.stdout
        verdict_m = re.search(r"Verdict:\s+(\S+)", out)
        ticks_m = re.search(r"Ticks Executed:\s+(\d+)", out)
        scenes_m = re.search(r"Unique Scenes:\s+(\d+)", out)
        react_m = re.search(r"Causal Reactions:\s+(\d+)", out)
        anom_m = re.search(r"Anomalies Found:\s+(\d+)", out)
        verdict = verdict_m.group(1) if verdict_m else "UNKNOWN"
        ticks = int(ticks_m.group(1)) if ticks_m else 0
        scenes = int(scenes_m.group(1)) if scenes_m else 0
        reactions = int(react_m.group(1)) if react_m else 0
        anomalies = int(anom_m.group(1)) if anom_m else -1
        if verdict != "FullGameplayPass" or ticks < 150 or scenes < 3 or reactions < 3 or anomalies != 0:
            print(f"FAIL [G-07] [{idx}/{len(subset)}] {r['game_id']}: verdict={verdict} ticks={ticks} scenes={scenes} reactions={reactions} anomalies={anomalies}")
            sys.exit(1)
        passed += 1
        print(f"  PASS [G-07] [{idx:02d}/{len(subset)}] {r['game_id']} ({verdict}, scenes={scenes}, reactions={reactions}, anomalies={anomalies})")
    print(f"=== Gate G-07 Live Replay Verification Passed ({passed}/{len(subset)}) ===")
PY
