#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 TPT Solutions

"""Rebuild committed SPIR-V blobs from their GLSL sources.

Run by hand after editing a shader, and in CI with --check. This is not a
build.rs: the blobs are committed and embedded with include_bytes!, so a
normal cargo build never needs a shader compiler.

    python tools/shaders/build_shaders.py            # rewrite the .spv files
    python tools/shaders/build_shaders.py --check    # fail if any .spv is stale

The compiler is found from --glslc, then the GLSLC environment variable, then
PATH. The compile flags are fixed here so every blob comes from one command.
"""

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SHADER_DIR = ROOT / "crates" / "tpt-matrix-compute" / "shaders"
FLAGS = ["--target-env=vulkan1.2", "-O"]


def find_glslc(explicit):
    candidates = [explicit, os.environ.get("GLSLC"), shutil.which("glslc")]
    for c in candidates:
        if c and Path(c).is_file():
            return str(c)
    sys.exit("error: glslc not found. Pass --glslc, set GLSLC, or put it on PATH.")


def compile_one(glslc, source, output):
    result = subprocess.run(
        [glslc, *FLAGS, str(source), "-o", str(output)],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        sys.stderr.write(result.stderr)
        sys.exit(f"error: {source.name} failed to compile")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--glslc", help="path to the glslc executable")
    parser.add_argument(
        "--check",
        action="store_true",
        help="compile into a temporary directory and fail if any committed .spv differs",
    )
    args = parser.parse_args()

    glslc = find_glslc(args.glslc)
    version = subprocess.run([glslc, "--version"], capture_output=True, text=True).stdout
    print(f"using {version.splitlines()[0] if version else glslc}")

    sources = sorted(SHADER_DIR.glob("*.comp"))
    if not sources:
        sys.exit(f"error: no .comp files in {SHADER_DIR}")

    if not args.check:
        for src in sources:
            out = src.with_suffix(".spv")
            compile_one(glslc, src, out)
            print(f"wrote {out.relative_to(ROOT)} ({out.stat().st_size} bytes)")
        return

    stale = []
    with tempfile.TemporaryDirectory() as tmp:
        for src in sources:
            fresh = Path(tmp) / (src.stem + ".spv")
            compile_one(glslc, src, fresh)
            committed = src.with_suffix(".spv")
            if not committed.exists() or committed.read_bytes() != fresh.read_bytes():
                stale.append(committed.name)
    if stale:
        print("stale blobs (rebuild with build_shaders.py and commit):")
        for name in stale:
            print(f"  {name}")
        sys.exit(1)
    print(f"ok: {len(sources)} blobs match their sources")


if __name__ == "__main__":
    main()
