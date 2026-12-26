#!/usr/bin/env python3
"""Visual Oracle for J2ME emulator frames.

Two tiers of visual reference:
  1. Fast catalog reference: compares Rust-rendered PNG frames against
     `$J2ME_MARKET_DIR/catalog/covers/<slug>{,_gameplay}.png`
     and `catalog/games/<slug>/screenshots/*.png` using:
       - aspect-ratio consistency
       - 16-bin per-channel RGB color histogram cosine similarity
       - 8x8 perceptual dHash Hamming distance
       - non-black / non-uniform pixel entropy check
  2. On-demand FreeJ2ME reference (`--freej2me`): runs local
     `j2me_market/tools/freej2me/build/freej2me.jar` (`HeadlessRunner`)
     headlessly via OpenJDK and compares captured frames against Rust frames.

Usage:
  python3 scripts/autonomous/visual_oracle.py --jar /path/to/game.jar --slug bounce_tales [--ticks 180] [--freej2me]
"""

from __future__ import annotations

import argparse
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

from PIL import Image


def _image_pixels(img: Image.Image):
    return img.get_flattened_data() if hasattr(img, "get_flattened_data") else img.getdata()


def rgb_histogram_16(img: Image.Image) -> list[float]:
    rgb = img.convert("RGB").resize((64, 64), Image.Resampling.BILINEAR)
    bins = [0.0] * 48
    pixels = list(_image_pixels(rgb))
    total = float(len(pixels)) or 1.0
    for r, g, b in pixels:
        bins[r >> 4] += 1.0
        bins[16 + (g >> 4)] += 1.0
        bins[32 + (b >> 4)] += 1.0
    return [v / total for v in bins]


def cosine_sim(a: list[float], b: list[float]) -> float:
    dot = sum(x * y for x, y in zip(a, b))
    na = math.sqrt(sum(x * x for x in a))
    nb = math.sqrt(sum(y * y for y in b))
    if na == 0.0 or nb == 0.0:
        return 0.0
    return dot / (na * nb)


def dhash_64(img: Image.Image) -> int:
    gray = img.convert("L").resize((9, 8), Image.Resampling.BILINEAR)
    px = list(_image_pixels(gray))
    bits = 0
    for y in range(8):
        row = y * 9
        for x in range(8):
            bits = (bits << 1) | (1 if px[row + x] > px[row + x + 1] else 0)
    return bits


def hamming_distance(a: int, b: int) -> int:
    return (a ^ b).bit_count()


def frame_metrics(img_path: Path) -> dict[str, Any]:
    with Image.open(img_path) as img:
        w, h = img.size
        rgb = img.convert("RGB")
        pixels = list(_image_pixels(rgb))
        non_black = sum(1 for r, g, b in pixels if (r | g | b) != 0)
        distinct_colors = len(set(pixels[::7]))
        return {
            "path": str(img_path),
            "width": w,
            "height": h,
            "aspect": round(w / max(h, 1), 3),
            "non_black_ratio": round(non_black / max(len(pixels), 1), 4),
            "distinct_colors_sampled": distinct_colors,
            "hist": rgb_histogram_16(rgb),
            "dhash": dhash_64(rgb),
        }


def compare_frame_pair(rust_m: dict[str, Any], ref_m: dict[str, Any]) -> dict[str, Any]:
    hist_sim = round(cosine_sim(rust_m["hist"], ref_m["hist"]), 4)
    hd = hamming_distance(rust_m["dhash"], ref_m["dhash"])
    aspect_diff = round(abs(rust_m["aspect"] - ref_m["aspect"]), 4)
    return {
        "rust_frame": rust_m["path"],
        "ref_frame": ref_m["path"],
        "hist_cosine_sim": hist_sim,
        "dhash_hamming": hd,
        "aspect_diff": aspect_diff,
        "aspect_ok": aspect_diff <= 0.15,
    }


def find_catalog_references(market_dir: Path, slug: str) -> list[Path]:
    refs: list[Path] = []
    clean = slug.strip().lower()
    covers_dir = market_dir / "catalog" / "covers"
    for candidate in (covers_dir / f"{clean}.png", covers_dir / f"{clean}_gameplay.png"):
        if candidate.exists():
            refs.append(candidate)

    curated_dir = market_dir / "catalog" / "games" / clean / "screenshots"
    if curated_dir.exists():
        refs.extend(sorted(curated_dir.glob("*.png"))[:4])
    return refs


def run_rust_frame_dump(cli_path: str, jar_path: Path, ticks: int, out_dir: Path) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    cmd = [
        cli_path,
        str(jar_path),
        "--headless",
        "--ticks",
        str(ticks),
        "--dump-dir",
        str(out_dir),
    ]
    subprocess.run(cmd, capture_output=True, text=True, timeout=30, check=False)
    return sorted(out_dir.glob("frame_*.png"))


def run_freej2me_reference(market_dir: Path, jar_path: Path, slug: str, out_dir: Path) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    cp = f"{market_dir}/tools/freej2me/build/classes:{market_dir}/tools/freej2me/build/freej2me.jar"
    cmd = [
        "java",
        "-Djava.awt.headless=true",
        "-cp",
        cp,
        "org.recompile.freej2me.HeadlessRunner",
        str(jar_path),
        slug,
        str(out_dir),
    ]
    subprocess.run(cmd, cwd=str(market_dir), capture_output=True, text=True, timeout=45, check=False)
    return sorted(out_dir.glob("*.png"))


def main() -> int:
    parser = argparse.ArgumentParser(description="Visual Oracle against catalog covers & FreeJ2ME")
    parser.add_argument("--jar", required=True, help="Path to target .jar file")
    parser.add_argument("--slug", required=True, help="Catalog slug for reference screenshot lookup")
    parser.add_argument("--cli", default="./target/release/j2me-cli", help="Path to j2me-cli binary")
    parser.add_argument(
        "--market-dir",
        default=os.environ.get("J2ME_MARKET_DIR", "../j2me_market"),
    )
    parser.add_argument("--ticks", type=int, default=180)
    parser.add_argument("--freej2me", action="store_true", help="Also run local FreeJ2ME HeadlessRunner")
    parser.add_argument("--out-json", default=None)
    args = parser.parse_args()

    jar_path = Path(args.jar).resolve()
    market_dir = Path(args.market_dir).resolve()
    if not jar_path.exists():
        print(f"[VISUAL ORACLE ERROR] JAR not found: {jar_path}", file=sys.stderr)
        return 1

    tmp_root = Path(tempfile.mkdtemp(prefix="j2me_visual_oracle_"))
    try:
        rust_frames = run_rust_frame_dump(args.cli, jar_path, args.ticks, tmp_root / "rust")
        if not rust_frames:
            print("[VISUAL ORACLE ERROR] Rust emulator produced 0 frames", file=sys.stderr)
            return 2

        rust_metrics = [frame_metrics(p) for p in rust_frames]
        # Prefer non-black frames with highest color diversity
        best_rust = sorted(
            rust_metrics,
            key=lambda m: (m["non_black_ratio"] > 0.05, m["distinct_colors_sampled"]),
            reverse=True,
        )[:4]

        ref_paths = find_catalog_references(market_dir, args.slug)
        if args.freej2me:
            ref_paths.extend(run_freej2me_reference(market_dir, jar_path, args.slug, tmp_root / "freej2me")[:4])

        ref_metrics = [frame_metrics(p) for p in ref_paths]
        comparisons: list[dict[str, Any]] = []
        for rm in best_rust:
            for ref in ref_metrics:
                comparisons.append(compare_frame_pair(rm, ref))

        best_match = (
            max(comparisons, key=lambda c: (c["hist_cosine_sim"], -c["dhash_hamming"]))
            if comparisons
            else None
        )

        verdict = "NO_REFERENCE"
        if best_match is not None:
            if best_match["hist_cosine_sim"] >= 0.72 and best_match["aspect_ok"]:
                verdict = "VISUAL_MATCH_STRONG"
            elif best_match["hist_cosine_sim"] >= 0.45 and best_match["aspect_ok"]:
                verdict = "VISUAL_MATCH_PLAUSIBLE"
            else:
                verdict = "VISUAL_MISMATCH_SUSPICIOUS"

        report = {
            "slug": args.slug,
            "jar_path": str(jar_path),
            "rust_frames_captured": len(rust_frames),
            "reference_frames_found": len(ref_paths),
            "verdict": verdict,
            "best_rust_non_black_ratio": best_rust[0]["non_black_ratio"],
            "best_rust_distinct_colors": best_rust[0]["distinct_colors_sampled"],
            "best_match": best_match,
        }

        rendered = json.dumps(report, indent=2)
        if args.out_json:
            Path(args.out_json).write_text(rendered, encoding="utf-8")
        print(rendered)
        return 0
    finally:
        shutil.rmtree(tmp_root, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
