#!/usr/bin/env python3
"""Cluster and prioritize J2ME benchmark results with real production signals.

Combines:
  1. `j2me-cli bench` JSONL records (`root_cause_key`, `failure_class`, `normalized_title`)
  2. `j2me_market/catalog/archive_index.json` (maps filename -> catalog slug)
  3. Production signals (`compat_votes.json`, `client_errors.jsonl`, `feedback.jsonl`)

Outputs:
  - `triage_queue.json`  (machine-readable priority queue for autonomous fixing)
  - `triage_report.md`   (concise human-readable summary)
"""

from __future__ import annotations

import argparse
import json
import math
import os
import sys
import time
from collections import defaultdict
from pathlib import Path
from typing import Any

SEVERITY_WEIGHTS: dict[str, float] = {
    "HostPanic": 100.0,
    "WallTimeout": 80.0,
    "FatalGuestException": 60.0,
    "DeadlockOrInfiniteLoop": 60.0,
    "BlackScreen": 45.0,
    "SilentExceptionLoop": 45.0,
    "MissingCriticalApi": 40.0,
    "VisualFreeze": 30.0,
    "HeapLeak": 30.0,
    "AudioAnomaly": 25.0,
    "SplashLoopSuspicious": 20.0,
    "SilentAudio": 20.0,
    "RmsError": 20.0,
    "LoadError": 15.0,
    "Pass": 0.0,
}

W_VOTES_BROKEN = 15.0
W_CLIENT_ERRORS = 10.0
W_FEEDBACK_BUGS = 25.0


def load_archive_filename_map(archive_index_path: Path) -> dict[str, str]:
    """Maps lowercase JAR filename -> catalog slug."""
    mapping: dict[str, str] = {}
    if not archive_index_path.exists():
        return mapping
    try:
        data = json.loads(archive_index_path.read_text(encoding="utf-8"))
        for g in data.get("games", []):
            fname = str(g.get("filename", "")).strip().lower()
            slug = str(g.get("slug", "")).strip().lower()
            if fname and slug:
                mapping[fname] = slug
    except Exception as exc:
        print(f"[TRIAGE WARN] Could not parse archive index: {exc}", file=sys.stderr)
    return mapping


def load_prod_signals(signals_dir: Path, window_days: int = 30) -> dict[str, dict[str, int]]:
    """Returns per-slug counters: {slug: {broken_votes, works_votes, client_errors, feedback_bugs}}."""
    per_slug: dict[str, dict[str, int]] = defaultdict(
        lambda: {"broken_votes": 0, "works_votes": 0, "client_errors": 0, "feedback_bugs": 0}
    )
    now_ts = int(time.time())
    cutoff_ts = now_ts - window_days * 86400

    # 1. compat_votes.json
    votes_path = signals_dir / "compat_votes.json"
    if votes_path.exists():
        try:
            raw = json.loads(votes_path.read_text(encoding="utf-8"))
            if isinstance(raw, dict):
                for slug, counts in raw.items():
                    key = str(slug).strip().lower()
                    if isinstance(counts, dict) and key:
                        per_slug[key]["broken_votes"] += int(counts.get("broken", 0))
                        per_slug[key]["works_votes"] += int(counts.get("works", 0))
        except Exception as exc:
            print(f"[TRIAGE WARN] Failed reading compat_votes.json: {exc}", file=sys.stderr)

    # 2. client_errors.jsonl
    err_path = signals_dir / "client_errors.jsonl"
    if err_path.exists():
        for line in err_path.read_text(encoding="utf-8", errors="replace").splitlines():
            line = line.strip()
            if not line:
                continue
            try:
                rec = json.loads(line)
                ts = int(rec.get("ts", now_ts))
                if ts < cutoff_ts:
                    continue
                slug = str(rec.get("game", "")).strip().lower()
                if slug:
                    per_slug[slug]["client_errors"] += 1
            except Exception:
                continue

    # 3. feedback.jsonl
    fb_path = signals_dir / "feedback.jsonl"
    if fb_path.exists():
        for line in fb_path.read_text(encoding="utf-8", errors="replace").splitlines():
            line = line.strip()
            if not line:
                continue
            try:
                rec = json.loads(line)
                slug = str(rec.get("game", "")).strip().lower()
                cat = str(rec.get("category", "")).strip().lower()
                if slug and (cat in ("bug", "broken", "crash", "audio", "controls", "emulation", "")):
                    per_slug[slug]["feedback_bugs"] += 1
            except Exception:
                continue

    return per_slug


def load_fingerprints(fp_jsonl: Path | None) -> dict[str, dict[str, Any]]:
    fps: dict[str, dict[str, Any]] = {}
    if not fp_jsonl or not fp_jsonl.exists():
        return fps
    for line in fp_jsonl.read_text(encoding="utf-8", errors="replace").splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            obj = json.loads(line)
        except Exception:
            continue
        sha = str(obj.get("jar_sha256", ""))
        if sha:
            fps[sha] = obj
    return fps


def build_triage_queue(
    bench_jsonl: Path,
    archive_map: dict[str, str],
    prod_signals: dict[str, dict[str, int]],
    min_unique_titles: int,
    fingerprints: dict[str, dict[str, Any]] | None = None,
) -> dict[str, Any]:
    records: list[dict[str, Any]] = []
    for line in bench_jsonl.read_text(encoding="utf-8", errors="replace").splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            records.append(json.loads(line))
        except Exception:
            continue

    fingerprints = fingerprints or {}
    total_roms = len(records)
    verdict_counts: dict[str, int] = defaultdict(int)
    failure_class_counts: dict[str, int] = defaultdict(int)
    stage_counts: dict[str, int] = defaultdict(int)
    l7_audio_counts: dict[str, int] = defaultdict(int)
    l8_rms_counts: dict[str, int] = defaultdict(int)
    clusters_raw: dict[str, list[dict[str, Any]]] = defaultdict(list)

    api_present_titles: dict[str, set[str]] = defaultdict(set)
    api_invoked_titles: dict[str, set[str]] = defaultdict(set)
    api_fail_path_titles: dict[str, set[str]] = defaultdict(set)
    api_causal_titles: dict[str, set[str]] = defaultdict(set)

    for rec in records:
        verdict_counts[str(rec.get("verdict", "UNKNOWN"))] += 1
        fclass = str(rec.get("failure_class", "Pass"))
        failure_class_counts[fclass] += 1
        stage = str(rec.get("stage_reached") or "")
        if stage:
            stage_counts[stage] += 1
        l7 = str(rec.get("l7_audio") or "")
        if l7:
            l7_audio_counts[l7] += 1
        l8 = str(rec.get("l8_rms") or "")
        if l8:
            l8_rms_counts[l8] += 1

        title_key = str(rec.get("normalized_title") or rec.get("slug"))
        sha = str(rec.get("jar_sha256", ""))
        if sha in fingerprints:
            for sig in fingerprints[sha].get("required_methods", []):
                api_present_titles[str(sig)].add(title_key)
        for sig in rec.get("invoked_apis", []):
            api_invoked_titles[str(sig)].add(title_key)

        key = str(rec.get("root_cause_key", "PASS"))
        if fclass != "Pass" and key != "PASS":
            clusters_raw[key].append(rec)
            last_nat = rec.get("last_native_call")
            if last_nat:
                api_fail_path_titles[str(last_nat)].add(title_key)
            for item in rec.get("unhandled_natives", []):
                if isinstance(item, (list, tuple)) and item:
                    api_causal_titles[str(item[0])].add(title_key)

    ranked_clusters: list[dict[str, Any]] = []
    for root_cause_key, items in clusters_raw.items():
        unique_titles = sorted({str(r.get("normalized_title") or r.get("slug")) for r in items})
        failure_class = str(items[0].get("failure_class", "BlackScreen"))
        subsystem = str(items[0].get("subsystem", "vm"))
        severity = SEVERITY_WEIGHTS.get(failure_class, 20.0)

        broken_votes = 0
        client_errors = 0
        feedback_bugs = 0
        matched_prod_slugs: set[str] = set()

        for r in items:
            jar_name = Path(str(r.get("jar_path", ""))).name.lower()
            candidates = {
                str(r.get("slug", "")).lower(),
                str(r.get("normalized_title", "")).lower(),
            }
            if jar_name in archive_map:
                candidates.add(archive_map[jar_name])
            for c in candidates:
                if c in prod_signals and c not in matched_prod_slugs:
                    matched_prod_slugs.add(c)
                    sig = prod_signals[c]
                    broken_votes += sig["broken_votes"]
                    client_errors += sig["client_errors"]
                    feedback_bugs += sig["feedback_bugs"]

        has_prod_signal = (broken_votes + client_errors + feedback_bugs) > 0
        systemic_eligible = len(unique_titles) >= min_unique_titles or has_prod_signal

        priority_score = (
            severity * (1.0 + math.log(1.0 + len(unique_titles)))
            + W_VOTES_BROKEN * broken_votes
            + W_CLIENT_ERRORS * client_errors
            + W_FEEDBACK_BUGS * feedback_bugs
        )

        # Pick up to 5 fastest-to-reproduce representative ROMs
        reps = sorted(items, key=lambda r: (int(r.get("wall_ms", 999999)), str(r.get("jar_path", ""))))
        rep_roms = [
            {
                "slug": r.get("slug"),
                "jar_path": r.get("jar_path"),
                "stage_reached": r.get("stage_reached"),
                "verdict": r.get("verdict"),
                "wall_ms": r.get("wall_ms"),
                "replay_path": r.get("replay_path"),
                "trace_path": r.get("trace_path"),
                "summary": r.get("summary"),
            }
            for r in reps[:5]
        ]

        ranked_clusters.append(
            {
                "root_cause_key": root_cause_key,
                "failure_class": failure_class,
                "subsystem": subsystem,
                "priority_score": round(priority_score, 2),
                "systemic_eligible": systemic_eligible,
                "affected_roms": len(items),
                "affected_unique_titles": len(unique_titles),
                "sample_titles": unique_titles[:10],
                "prod_signals": {
                    "broken_votes": broken_votes,
                    "client_errors": client_errors,
                    "feedback_bugs": feedback_bugs,
                },
                "representative_roms": rep_roms,
            }
        )

    ranked_clusters.sort(
        key=lambda c: (
            not c["systemic_eligible"],
            -c["priority_score"],
            -c["affected_unique_titles"],
            c["root_cause_key"],
        )
    )

    for idx, c in enumerate(ranked_clusters, start=1):
        c["cluster_id"] = f"C-{idx:03d}"

    all_apis = (
        set(api_causal_titles)
        | set(api_fail_path_titles)
        | set(api_invoked_titles)
        | set(api_present_titles)
    )
    api_impact = []
    api_attribution_counts: dict[str, int] = defaultdict(int)
    for api in all_apis:
        c_cnt = len(api_causal_titles.get(api, set()))
        f_cnt = len(api_fail_path_titles.get(api, set()))
        i_cnt = len(api_invoked_titles.get(api, set()))
        p_cnt = len(api_present_titles.get(api, set()))
        score = round(c_cnt * 10.0 + f_cnt * 5.0 + i_cnt * 1.0 + p_cnt * 0.1, 2)
        if c_cnt > 0:
            level = "CAUSAL_DEFECT"
        elif f_cnt > 0:
            level = "ON_FAIL_PATH"
        elif i_cnt > 0:
            level = "INVOKED"
        else:
            level = "PRESENT"
        api_attribution_counts[level] += 1
        api_impact.append(
            {
                "api": api,
                "attribution_level": level,
                "causal_titles": c_cnt,
                "on_fail_path_titles": f_cnt,
                "invoked_titles": i_cnt,
                "present_titles": p_cnt,
                "impact_score": score,
            }
        )
    api_impact.sort(
        key=lambda x: (
            -x["impact_score"],
            -x["causal_titles"],
            -x["on_fail_path_titles"],
            -x["invoked_titles"],
            x["api"],
        )
    )

    return {
        "schema_version": 2,
        "generated_at_unix": int(time.time()),
        "source_bench_jsonl": str(bench_jsonl),
        "total_roms": total_roms,
        "verdict_counts": dict(sorted(verdict_counts.items())),
        "failure_class_counts": dict(sorted(failure_class_counts.items())),
        "stage_counts": dict(sorted(stage_counts.items())),
        "l7_audio_counts": dict(sorted(l7_audio_counts.items())),
        "l8_rms_counts": dict(sorted(l8_rms_counts.items())),
        "api_attribution_counts": dict(sorted(api_attribution_counts.items())),
        "total_clusters": len(ranked_clusters),
        "systemic_clusters": sum(1 for c in ranked_clusters if c["systemic_eligible"]),
        "api_impact_ranking": api_impact[:50],
        "clusters": ranked_clusters,
    }


def render_markdown_report(queue: dict[str, Any], top_n: int = 25) -> str:
    lines: list[str] = [
        "# J2ME Autonomous Triage Report",
        "",
        f"- **Total ROMs evaluated**: `{queue['total_roms']}`",
        f"- **Total clusters**: `{queue['total_clusters']}` (systemic eligible: `{queue['systemic_clusters']}`)",
        "",
        "## Verdict Breakdown",
        "",
        "| Verdict | Count |",
        "|---|---:|",
    ]
    for k, v in queue["verdict_counts"].items():
        lines.append(f"| `{k}` | {v} |")

    lines.extend(
        [
            "",
            "## Failure Class Breakdown",
            "",
            "| Failure Class | Count |",
            "|---|---:|",
        ]
    )
    for k, v in queue["failure_class_counts"].items():
        lines.append(f"| `{k}` | {v} |")

    if queue.get("stage_counts"):
        lines.extend(
            [
                "",
                "## Compatibility Stage Breakdown (L0..L6)",
                "",
                "| Stage | Count |",
                "|---|---:|",
            ]
        )
        for k, v in queue["stage_counts"].items():
            lines.append(f"| `{k}` | {v} |")

    if queue.get("api_impact_ranking"):
        lines.extend(
            [
                "",
                "## Top Systemic API Impact Ranking (4-Level Attribution)",
                "",
                "| API | Attribution | Causal | On-Fail-Path | Invoked | Present | Score |",
                "|---|---|---:|---:|---:|---:|---:|",
            ]
        )
        for a in queue["api_impact_ranking"][:15]:
            lines.append(
                f"| `{a['api']}` | `{a['attribution_level']}` | {a['causal_titles']} | "
                f"{a['on_fail_path_titles']} | {a.get('invoked_titles', 0)} | {a['present_titles']} | **{a['impact_score']:.1f}** |"
            )

    lines.extend(
        [
            "",
            f"## Top {top_n} Prioritized Systemic Clusters",
            "",
            "| ID | Score | Subsystem | Class | Titles (ROMs) | Prod (votes/err/fb) | Root Cause Key |",
            "|---|---:|---|---|---:|---|---|",
        ]
    )
    for c in queue["clusters"][:top_n]:
        ps = c["prod_signals"]
        prod_str = f"{ps['broken_votes']}/{ps['client_errors']}/{ps['feedback_bugs']}"
        elig = "" if c["systemic_eligible"] else " *(low-N)*"
        lines.append(
            f"| `{c['cluster_id']}` | **{c['priority_score']:.1f}** | `{c['subsystem']}` | "
            f"`{c['failure_class']}` | {c['affected_unique_titles']} ({c['affected_roms']}){elig} | "
            f"`{prod_str}` | `{c['root_cause_key']}` |"
        )

    lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="Cluster and prioritize j2me-cli bench JSONL results")
    parser.add_argument("--bench", required=True, help="Path to bench JSONL output")
    parser.add_argument(
        "--archive-index",
        default=str(Path(os.environ.get("J2ME_MARKET_DIR", "../j2me_market")) / "catalog" / "archive_index.json"),
        help="Path to j2me_market archive_index.json",
    )
    parser.add_argument(
        "--signals-dir",
        default="target/autonomous/prod_signals",
        help="Directory with synced compat_votes.json / client_errors.jsonl / feedback.jsonl",
    )
    parser.add_argument(
        "--out-json",
        default="target/autonomous/triage_queue.json",
        help="Output JSON triage queue path",
    )
    parser.add_argument(
        "--out-md",
        default="target/autonomous/triage_report.md",
        help="Output Markdown summary report path",
    )
    parser.add_argument(
        "--min-unique-titles",
        type=int,
        default=3,
        help="Minimum unique titles for a cluster to be marked systemic_eligible (unless prod signal present)",
    )
    parser.add_argument(
        "--fingerprints",
        default=None,
        help="Optional per-ROM Compatibility Fingerprints JSONL from `j2me-cli scan-apis --fingerprints-out`",
    )
    args = parser.parse_args()

    bench_path = Path(args.bench)
    if not bench_path.exists():
        print(f"[TRIAGE ERROR] Bench JSONL not found: {bench_path}", file=sys.stderr)
        return 1

    archive_map = load_archive_filename_map(Path(args.archive_index))
    prod_signals = load_prod_signals(Path(args.signals_dir))
    fps = load_fingerprints(Path(args.fingerprints)) if args.fingerprints else {}
    queue = build_triage_queue(
        bench_path,
        archive_map,
        prod_signals,
        args.min_unique_titles,
        fingerprints=fps,
    )

    out_json = Path(args.out_json)
    out_json.parent.mkdir(parents=True, exist_ok=True)
    out_json.write_text(json.dumps(queue, indent=2, ensure_ascii=False), encoding="utf-8")

    out_md = Path(args.out_md)
    out_md.parent.mkdir(parents=True, exist_ok=True)
    out_md.write_text(render_markdown_report(queue), encoding="utf-8")

    print(
        f"[TRIAGE] Processed {queue['total_roms']} ROMs -> {queue['total_clusters']} clusters "
        f"({queue['systemic_clusters']} systemic) | JSON: {out_json} | MD: {out_md}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
