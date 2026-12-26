#!/usr/bin/env python3
"""Sync production user telemetry signals from j2me_market server (or local fallback).

Pulls:
  - data/compat_votes.json   (crowdsourced works/broken votes per game slug)
  - data/client_errors.jsonl (WASM/frontend errors with game slug + stack)
  - data/feedback.jsonl      (user bug reports with game slug + screenshots)

Usage:
  python3 scripts/autonomous/sync_prod_signals.py [--host j2me-server] [--remote-dir /opt/j2me_market] [--out-dir target/autonomous/prod_signals] [--local-only]
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

SIGNAL_FILES = (
    "compat_votes.json",
    "client_errors.jsonl",
    "feedback.jsonl",
)


def try_scp(host: str, remote_path: str, local_dst: Path, timeout_sec: int) -> bool:
    cmd = [
        "scp",
        "-o",
        "BatchMode=yes",
        "-o",
        f"ConnectTimeout={timeout_sec}",
        f"{host}:{remote_path}",
        str(local_dst),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout_sec + 5)
    return res.returncode == 0 and local_dst.exists()


def main() -> int:
    parser = argparse.ArgumentParser(description="Sync prod signals for J2ME emulator triage")
    parser.add_argument("--host", default="j2me-server", help="SSH host alias for prod server")
    parser.add_argument(
        "--remote-dir",
        default="/opt/j2me_market/data",
        help="Remote data directory containing compat_votes.json / *.jsonl",
    )
    parser.add_argument(
        "--local-market-dir",
        default=str(Path(os.environ.get("J2ME_MARKET_DIR", "../j2me_market")) / "data"),
        help="Local j2me_market data directory fallback",
    )
    parser.add_argument(
        "--out-dir",
        default="target/autonomous/prod_signals",
        help="Local destination directory for synced signal files",
    )
    parser.add_argument("--timeout", type=int, default=5, help="SSH connect timeout in seconds")
    parser.add_argument(
        "--local-only",
        action="store_true",
        help="Skip SSH and only copy from --local-market-dir",
    )
    args = parser.parse_args()

    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    local_market = Path(args.local_market_dir)

    summary: dict[str, dict[str, str | int]] = {}
    for fname in SIGNAL_FILES:
        dst = out_dir / fname
        source = "missing"

        if not args.local_only:
            try:
                if try_scp(args.host, f"{args.remote_dir}/{fname}", dst, args.timeout):
                    source = f"remote:{args.host}"
            except (subprocess.TimeoutExpired, OSError):
                pass

        if source == "missing":
            local_src = local_market / fname
            if local_src.exists():
                shutil.copy2(local_src, dst)
                source = f"local:{local_src}"

        size = dst.stat().st_size if dst.exists() else 0
        summary[fname] = {"source": source, "bytes": size}
        print(f"[SYNC] {fname:22s} -> {source} ({size} bytes)")

    meta_path = out_dir / "sync_meta.json"
    meta_path.write_text(json.dumps(summary, indent=2), encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
