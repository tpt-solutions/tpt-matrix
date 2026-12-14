#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 TPT Solutions

"""Rebuild committed shader blobs from their sources.

GLSL compute shaders (crates/tpt-matrix-compute/shaders/*.comp) become SPIR-V (.spv)
with glslc. HLSL compute shaders (crates/tpt-matrix-dx12/shaders/*.hlsl) become DXIL
(.dxil) with dxc. Blobs are committed and embedded with include_bytes!, so a normal
cargo build never needs a shader compiler. This is not a build.rs.

    python tools/shaders/build_shaders.py            # rewrite every blob
    python tools/shaders/build_shaders.py --check    # fail if any blob is stale

Compilers are found in this order:
  glslc: --glslc PATH, the GLSLC environment variable, then PATH.
  dxc:   --dxc PATH, the DXC environment variable, PATH, then the Windows SDK.
         The SDK copy is preferred because it ships with the dxil.dll signer.

The compile flags are fixed here so every blob comes from one command. DXIL bytes
depend on the dxc release, so the HLSL build records the dxc version and a hash of
each source in crates/tpt-matrix-dx12/shaders/build-info.json. When the dxc in use
has a different version from the recorded one, --check does not compare bytes. It
checks that each source still compiles and still matches its recorded hash, and
reports the difference. Rebuild with the same dxc to get a byte-exact check.
"""

import argparse
import glob
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VULKAN_DIR = ROOT / "crates" / "tpt-matrix-compute" / "shaders"
DX12_DIR = ROOT / "crates" / "tpt-matrix-dx12" / "shaders"
BUILD_INFO = DX12_DIR / "build-info.json"
GLSL_FLAGS = ["--target-env=vulkan1.2", "-O"]
HLSL_FLAGS = ["-T", "cs_6_0", "-E", "main"]


def find_glslc(explicit):
    for c in (explicit, os.environ.get("GLSLC"), shutil.which("glslc")):
        if c and Path(c).is_file():
            return str(c)
    return None


def find_dxc(explicit):
    if explicit and Path(explicit).is_file():
        return str(explicit)
    if os.environ.get("DXC") and Path(os.environ["DXC"]).is_file():
        return os.environ["DXC"]
    # Newest Windows SDK first. Its x64 folder holds dxc.exe next to dxil.dll.
    kits = sorted(glob.glob("C:/Program Files (x86)/Windows Kits/10/bin/*/x64/dxc.exe"))
    if kits:
        return kits[-1]
    return shutil.which("dxc")


def dxc_version(tool):
    """The release line from `dxc -help`, e.g. 'dxcompiler.dll: 1.6 - ...; dxil.dll: ...'."""
    result = subprocess.run([tool, "-help"], capture_output=True, text=True)
    for line in (result.stdout + result.stderr).splitlines():
        if line.startswith("Version:"):
            return line.removeprefix("Version:").strip()
    sys.exit("error: could not read the version from dxc -help")


def source_hash(path):
    # Normalize line endings: a Windows checkout has CRLF, a Linux checkout LF.
    data = path.read_bytes().replace(b"\r\n", b"\n")
    return hashlib.sha256(data).hexdigest()


def source_hashes():
    return {src.name: source_hash(src) for src in sorted(DX12_DIR.glob("*.hlsl"))}


def read_build_info():
    if not BUILD_INFO.exists():
        return None
    return json.loads(BUILD_INFO.read_text(encoding="utf-8"))


def run_compiler(tool, args, source, output):
    # glslc takes "-o OUT"; dxc takes "-Fo OUT".
    out_flag = ["-Fo", str(output)] if Path(tool).stem.lower() == "dxc" else ["-o", str(output)]
    result = subprocess.run([tool, *args, *out_flag, str(source)], capture_output=True, text=True)
    if result.returncode != 0:
        sys.stderr.write(result.stderr)
        sys.exit(f"error: {source.name} failed to compile")


def jobs(glslc, dxc, only):
    """Yields (source, output_path_for, tool, flags) for every shader that should be built."""
    if glslc and "glsl" in only:
        for src in sorted(VULKAN_DIR.glob("*.comp")):
            yield src, src.with_suffix(".spv"), glslc, GLSL_FLAGS
    if dxc and "hlsl" in only:
        for src in sorted(DX12_DIR.glob("*.hlsl")):
            yield src, src.with_suffix(".dxil"), dxc, HLSL_FLAGS


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--glslc", help="path to glslc")
    parser.add_argument("--dxc", help="path to dxc")
    parser.add_argument("--check", action="store_true", help="fail if any committed blob differs from a fresh build")
    parser.add_argument(
        "--only",
        choices=["glsl", "hlsl", "all"],
        default="all",
        help="build only one shader language. CI uses this: the Linux job has glslc, the Windows job has dxc.",
    )
    args = parser.parse_args()
    only = {"glsl", "hlsl"} if args.only == "all" else {args.only}

    glslc = find_glslc(args.glslc) if "glsl" in only else None
    dxc = find_dxc(args.dxc) if "hlsl" in only else None
    if "glsl" in only and not glslc and sorted(VULKAN_DIR.glob("*.comp")):
        sys.exit("error: glslc not found. Pass --glslc, set GLSLC, or put it on PATH.")
    if "hlsl" in only and not dxc and sorted(DX12_DIR.glob("*.hlsl")):
        sys.exit("error: dxc not found. Pass --dxc, set DXC, or install the Windows SDK.")

    planned = list(jobs(glslc, dxc, only))
    if not planned:
        sys.exit("error: no shader sources found")
    if glslc:
        print("glslc:", subprocess.run([glslc, "--version"], capture_output=True, text=True).stdout.splitlines()[0])
    if dxc:
        print("dxc:", dxc)

    if not args.check:
        for src, out, tool, flags in planned:
            run_compiler(tool, flags, src, out)
            print(f"wrote {out.relative_to(ROOT).as_posix()} ({out.stat().st_size} bytes)")
        if dxc and "hlsl" in only:
            info = {"dxc": dxc_version(dxc), "sources": source_hashes()}
            BUILD_INFO.write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")
            print(f"wrote {BUILD_INFO.relative_to(ROOT).as_posix()}")
        return

    # Byte comparison is only meaningful with the compiler that built the committed blobs.
    info = read_build_info() if dxc and "hlsl" in only else None
    dxc_differs = bool(dxc) and (info is None or info["dxc"] != dxc_version(dxc))
    if dxc_differs:
        recorded = info["dxc"] if info else "none recorded"
        print(f"note: dxc differs from the one that built the blobs ({recorded}).")
        print("      DXIL bytes are checked against recorded source hashes instead.")

    stale = []
    with tempfile.TemporaryDirectory() as tmp:
        for src, committed, tool, flags in planned:
            fresh = Path(tmp) / (src.stem + committed.suffix)
            run_compiler(tool, flags, src, fresh)
            if not committed.exists():
                stale.append(committed.relative_to(ROOT).as_posix())
            elif tool == dxc and dxc_differs:
                # The source must compile (checked above) and must match the hash recorded at build time.
                if info is None or info["sources"].get(src.name) != source_hashes()[src.name]:
                    stale.append(committed.relative_to(ROOT).as_posix())
            elif committed.read_bytes() != fresh.read_bytes():
                stale.append(committed.relative_to(ROOT).as_posix())
    if stale:
        print("stale blobs (rebuild with build_shaders.py and commit):")
        for name in stale:
            print(f"  {name}")
        sys.exit(1)
    print(f"ok: {len(planned)} blobs match their sources")


if __name__ == "__main__":
    main()
