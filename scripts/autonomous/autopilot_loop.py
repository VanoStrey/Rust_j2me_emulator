#!/usr/bin/env python3
"""Multi-hour autonomous self-debugging orchestrator (`autopilot_loop.py`).

Workflow:
  1. Verifies clean git tree (unless --allow-dirty) and creates an isolated
     branch `autopilot/YYYYMMDD-HHMM` (never commits directly to `main`).
  2. Syncs production signals (`sync_prod_signals.py`), runs `j2me-cli bench`,
     and generates prioritized systemic clusters (`emu_triage.py`).
  3. Iterates over top `systemic_eligible` clusters:
       - Renders concrete cluster prompt from `fix_cluster_prompt.md`
       - Invokes pluggable `--agent-cmd "<cmd> {prompt_file}"` (or simulates in `--dry-run`)
       - Verifies patch via `emu_verify.py --triage-queue ... --cluster-id ...`
       - On PASS: commits atomically to the autopilot branch & logs to ledger
       - On FAIL: `git reset --hard <base_sha> && git clean -fd` and quarantines cluster
  4. Every 5 commits: runs `./scripts/agent_check.sh --full`.
  5. Stops cleanly on time budget, cluster budget, 5 consecutive failures,
     low disk space (< 2 GB), or queue exhaustion, writing a morning summary.

Usage:
  # Safe dry-run (verifies full pipeline + triage + summary without modifying git history):
  python3 scripts/autonomous/autopilot_loop.py --dry-run --bench-limit 100

  # Full overnight run with a CLI coding agent:
  python3 scripts/autonomous/autopilot_loop.py --max-hours 8 --max-clusters 25 \
      --agent-cmd 'your-agent-cli --prompt-file {prompt_file}'
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import shlex
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

MIN_FREE_DISK_BYTES = 2 * 1024 * 1024 * 1024  # 2 GB


def run_cmd(cmd: list[str], check: bool = False) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, capture_output=True, text=True, check=check)


def git_current_branch() -> str:
    return run_cmd(["git", "rev-parse", "--abbrev-ref", "HEAD"], check=True).stdout.strip()


def git_head_sha() -> str:
    return run_cmd(["git", "rev-parse", "HEAD"], check=True).stdout.strip()


def git_is_dirty() -> bool:
    out = run_cmd(["git", "status", "--porcelain"], check=True).stdout.strip()
    return bool(out)


def free_disk_bytes(path: Path) -> int:
    return shutil.disk_usage(path).free


def render_cluster_prompt(
    template_path: Path,
    cluster: dict[str, Any],
    triage_queue_path: Path,
    out_prompt_path: Path,
) -> None:
    tmpl = template_path.read_text(encoding="utf-8")
    reps_md = "\n".join(
        f"  - `{r['slug']}` (`{r['jar_path']}`) — verdict=`{r['verdict']}`, wall=`{r['wall_ms']}ms`, summary=`{r.get('summary')}`"
        for r in cluster.get("representative_roms", [])
    )
    ps = cluster.get("prod_signals", {})
    prod_str = (
        f"broken_votes={ps.get('broken_votes', 0)}, "
        f"client_errors={ps.get('client_errors', 0)}, "
        f"feedback_bugs={ps.get('feedback_bugs', 0)}"
    )
    filled = tmpl.format(
        cluster_id=cluster["cluster_id"],
        root_cause_key=cluster["root_cause_key"],
        subsystem=cluster["subsystem"],
        failure_class=cluster["failure_class"],
        affected_unique_titles=cluster["affected_unique_titles"],
        affected_roms=cluster["affected_roms"],
        prod_signals=prod_str,
        representative_roms_md=reps_md,
        triage_queue_path=str(triage_queue_path),
    )
    out_prompt_path.parent.mkdir(parents=True, exist_ok=True)
    out_prompt_path.write_text(filled, encoding="utf-8")


def append_ledger(ledger_path: Path, entry: dict[str, Any]) -> None:
    ledger_path.parent.mkdir(parents=True, exist_ok=True)
    with ledger_path.open("a", encoding="utf-8") as f:
        f.write(json.dumps(entry, ensure_ascii=False) + "\n")


def write_summary(
    summary_path: Path,
    run_id: str,
    branch: str,
    stop_reason: str,
    started_at: float,
    queue: dict[str, Any],
    ledger_entries: list[dict[str, Any]],
) -> None:
    elapsed_min = (time.time() - started_at) / 60.0
    committed = [e for e in ledger_entries if e["status"] == "COMMITTED"]
    quarantined = [e for e in ledger_entries if e["status"] == "QUARANTINED"]
    dry = [e for e in ledger_entries if e["status"] == "DRY_RUN"]

    lines = [
        f"# Autonomous Self-Debugging Summary (`{run_id}`)",
        "",
        f"- **Branch**: `{branch}`",
        f"- **Duration**: `{elapsed_min:.2f} min`",
        f"- **Stop reason**: `{stop_reason}`",
        f"- **Initial sweep**: `{queue['total_roms']}` ROMs -> `{queue['systemic_clusters']}` systemic clusters",
        f"- **Committed fixes**: `{len(committed)}` | **Quarantined**: `{len(quarantined)}` | **Dry-run**: `{len(dry)}`",
        "",
        "## Cluster Ledger",
        "",
        "| Cluster | Status | Subsystem | Titles | Commit / Notes | Root Cause Key |",
        "|---|---|---|---:|---|---|",
    ]
    for e in ledger_entries:
        lines.append(
            f"| `{e['cluster_id']}` | `{e['status']}` | `{e['subsystem']}` | "
            f"{e['affected_unique_titles']} | `{e.get('commit_sha') or e.get('note', '-')}` | "
            f"`{e['root_cause_key']}` |"
        )
    lines.append("")
    summary_path.parent.mkdir(parents=True, exist_ok=True)
    summary_path.write_text("\n".join(lines), encoding="utf-8")


def default_roms_dir() -> str:
    env_dir = os.environ.get("J2ME_ROMS_DIR", "").strip()
    if env_dir:
        p = Path(env_dir)
        return str(p / "Games" if (p / "Games").is_dir() else p)
    market = Path(os.environ.get("J2ME_MARKET_DIR", "../j2me_market"))
    return str(market / "roms" / "Games")


def main() -> int:
    parser = argparse.ArgumentParser(description="Multi-hour autonomous J2ME emulator self-debugging loop")
    parser.add_argument("--roms-dir", default=default_roms_dir())
    parser.add_argument("--bench-limit", type=int, default=None, help="Limit ROMs per sweep (None = all)")
    parser.add_argument("--ticks", type=int, default=250)
    parser.add_argument("--jobs", type=int, default=8)
    parser.add_argument("--timeout-ms", type=int, default=5000)
    parser.add_argument("--max-hours", type=float, default=8.0)
    parser.add_argument("--max-clusters", type=int, default=25)
    parser.add_argument("--max-consecutive-failures", type=int, default=5)
    parser.add_argument("--agent-cmd", default=None, help="Shell template with `{prompt_file}` placeholder")
    parser.add_argument("--local-signals-only", action="store_true")
    parser.add_argument("--allow-dirty", action="store_true")
    parser.add_argument("--dry-run", action="store_true", help="Run sweep + triage + prompt gen without git branch/agent")
    args = parser.parse_args()

    started_at = time.time()
    deadline = started_at + args.max_hours * 3600.0
    run_id = dt.datetime.now().strftime("%Y%m%d_%H%M%S")
    work_dir = Path("target/autonomous") / f"run_{run_id}"
    work_dir.mkdir(parents=True, exist_ok=True)
    ledger_path = work_dir / "autopilot_ledger.jsonl"
    summary_path = work_dir / f"autopilot_summary_{run_id}.md"

    if not args.dry_run:
        if not args.agent_cmd:
            print("[AUTOPILOT ERROR] --agent-cmd is required unless --dry-run is set.", file=sys.stderr)
            return 2
        if not args.allow_dirty and git_is_dirty():
            print("[AUTOPILOT ERROR] Working tree is dirty. Commit/stash changes or pass --allow-dirty.", file=sys.stderr)
            return 2

    branch_name = git_current_branch()
    if not args.dry_run:
        branch_name = f"autopilot/{run_id}"
        res = run_cmd(["git", "checkout", "-b", branch_name])
        if res.returncode != 0:
            print(f"[AUTOPILOT ERROR] Failed to create branch {branch_name}: {res.stderr}", file=sys.stderr)
            return 2
        print(f"[AUTOPILOT] Created isolated branch: {branch_name}")

    # Step 1: Sync production signals
    sync_cmd = ["python3", "scripts/autonomous/sync_prod_signals.py", "--out-dir", str(work_dir / "prod_signals")]
    if args.local_signals_only or args.dry_run:
        sync_cmd.append("--local-only")
    subprocess.run(sync_cmd, check=False)

    # Step 2: Run corpus bench sweep
    bench_jsonl = work_dir / "bench.jsonl"
    bench_cmd = [
        "./target/release/j2me-cli",
        "bench",
        "--dir",
        args.roms_dir,
        "--jobs",
        str(args.jobs),
        "--ticks",
        str(args.ticks),
        "--timeout-ms",
        str(args.timeout_ms),
        "--strict",
        "--out",
        str(bench_jsonl),
    ]
    if args.bench_limit is not None:
        bench_cmd.extend(["--limit", str(args.bench_limit)])

    print(f"[AUTOPILOT] Running bench sweep -> {bench_jsonl}")
    if subprocess.run(bench_cmd, check=False).returncode != 0:
        print("[AUTOPILOT ERROR] Bench sweep failed.", file=sys.stderr)
        return 1

    # Step 3: Triage into prioritized systemic clusters
    triage_json = work_dir / "triage_queue.json"
    triage_md = work_dir / "triage_report.md"
    triage_cmd = [
        "python3",
        "scripts/autonomous/emu_triage.py",
        "--bench",
        str(bench_jsonl),
        "--signals-dir",
        str(work_dir / "prod_signals"),
        "--out-json",
        str(triage_json),
        "--out-md",
        str(triage_md),
    ]
    if subprocess.run(triage_cmd, check=False).returncode != 0:
        print("[AUTOPILOT ERROR] Triage failed.", file=sys.stderr)
        return 1

    queue = json.loads(triage_json.read_text(encoding="utf-8"))
    eligible = [c for c in queue.get("clusters", []) if c.get("systemic_eligible")]
    print(f"[AUTOPILOT] Queue ready: {len(eligible)} systemic clusters eligible.")

    ledger_entries: list[dict[str, Any]] = []
    quarantined_keys: set[str] = set()
    consecutive_failures = 0
    commits_made = 0
    stop_reason = "QUEUE_EXHAUSTED"

    template_path = Path("scripts/autonomous/fix_cluster_prompt.md")

    for cluster in eligible:
        if len(ledger_entries) >= args.max_clusters:
            stop_reason = "MAX_CLUSTERS_REACHED"
            break
        if time.time() >= deadline:
            stop_reason = "MAX_HOURS_REACHED"
            break
        if consecutive_failures >= args.max_consecutive_failures:
            stop_reason = "MAX_CONSECUTIVE_FAILURES"
            break
        if free_disk_bytes(Path.cwd()) < MIN_FREE_DISK_BYTES:
            stop_reason = "LOW_DISK_SPACE"
            break

        rk = cluster["root_cause_key"]
        if rk in quarantined_keys:
            continue

        cid = cluster["cluster_id"]
        prompt_path = work_dir / "prompts" / f"{cid}.md"
        render_cluster_prompt(template_path, cluster, triage_json, prompt_path)

        if args.dry_run:
            entry = {
                "cluster_id": cid,
                "status": "DRY_RUN",
                "subsystem": cluster["subsystem"],
                "affected_unique_titles": cluster["affected_unique_titles"],
                "root_cause_key": rk,
                "note": f"prompt={prompt_path}",
            }
            ledger_entries.append(entry)
            append_ledger(ledger_path, entry)
            continue

        base_sha = git_head_sha()
        print(f"\n[AUTOPILOT] === Working on {cid} ({cluster['subsystem']}): {rk} ===")
        cmd_str = args.agent_cmd.format(prompt_file=shlex.quote(str(prompt_path)))
        agent_res = subprocess.run(cmd_str, shell=True, check=False)

        if agent_res.returncode != 0 or not git_is_dirty():
            print(f"[AUTOPILOT] {cid}: agent exited {agent_res.returncode} or produced no changes -> rollback & quarantine.")
            run_cmd(["git", "reset", "--hard", base_sha])
            run_cmd(["git", "clean", "-fd"])
            quarantined_keys.add(rk)
            consecutive_failures += 1
            entry = {
                "cluster_id": cid,
                "status": "QUARANTINED",
                "subsystem": cluster["subsystem"],
                "affected_unique_titles": cluster["affected_unique_titles"],
                "root_cause_key": rk,
                "note": f"agent_exit={agent_res.returncode}",
            }
            ledger_entries.append(entry)
            append_ledger(ledger_path, entry)
            continue

        # Verify patch through emu_verify.py
        verify_cmd = [
            "python3",
            "scripts/autonomous/emu_verify.py",
            "--base",
            base_sha,
            "--triage-queue",
            str(triage_json),
            "--cluster-id",
            cid,
            "--jobs",
            str(args.jobs),
        ]
        if (commits_made + 1) % 5 == 0:
            verify_cmd.append("--full-agent-check")

        vres = subprocess.run(verify_cmd, check=False)
        if vres.returncode == 0:
            msg = (
                f"fix({cluster['subsystem']}): resolve {rk} "
                f"({cluster['affected_unique_titles']} titles targeted, verified by emu_verify)"
            )
            run_cmd(["git", "add", "-A"])
            cres = run_cmd(["git", "commit", "-m", msg])
            if cres.returncode == 0:
                new_sha = git_head_sha()[:10]
                commits_made += 1
                consecutive_failures = 0
                print(f"[AUTOPILOT] {cid}: COMMITTED {new_sha}")
                entry = {
                    "cluster_id": cid,
                    "status": "COMMITTED",
                    "subsystem": cluster["subsystem"],
                    "affected_unique_titles": cluster["affected_unique_titles"],
                    "root_cause_key": rk,
                    "commit_sha": new_sha,
                }
                ledger_entries.append(entry)
                append_ledger(ledger_path, entry)
                continue

        # Verification or commit failed -> hard rollback & quarantine
        print(f"[AUTOPILOT] {cid}: verification FAILED -> hard rollback to {base_sha[:10]} & quarantine.")
        run_cmd(["git", "reset", "--hard", base_sha])
        run_cmd(["git", "clean", "-fd"])
        quarantined_keys.add(rk)
        consecutive_failures += 1
        entry = {
            "cluster_id": cid,
            "status": "QUARANTINED",
            "subsystem": cluster["subsystem"],
            "affected_unique_titles": cluster["affected_unique_titles"],
            "root_cause_key": rk,
            "note": "emu_verify_failed",
        }
        ledger_entries.append(entry)
        append_ledger(ledger_path, entry)

    write_summary(summary_path, run_id, branch_name, stop_reason, started_at, queue, ledger_entries)
    print(f"[AUTOPILOT] Done ({stop_reason}). Summary: {summary_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
