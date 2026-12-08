#!/usr/bin/env python3
"""
scripts/autonomous/run_blind_validation.py
Runs the hardened bench classifier blindly against testing/blind_validation_manifest.json
and reports TP / FP / TN / FN, Precision, Recall, F1, and per-ROM witness details.
"""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
MANIFEST = ROOT / "testing" / "blind_validation_manifest.json"
ROMS_ROOT = Path(os.environ.get("J2ME_ROMS_DIR", str(ROOT.parent / "j2me_market" / "roms")))
CLI = ROOT / "target" / "release" / "j2me-cli"


def main() -> int:
    data = json.loads(MANIFEST.read_text(encoding="utf-8"))
    roms = data["roms"]

    with tempfile.TemporaryDirectory() as tmpdir:
        tmp = Path(tmpdir)
        resolved_manifest = tmp / "manifest.json"
        out_jsonl = tmp / "bench.jsonl"
        resolved_entries = []
        expected_by_path = {}
        for r in roms:
            abs_jar = str((ROMS_ROOT / r["jar_path"]).resolve())
            resolved_entries.append({"jar_path": abs_jar})
            expected_by_path[abs_jar] = r

        resolved_manifest.write_text(json.dumps({"roms": resolved_entries}), encoding="utf-8")
        cmd = [
            str(CLI),
            "bench",
            "--manifest",
            str(resolved_manifest),
            "--jobs",
            "2",
            "--ticks",
            "250",
            "--out",
            str(out_jsonl),
        ]
        res = subprocess.run(cmd, cwd=str(ROOT), check=False)
        if res.returncode != 0:
            print(f"bench failed with {res.returncode}", file=sys.stderr)
            return res.returncode

        records = [
            json.loads(line)
            for line in out_jsonl.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]

    tp = fp = tn = fn = 0
    fps = []
    fns = []
    rows = []

    for rec in records:
        exp = expected_by_path[str(Path(rec["jar_path"]).resolve())]
        expected_l6 = bool(exp["expected_l6"])
        pred_l6 = rec.get("stage_reached") == "L6"

        if expected_l6 and pred_l6:
            tp += 1
            outcome = "TP"
        elif not expected_l6 and pred_l6:
            fp += 1
            outcome = "FP"
            fps.append((exp["slug"], exp["group"], rec.get("stage_reached"), rec.get("progression_witness"), exp["rationale"]))
        elif not expected_l6 and not pred_l6:
            tn += 1
            outcome = "TN"
        else:
            fn += 1
            outcome = "FN"
            fns.append((exp["slug"], exp["group"], rec.get("stage_reached"), rec.get("verdict"), rec.get("control_diverged"), rec.get("progression_witness"), exp["rationale"]))

        rows.append((exp["slug"], exp["group"], expected_l6, rec.get("stage_reached"), rec.get("l7_audio"), rec.get("l8_rms"), rec.get("control_diverged"), rec.get("progression_witness"), outcome))

    precision = tp / (tp + fp) if (tp + fp) else 0.0
    recall = tp / (tp + fn) if (tp + fn) else 0.0
    f1 = (2 * precision * recall / (precision + recall)) if (precision + recall) else 0.0

    print("\n=== BLIND VALIDATION CONFUSION MATRIX (N=14) ===")
    print(f"TP={tp}  FP={fp}  TN={tn}  FN={fn}")
    print(f"Precision={precision:.3f}  Recall={recall:.3f}  F1={f1:.3f}")
    print("\n| Slug | Group | Expected L6 | Stage | L7 Audio | L8 RMS | CtrlDiv | Outcome | Witness |")
    print("|---|---|---:|---|---|---|---|---|---|")
    for slug, grp, exp_l6, st, l7, l8, cdiv, wit, out in rows:
        w_str = f"{wit['witness_type']}: {wit['before']} -> {wit['after']} @t={wit['tick']}" if wit else "None"
        print(f"| `{slug}` | `{grp}` | {exp_l6} | `{st}` | `{l7}` | `{l8}` | {cdiv} | **{out}** | {w_str} |")

    if fps:
        print("\nFalse Positives:")
        for item in fps:
            print(" ", item)
    if fns:
        print("\nFalse Negatives:")
        for item in fns:
            print(" ", item)
    return 0


if __name__ == "__main__":
    sys.exit(main())
