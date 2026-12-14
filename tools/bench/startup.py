#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 TPT Solutions
"""Startup time and binary size: tpt-matrix against wgpu.

Builds the harness in bench/startup, runs each binary in fresh processes, and writes
bench/results/startup.json. It prints a Markdown table to paste into docs/benchmarks.md.

Each run is one cold process: instance, device, shader, pipeline, dispatch and readback.
The reported in-process time is measured inside the binary. The wall time also includes
process start-up and loading the executable. One warm-up run per binary is discarded.

Usage:
    python tools/bench/startup.py            # build, run 30 times each, write results
    python tools/bench/startup.py --runs 50
    python tools/bench/startup.py --skip-build

Needs a GPU with a Vulkan driver, and cargo. This is run on a developer machine, not in CI.
"""

import argparse
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BENCH = ROOT / "bench" / "startup"
RESULTS = ROOT / "bench" / "results" / "startup.json"
OUT = BENCH / "target" / "bench"
EXE = ".exe" if os.name == "nt" else ""

# label, source binary, extra cargo features
VARIANTS = [
    ("tpt-matrix (Vulkan)", "tpt_startup", None),
    ("wgpu 31 (Vulkan, minimal features)", "wgpu_startup", None),
    ("wgpu 31 (Vulkan, default features)", "wgpu_startup", "wgpu-full"),
]


def build(features):
    cmd = ["cargo", "build", "--release", "--bin", "tpt_startup", "--bin", "wgpu_startup"]
    if features:
        cmd += ["--features", features]
    subprocess.run(cmd, cwd=BENCH, check=True)


def stash(src_name, dest_name):
    OUT.mkdir(parents=True, exist_ok=True)
    src = BENCH / "target" / "release" / f"{src_name}{EXE}"
    dest = OUT / f"{dest_name}{EXE}"
    shutil.copy2(src, dest)
    return dest


def run_once(exe):
    start = time.perf_counter()
    proc = subprocess.run([str(exe)], capture_output=True, text=True)
    wall_ms = (time.perf_counter() - start) * 1000.0
    if proc.returncode != 0:
        raise SystemExit(f"{exe.name} failed ({proc.returncode}):\n{proc.stderr}")
    in_process_ms = int(proc.stdout.strip()) / 1000.0
    match = re.search(r"adapter: (.*)", proc.stderr)
    adapter = match.group(1).strip() if match else "unknown"
    return in_process_ms, wall_ms, adapter


def percentile(values, pct):
    ordered = sorted(values)
    index = min(len(ordered) - 1, max(0, round(pct / 100 * (len(ordered) - 1))))
    return ordered[index]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--runs", type=int, default=30, help="timed runs per binary")
    parser.add_argument("--skip-build", action="store_true", help="reuse the last build")
    args = parser.parse_args()

    if not args.skip_build:
        build(None)
        stash("tpt_startup", "tpt")
        stash("wgpu_startup", "wgpu_min")
        build("wgpu-full")
        stash("wgpu_startup", "wgpu_full")

    results = []
    for label, src, features in VARIANTS:
        name = {"tpt_startup": "tpt", "wgpu_startup": "wgpu_full" if features else "wgpu_min"}[src]
        exe = OUT / f"{name}{EXE}"
        if not exe.exists():
            raise SystemExit(f"missing {exe}; run without --skip-build first")
        run_once(exe)  # warm-up, discarded
        in_proc, wall, adapter = [], [], "unknown"
        for _ in range(args.runs):
            a, w, adapter = run_once(exe)
            in_proc.append(a)
            wall.append(w)
        results.append({
            "label": label,
            "binary_bytes": exe.stat().st_size,
            "runs": args.runs,
            "in_process_ms": {
                "median": round(statistics.median(in_proc), 1),
                "p90": round(percentile(in_proc, 90), 1),
                "min": round(min(in_proc), 1),
                "max": round(max(in_proc), 1),
            },
            "wall_ms": {
                "median": round(statistics.median(wall), 1),
                "p90": round(percentile(wall, 90), 1),
            },
            "adapter": adapter,
        })
        print(f"{label}: median {statistics.median(in_proc):.1f} ms in-process", file=sys.stderr)

    report = {
        "machine": {
            "os": platform.platform(),
            "python": platform.python_version(),
        },
        "measured_at": time.strftime("%Y-%m-%d", time.gmtime()),
        "results": results,
    }
    RESULTS.parent.mkdir(parents=True, exist_ok=True)
    RESULTS.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    print("| Build | Binary (bytes) | In-process median (ms) | In-process p90 (ms) | Wall median (ms) | Adapter |")
    print("|---|---|---|---|---|---|")
    for r in results:
        print(f"| {r['label']} | {r['binary_bytes']:,} | {r['in_process_ms']['median']} | "
              f"{r['in_process_ms']['p90']} | {r['wall_ms']['median']} | {r['adapter']} |")
    print(f"\nWrote {RESULTS.relative_to(ROOT)}", file=sys.stderr)


if __name__ == "__main__":
    main()
