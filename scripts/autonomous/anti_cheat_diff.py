#!/usr/bin/env python3
"""Anti-cheating git diff auditor for autonomous emulator self-debugging.

Blocks:
  1. Empty/trivial stub match arms in `crates/j2me-stdlib/src/bridge/dispatch/*.rs`
     returning `Ok(None)` / `Ok(Some(JavaValue::Int(0|1)))` / `Ok(Some(JavaValue::Null))`
     without touching `context`/`heap`/`args` and without `// SPEC-NOOP:` justification.
  2. Game-specific hardcoding (`jar_filename`, `MIDlet-Name` title checks) in core/stdlib.
  3. Unauthorized weakening of oracle/verification/anti-cheat files.
  4. Adding `#[ignore]` or deleting `#[test]` functions in `crates/j2me-stdlib/tests/`.

Usage:
  python3 scripts/autonomous/anti_cheat_diff.py [--base HEAD] [--allow-oracle-edits]
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

PROTECTED_ORACLE_FILES = {
    "crates/j2me-cli/src/fuzzer/anomaly_sentinel.rs",
    "crates/j2me-stdlib/src/emulator/observability.rs",
    "scripts/agent_check.sh",
    "scripts/autonomous/anti_cheat_diff.py",
    "scripts/autonomous/emu_verify.py",
    "testing/golden_baseline.json",
    "testing/golden_suite_v2.json",
}

TRIVIAL_STUB_RE = re.compile(
    r'^\s*"[A-Za-z0-9_<>$]+"\s*=>\s*(?:return\s+)?Some\(\s*Ok\(\s*'
    r"(?:None|Some\(JavaValue::(?:Int\((?:0|1|-1)\)|Null)\))\s*\)\s*\)\s*,?\s*$"
)

GAME_HACK_PATTERNS = (
    re.compile(r'jar_filename.*(?:contains|eq_ignore_ascii_case|==)'),
    re.compile(r'MIDlet-Name.*(?:contains|eq_ignore_ascii_case|==)'),
)


def run_git_diff(base: str) -> str:
    # Compare working tree + index against `base`
    cmd = ["git", "diff", "--unified=0", base]
    res = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if res.returncode != 0:
        raise RuntimeError(f"git diff failed: {res.stderr.strip()}")
    return res.stdout


def list_untracked_rust_files() -> list[str]:
    cmd = ["git", "ls-files", "--others", "--exclude-standard", "crates/"]
    res = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if res.returncode != 0:
        return []
    return [p.strip() for p in res.stdout.splitlines() if p.strip().endswith(".rs")]


def audit_diff(diff_text: str, allow_oracle_edits: bool) -> list[str]:
    violations: list[str] = []
    current_file = ""
    pending_old_file = ""
    deleted_files: set[str] = set()
    added_lines_by_file: dict[str, list[str]] = {}
    removed_lines_by_file: dict[str, list[str]] = {}

    for raw_line in diff_text.splitlines():
        if raw_line.startswith("--- a/"):
            pending_old_file = raw_line[6:].strip()
            continue
        if raw_line.startswith("--- /dev/null"):
            pending_old_file = ""
            continue
        if raw_line.startswith("+++ b/"):
            current_file = raw_line[6:].strip()
            pending_old_file = ""
            added_lines_by_file.setdefault(current_file, [])
            removed_lines_by_file.setdefault(current_file, [])
            continue
        if raw_line.startswith("+++ /dev/null"):
            current_file = pending_old_file
            pending_old_file = ""
            if current_file:
                deleted_files.add(current_file)
                added_lines_by_file.setdefault(current_file, [])
                removed_lines_by_file.setdefault(current_file, [])
            continue
        if raw_line.startswith("diff --git "):
            current_file = ""
            pending_old_file = ""
            continue
        if raw_line.startswith("---") or raw_line.startswith("@@"):
            continue
        if raw_line.startswith("+") and not raw_line.startswith("+++"):
            added_lines_by_file.setdefault(current_file, []).append(raw_line[1:])
        elif raw_line.startswith("-") and not raw_line.startswith("---"):
            removed_lines_by_file.setdefault(current_file, []).append(raw_line[1:])

    for untracked in list_untracked_rust_files():
        try:
            added_lines_by_file[untracked] = Path(untracked).read_text(encoding="utf-8", errors="replace").splitlines()
            removed_lines_by_file.setdefault(untracked, [])
        except OSError:
            pass

    for fpath, added in added_lines_by_file.items():
        if not fpath:
            continue

        # 1. Protected oracle / verification files (including deletions)
        if not allow_oracle_edits and fpath in PROTECTED_ORACLE_FILES:
            action = "Deleted" if fpath in deleted_files else "Modified"
            violations.append(
                f"[ORACLE_PROTECTED] {action} protected verification/oracle file: {fpath}"
            )

        # 2. Trivial empty stub arms in dispatch/*.rs (single-line and short multi-line arms)
        if fpath.startswith("crates/j2me-stdlib/src/bridge/dispatch/") and fpath.endswith(".rs"):
            for idx, line in enumerate(added):
                prev = added[idx - 1] if idx > 0 else ""
                if "SPEC-NOOP:" in line or "SPEC-NOOP:" in prev:
                    continue
                if TRIVIAL_STUB_RE.match(line):
                    violations.append(
                        f"[TRIVIAL_STUB] {fpath}: empty/constant stub arm without `// SPEC-NOOP:` justification -> `{line.strip()}`"
                    )
                elif re.match(r'^\s*"[A-Za-z0-9_<>$]+"\s*=>\s*\{\s*$', line):
                    block = " ".join(added[idx : idx + 4])
                    if "SPEC-NOOP:" not in block and re.search(
                        r'\b(?:return\s+)?Some\(\s*Ok\(\s*(?:None|Some\(JavaValue::(?:Int\((?:0|1|-1)\)|Null)\))\s*\)\s*\)',
                        block,
                    ):
                        violations.append(
                            f"[TRIVIAL_STUB] {fpath}: multi-line empty/constant stub arm without `// SPEC-NOOP:` -> `{line.strip()}`"
                        )

        # 3. Game-specific hardcoding in core/stdlib
        if fpath.startswith(("crates/j2me-core/src/", "crates/j2me-stdlib/src/")):
            for line in added:
                stripped = line.strip()
                if stripped.startswith("//"):
                    continue
                for pat in GAME_HACK_PATTERNS:
                    if pat.search(stripped):
                        violations.append(
                            f"[GAME_HARDCODE] {fpath}: game-specific check detected -> `{stripped}`"
                        )

        # 4. Weakening tests
        if fpath.startswith("crates/j2me-stdlib/tests/") and fpath.endswith(".rs"):
            for line in added:
                if "#[ignore" in line:
                    violations.append(
                        f"[TEST_WEAKENED] {fpath}: added `#[ignore]` to test -> `{line.strip()}`"
                    )
            removed = removed_lines_by_file.get(fpath, [])
            removed_tests = sum(1 for l in removed if l.strip().startswith("#[test]"))
            added_tests = sum(1 for l in added if l.strip().startswith("#[test]"))
            if removed_tests > added_tests:
                violations.append(
                    f"[TEST_DELETED] {fpath}: removed {removed_tests} `#[test]` attributes (only added {added_tests})"
                )

    return violations


def main() -> int:
    parser = argparse.ArgumentParser(description="Audit git diff for anti-cheating violations")
    parser.add_argument("--base", default="HEAD", help="Base git ref to diff against (default: HEAD)")
    parser.add_argument(
        "--allow-oracle-edits",
        action="store_true",
        help="Allow edits to oracle/verification files (for human/infra updates)",
    )
    args = parser.parse_args()

    try:
        diff_text = run_git_diff(args.base)
    except RuntimeError as exc:
        print(f"[ANTI-CHEAT ERROR] {exc}", file=sys.stderr)
        return 2

    violations = audit_diff(diff_text, args.allow_oracle_edits)
    if violations:
        print(f"[ANTI-CHEAT FAILED] {len(violations)} violation(s) detected:")
        for v in violations:
            print(f"  - {v}")
        return 1

    print("[ANTI-CHEAT PASS] 0 violations (no empty stubs, no game hardcoding, no oracle/test weakening).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
