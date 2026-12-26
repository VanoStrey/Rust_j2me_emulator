#!/usr/bin/env python3
"""Unified verification gate for autonomous emulator fixes (`emu_verify.py`).

Executes in order:
  1. `anti_cheat_diff.py` (blocks empty stubs, game hardcoding, oracle/test weakening)
  2. Build `j2me-cli` (release) and run `testing/golden_suite_v2.json` against
     `testing/golden_baseline.json` (0 regressions allowed, < 30s)
  3. Optional target cluster verification (`--triage-queue` + `--cluster-id`)
  4. `./scripts/agent_check.sh` (or `--full`)

Exits 0 ONLY when every gate passes.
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

VERDICT_RANK = {
    "FULL_GAMEPLAY_PASS": 5,
    "MENU_REACHED_PASS": 4,
    "SPLASH_LOOP_SUSPICIOUS": 3,
    "SILENT_EXCEPTION_FAILURE": 2,
    "HARD_ANOMALY": 1,
    "LOAD_ERROR": 0,
    "PANIC": 0,
}


def _resolve_portable_jar(raw_path: str) -> str:
    p = Path(raw_path)
    if p.is_absolute() or p.exists():
        return str(p.resolve())
    roms_env = os.environ.get("J2ME_ROMS_DIR", "").strip()
    roms_root = Path(roms_env) if roms_env else Path(os.environ.get("J2ME_MARKET_DIR", "../j2me_market")) / "roms"
    cand = roms_root / p
    if cand.exists():
        return str(cand.resolve())
    return str(p)


def run_step(label: str, cmd: list[str]) -> tuple[bool, float, str]:
    t0 = time.perf_counter()
    res = subprocess.run(cmd, capture_output=True, text=True, check=False)
    dt = time.perf_counter() - t0
    ok = res.returncode == 0
    combined = (res.stdout + "\n" + res.stderr).strip()
    status = "PASS" if ok else f"FAIL (exit {res.returncode})"
    print(f"[VERIFY] {label}: {status} ({dt:.2f}s)")
    if not ok:
        tail = "\n".join(combined.splitlines()[-25:])
        print(tail)
    return ok, dt, combined


def compare_golden(baseline_path: Path, run_jsonl: Path) -> list[str]:
    base_doc = json.loads(baseline_path.read_text(encoding="utf-8"))
    baselines: dict[str, dict[str, Any]] = base_doc.get("baselines", {})

    actual_by_path: dict[str, dict[str, Any]] = {}
    actual_by_name: dict[str, dict[str, Any]] = {}
    for line in run_jsonl.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line:
            continue
        rec = json.loads(line)
        raw = rec["jar_path"]
        actual_by_path[raw] = rec
        actual_by_path[_resolve_portable_jar(raw)] = rec
        actual_by_name[Path(raw).name] = rec

    regressions: list[str] = []
    for game_id, base in baselines.items():
        base_jar = base["jar_path"]
        act = (
            actual_by_path.get(base_jar)
            or actual_by_path.get(_resolve_portable_jar(base_jar))
            or actual_by_name.get(Path(base_jar).name)
        )
        if not act:
            regressions.append(f"{game_id}: missing from bench run")
            continue

        b_rank = VERDICT_RANK.get(base["verdict"], 0)
        a_rank = VERDICT_RANK.get(act["verdict"], 0)
        if a_rank < b_rank:
            regressions.append(
                f"{game_id}: verdict degraded {base['verdict']} -> {act['verdict']} ({act.get('root_cause_key')})"
            )

        if int(act["unique_scenes"]) < int(base["unique_scenes"]):
            regressions.append(
                f"{game_id}: unique_scenes regressed {base['unique_scenes']} -> {act['unique_scenes']}"
            )

        if int(act["causal_reactions"]) < int(base["causal_reactions"]):
            regressions.append(
                f"{game_id}: causal_reactions regressed {base['causal_reactions']} -> {act['causal_reactions']}"
            )

        if int(act["swallowed_critical_exceptions"]) > int(base["swallowed_critical_exceptions"]):
            regressions.append(
                f"{game_id}: swallowed_critical_exceptions increased "
                f"{base['swallowed_critical_exceptions']} -> {act['swallowed_critical_exceptions']}"
            )

        if int(act["auto_healing_count"]) > int(base["auto_healing_count"]):
            regressions.append(
                f"{game_id}: auto_healing_count increased "
                f"{base['auto_healing_count']} -> {act['auto_healing_count']}"
            )

        base_audio = float(base["audio_energy"])
        act_audio = float(act["audio_energy"])
        if base_audio > 0.01 and act_audio < base_audio * 0.5:
            regressions.append(
                f"{game_id}: audio_energy dropped {base_audio:.4f} -> {act_audio:.4f}"
            )

        if int(act["rms_writes"]) < int(base["rms_writes"]):
            regressions.append(
                f"{game_id}: rms_writes regressed {base['rms_writes']} -> {act['rms_writes']}"
            )

        base_cov = int(base["coverage_edges"])
        act_cov = int(act["coverage_edges"])
        if base_cov >= 20 and act_cov < int(base_cov * 0.90):
            regressions.append(
                f"{game_id}: coverage_edges dropped >10% ({base_cov} -> {act_cov})"
            )

        if not base.get("uniform_color_stuck", False) and act.get("uniform_color_stuck", False):
            regressions.append(f"{game_id}: regressed into uniform_color_stuck screen")

    return regressions


def verify_target_cluster(
    cli_path: str, triage_queue_path: Path, cluster_id: str, jobs: int
) -> tuple[bool, list[str]]:
    queue = json.loads(triage_queue_path.read_text(encoding="utf-8"))
    target = next((c for c in queue.get("clusters", []) if c.get("cluster_id") == cluster_id), None)
    if not target:
        return False, [f"Cluster {cluster_id} not found in {triage_queue_path}"]

    rep_roms = target.get("representative_roms", [])
    if not rep_roms:
        return False, [f"Cluster {cluster_id} has no representative ROMs"]

    tmp_manifest = Path(f"target/autonomous/cluster_{cluster_id}_manifest.json")
    tmp_out = Path(f"target/autonomous/cluster_{cluster_id}_verify.jsonl")
    tmp_manifest.parent.mkdir(parents=True, exist_ok=True)
    tmp_manifest.write_text(json.dumps([r["jar_path"] for r in rep_roms]), encoding="utf-8")

    ok, _, _ = run_step(
        f"Target cluster {cluster_id} re-bench ({len(rep_roms)} ROMs)",
        [
            cli_path,
            "bench",
            "--manifest",
            str(tmp_manifest),
            "--jobs",
            str(min(jobs, len(rep_roms))),
            "--ticks",
            "200",
            "--seed",
            "42",
            "--strict",
            "--out",
            str(tmp_out),
        ],
    )
    if not ok:
        return False, ["Cluster bench command failed"]

    old_key = target["root_cause_key"]
    improved = 0
    notes: list[str] = []
    for line in tmp_out.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        rec = json.loads(line)
        resolved = rec["root_cause_key"] != old_key
        not_black = rec["failure_class"] not in ("BlackScreen", "HostPanic", "WallTimeout")
        if resolved and not_black:
            improved += 1
        notes.append(
            f"{rec['slug']}: {rec['verdict']} | {rec['failure_class']} | scenes={rec['unique_scenes']} | {rec['root_cause_key']}"
        )

    needed = min(2, len(rep_roms))
    if improved < needed:
        notes.append(f"Only {improved}/{len(rep_roms)} ROMs improved out of {old_key} (need >= {needed})")
        return False, notes
    return True, notes


def main() -> int:
    parser = argparse.ArgumentParser(description="Unified verification gate for autonomous fixes")
    parser.add_argument("--base", default="HEAD", help="Git base ref for anti_cheat_diff")
    parser.add_argument("--allow-oracle-edits", action="store_true")
    parser.add_argument("--skip-build", action="store_true", help="Skip cargo build --release -p j2me-cli")
    parser.add_argument("--full-agent-check", action="store_true", help="Run ./scripts/agent_check.sh --full")
    parser.add_argument("--jobs", type=int, default=8)
    parser.add_argument("--suite", default="testing/golden_suite_v2.json")
    parser.add_argument("--baseline", default="testing/golden_baseline.json")
    parser.add_argument("--triage-queue", default=None)
    parser.add_argument("--cluster-id", default=None)
    args = parser.parse_args()

    t_all = time.perf_counter()

    # 1. Anti-cheat diff check
    ac_cmd = ["python3", "scripts/autonomous/anti_cheat_diff.py", "--base", args.base]
    if args.allow_oracle_edits:
        ac_cmd.append("--allow-oracle-edits")
    ok, _, _ = run_step("Gate 1: Anti-cheat diff audit", ac_cmd)
    if not ok:
        return 1

    # 2. Build release CLI
    if not args.skip_build:
        ok, _, _ = run_step("Gate 2a: Build release j2me-cli", ["cargo", "build", "--release", "-p", "j2me-cli"])
        if not ok:
            return 1

    # 3. Golden Suite v2 regression check
    base_path = Path(args.baseline)
    suite_path = Path(args.suite)
    if not base_path.exists() or not suite_path.exists():
        print(
            f"[VERIFY ERROR] Missing {suite_path} or {base_path}. Run build_golden_suite.py first.",
            file=sys.stderr,
        )
        return 1

    base_doc = json.loads(base_path.read_text(encoding="utf-8"))
    ticks = int(base_doc.get("ticks", 200))
    seed = int(base_doc.get("seed", 42))
    golden_run_jsonl = Path("target/autonomous/golden_verify_run.jsonl")
    golden_run_jsonl.parent.mkdir(parents=True, exist_ok=True)

    ok, _, _ = run_step(
        f"Gate 2b: Golden Suite v2 ({base_doc.get('total_roms', 0)} ROMs)",
        [
            "./target/release/j2me-cli",
            "bench",
            "--manifest",
            str(suite_path),
            "--jobs",
            str(args.jobs),
            "--ticks",
            str(ticks),
            "--seed",
            str(seed),
            "--timeout-ms",
            "8000",
            "--out",
            str(golden_run_jsonl),
        ],
    )
    if not ok:
        return 1

    regressions = compare_golden(base_path, golden_run_jsonl)
    if regressions:
        print(f"[VERIFY FAIL] {len(regressions)} Golden Suite regression(s):")
        for r in regressions:
            print(f"  - {r}")
        return 1
    print(f"[VERIFY] Gate 2c: Golden Suite diff -> PASS (0 regressions across {base_doc.get('total_roms', 0)} ROMs)")

    # 4. Optional target cluster delta check
    if args.triage_queue and args.cluster_id:
        ok, notes = verify_target_cluster(
            "./target/release/j2me-cli", Path(args.triage_queue), args.cluster_id, args.jobs
        )
        for n in notes:
            print(f"  [CLUSTER] {n}")
        if not ok:
            return 1

    # 5. Workspace agent_check.sh
    ac_sh = ["./scripts/agent_check.sh"]
    if args.full_agent_check:
        ac_sh.append("--full")
    ok, _, _ = run_step("Gate 3: agent_check.sh", ac_sh)
    if not ok:
        return 1

    print(f"=== ALL VERIFICATION GATES PASSED in {time.perf_counter() - t_all:.2f}s ===")
    return 0


if __name__ == "__main__":
    sys.exit(main())
