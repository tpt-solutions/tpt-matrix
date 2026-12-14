#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 TPT Solutions
"""Dependency count, licences and build scripts: tpt-matrix against wgpu.

Reads `cargo metadata` and walks the resolved graph from each root over normal (non-dev,
non-build) dependencies only. Writes bench/results/supply_chain.json and prints a Markdown
table. Run it on a machine where the lockfiles are resolved; it does not build anything.

A crate counts as having a build script when its package has a `custom-build` target.
That is the only way a crate runs its own code at build time, so it is the figure the
spec's "no build.rs" rule is about.
"""

import json
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BENCH = ROOT / "bench" / "startup"
RESULTS = ROOT / "bench" / "results" / "supply_chain.json"


def metadata(manifest, features=None):
    cmd = ["cargo", "metadata", "--format-version", "1", "--manifest-path", str(manifest)]
    if features:
        cmd += ["--features", features]
    out = subprocess.run(cmd, check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def normal_closure(meta, root_name):
    """Package ids reachable from the package named `root_name` over normal dependencies."""
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = next(pid for pid, p in packages.items() if p["name"] == root_name)
    seen, stack = set(), [root]
    while stack:
        pid = stack.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in nodes[pid]["deps"]:
            kinds = [k.get("kind") for k in dep["dep_kinds"]]
            if any(k is None for k in kinds):  # None means a normal dependency
                stack.append(dep["pkg"])
    return [packages[pid] for pid in seen if pid != root]


def summarize(label, packages):
    licences = Counter()
    for p in packages:
        if p.get("source"):  # licences of third-party crates only
            licences[p.get("license") or "(none)"] += 1
    build_scripts = sum(
        1 for p in packages if any("custom-build" in t["kind"] for t in p["targets"])
    )
    apache_only = sum(
        1 for p in packages
        if p.get("license") and "Apache-2.0" in p["license"] and "MIT" not in p["license"]
    )
    external = [p for p in packages if p.get("source")]
    return {
        "label": label,
        "dependencies": len(packages),
        "third_party": len(external),
        "build_scripts": build_scripts,
        "apache_only": apache_only,
        "licences": dict(licences.most_common()),
    }


def main():
    tpt = metadata(ROOT / "Cargo.toml")
    wgpu_min = metadata(BENCH / "Cargo.toml")
    wgpu_full = metadata(BENCH / "Cargo.toml", features="wgpu-full")

    rows = [
        summarize("tpt-matrix (vulkan feature, default)", normal_closure(tpt, "tpt-matrix")),
        summarize("wgpu 31 (vulkan, wgsl)", normal_closure(wgpu_min, "wgpu")),
        summarize("wgpu 31 (default features)", normal_closure(wgpu_full, "wgpu")),
    ]

    RESULTS.parent.mkdir(parents=True, exist_ok=True)
    RESULTS.write_text(json.dumps(rows, indent=2) + "\n", encoding="utf-8")

    print("| Build | Third-party crates | Workspace crates | Build scripts | Apache-2.0 only | Third-party licences |")
    print("|---|---|---|---|---|---|")
    for r in rows:
        top = ", ".join(f"{k}: {v}" for k, v in list(r["licences"].items())[:4])
        print(f"| {r['label']} | {r['third_party']} | {r['dependencies'] - r['third_party']} | "
              f"{r['build_scripts']} | {r['apache_only']} | {top} |")
    print(f"\nWrote {RESULTS.relative_to(ROOT)}", file=sys.stderr)


if __name__ == "__main__":
    main()
