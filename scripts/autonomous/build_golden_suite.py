#!/usr/bin/env python3
"""Build stratified Golden Suite v2 (`testing/golden_suite_v2.json`) and capture
its deterministic baseline (`testing/golden_baseline.json`).

Composition (~36 games, runs in < 15s on 8 cores):
  - 9 flagship ROMs from `web/*.jar` (2D, Nokia UI, Audio, RMS, Platformers)
  - 27 stratified ROMs from `testing/golden_100_manifest.json` (audio-active,
    high-scene-count, and zero-exception diversity)
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

FLAGSHIP_WEB_ROMS = [
    ("bounce_tales", "web/bounce_tales.jar", "2d_platformer"),
    ("prince_sands", "web/prince_sands.jar", "2d_action"),
    ("castlevania", "web/castlevania.jar", "2d_action"),
    ("gravity_defied", "web/gravity_defied.jar", "2d_physics"),
    ("cyberpunk", "web/cyberpunk.jar", "nokia_audio"),
    ("doom_rpg", "web/doom_rpg.jar", "3d_raycast_rms"),
    ("heroes_lore", "web/heroes_lore.jar", "rpg_rms"),
    ("allods", "web/allods.jar", "nokia_rpg"),
    ("spyro", "web/spyro.jar", "2d_platformer"),
]


def resolve_roms_root(repo_root: Path) -> Path:
    env_dir = os.environ.get("J2ME_ROMS_DIR", "").strip()
    if env_dir:
        return Path(env_dir)
    market_dir = os.environ.get("J2ME_MARKET_DIR", "").strip()
    if market_dir:
        return Path(market_dir) / "roms"
    for candidate in (repo_root.parent / "j2me_market" / "roms", repo_root / "roms"):
        if candidate.is_dir():
            return candidate
    return repo_root.parent / "j2me_market" / "roms"


def resolve_jar_path(repo_root: Path, roms_root: Path, raw_path: str) -> Path:
    p = Path(raw_path)
    if p.is_absolute():
        return p
    direct = repo_root / p
    if direct.exists():
        return direct
    return roms_root / p


def normalize_portable_jar_path(repo_root: Path, roms_root: Path, raw_path: str) -> str:
    p = Path(raw_path)
    if not p.is_absolute():
        return p.as_posix()
    resolved = p.resolve()
    for base in (repo_root.resolve(), roms_root.resolve()):
        try:
            return resolved.relative_to(base).as_posix()
        except ValueError:
            pass
    return raw_path


def select_golden_suite(repo_root: Path, target_total: int = 36) -> list[dict[str, str]]:
    suite: list[dict[str, str]] = []
    seen_paths: set[str] = set()
    roms_root = resolve_roms_root(repo_root)

    for game_id, rel_path, category in FLAGSHIP_WEB_ROMS:
        abs_path = (repo_root / rel_path).resolve()
        if abs_path.exists():
            suite.append(
                {
                    "game_id": game_id,
                    "jar_path": rel_path,
                    "category": category,
                }
            )
            seen_paths.add(rel_path)

    g100_path = repo_root / "testing" / "golden_100_manifest.json"
    if g100_path.exists():
        g100 = json.loads(g100_path.read_text(encoding="utf-8"))
        roms = g100.get("roms", [])

        # Bucket 1: audio-active zero-exception ROMs (up to 10)
        audio_roms = [
            r
            for r in roms
            if float(r.get("audio_energy", 0.0)) > 0.05
            and int(r.get("swallowed_critical_exceptions", 0)) == 0
            and resolve_jar_path(repo_root, roms_root, r["jar_path"]).exists()
        ]
        # Bucket 2: high-scene-count zero-exception ROMs
        diverse_roms = [
            r
            for r in roms
            if int(r.get("swallowed_critical_exceptions", 0)) == 0
            and resolve_jar_path(repo_root, roms_root, r["jar_path"]).exists()
        ]
        diverse_roms.sort(
            key=lambda r: (-int(r.get("unique_scenes", 0)), -int(r.get("causal_reactions", 0)), r["game_id"])
        )

        for r in audio_roms[:10]:
            if len(suite) >= target_total:
                break
            p = normalize_portable_jar_path(repo_root, roms_root, r["jar_path"])
            if p not in seen_paths:
                seen_paths.add(p)
                suite.append(
                    {
                        "game_id": r["game_id"],
                        "jar_path": p,
                        "category": "golden100_audio",
                    }
                )

        for r in diverse_roms:
            if len(suite) >= target_total:
                break
            p = normalize_portable_jar_path(repo_root, roms_root, r["jar_path"])
            if p not in seen_paths:
                seen_paths.add(p)
                suite.append(
                    {
                        "game_id": r["game_id"],
                        "jar_path": p,
                        "category": "golden100_gameplay",
                    }
                )

    return suite


def main() -> int:
    parser = argparse.ArgumentParser(description="Build Golden Suite v2 manifest & baseline")
    parser.add_argument("--cli", default="./target/release/j2me-cli", help="Path to j2me-cli release binary")
    parser.add_argument("--ticks", type=int, default=200, help="Ticks per ROM for golden baseline")
    parser.add_argument("--seed", type=int, default=42, help="Deterministic seed")
    parser.add_argument("--jobs", type=int, default=8, help="Parallel worker count")
    parser.add_argument("--timeout-ms", type=int, default=8000, help="Per-ROM timeout in ms")
    parser.add_argument("--suite-out", default="testing/golden_suite_v2.json")
    parser.add_argument("--baseline-out", default="testing/golden_baseline.json")
    args = parser.parse_args()

    repo_root = Path.cwd()
    suite_entries = select_golden_suite(repo_root, target_total=36)
    if len(suite_entries) < 10:
        print(f"[GOLDEN ERROR] Only found {len(suite_entries)} ROMs; expected >= 10.", file=sys.stderr)
        return 1

    suite_doc = {
        "schema_version": 2,
        "generated_at_unix": int(time.time()),
        "ticks": args.ticks,
        "seed": args.seed,
        "total_roms": len(suite_entries),
        "roms": suite_entries,
    }
    suite_path = Path(args.suite_out)
    suite_path.parent.mkdir(parents=True, exist_ok=True)
    suite_path.write_text(json.dumps(suite_doc, indent=2), encoding="utf-8")
    print(f"[GOLDEN] Wrote {len(suite_entries)} ROMs to {suite_path}")

    tmp_jsonl = Path("target/autonomous/golden_baseline_run.jsonl")
    tmp_jsonl.parent.mkdir(parents=True, exist_ok=True)

    t0 = time.perf_counter()
    cmd = [
        args.cli,
        "bench",
        "--manifest",
        str(suite_path),
        "--jobs",
        str(args.jobs),
        "--ticks",
        str(args.ticks),
        "--seed",
        str(args.seed),
        "--timeout-ms",
        str(args.timeout_ms),
        "--out",
        str(tmp_jsonl),
    ]
    res = subprocess.run(cmd, check=False)
    elapsed = time.perf_counter() - t0
    if res.returncode != 0:
        print(f"[GOLDEN ERROR] j2me-cli bench exited with {res.returncode}", file=sys.stderr)
        return res.returncode

    roms_root = resolve_roms_root(repo_root)
    by_path: dict[str, dict[str, Any]] = {}
    for line in tmp_jsonl.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line:
            continue
        rec = json.loads(line)
        raw = rec["jar_path"]
        by_path[raw] = rec
        by_path[normalize_portable_jar_path(repo_root, roms_root, raw)] = rec
        by_path[str(Path(raw).resolve())] = rec

    baseline_entries: dict[str, dict[str, Any]] = {}
    for entry in suite_entries:
        resolved_entry = str(resolve_jar_path(repo_root, roms_root, entry["jar_path"]).resolve())
        rec = by_path.get(entry["jar_path"]) or by_path.get(resolved_entry)
        if not rec:
            continue
        baseline_entries[entry["game_id"]] = {
            "jar_path": entry["jar_path"],
            "category": entry["category"],
            "verdict": rec["verdict"],
            "failure_class": rec["failure_class"],
            "unique_scenes": rec["unique_scenes"],
            "causal_reactions": rec["causal_reactions"],
            "coverage_edges": rec["coverage_edges"],
            "audio_energy": round(float(rec["audio_energy"]), 6),
            "rms_writes": rec["rms_writes"],
            "swallowed_critical_exceptions": rec["swallowed_critical_exceptions"],
            "auto_healing_count": rec["auto_healing_count"],
            "uniform_color_stuck": rec.get("uniform_color_stuck", False),
            "final_frame_hash": rec.get("final_frame_hash", 0),
        }

    baseline_doc = {
        "schema_version": 2,
        "generated_at_unix": int(time.time()),
        "ticks": args.ticks,
        "seed": args.seed,
        "wall_sec": round(elapsed, 2),
        "total_roms": len(baseline_entries),
        "baselines": baseline_entries,
    }
    baseline_path = Path(args.baseline_out)
    baseline_path.write_text(json.dumps(baseline_doc, indent=2), encoding="utf-8")
    print(
        f"[GOLDEN] Captured baseline for {len(baseline_entries)} ROMs in {elapsed:.2f}s -> {baseline_path}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
