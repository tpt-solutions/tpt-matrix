#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 TPT Solutions
"""Fails if the tree gains a build script or a bindgen dependency.

tpt-matrix ships with zero build scripts. FFI is generated offline and
committed as plain Rust (see tools/ffi-gen). This guard keeps it that way.
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
SKIP = {"target", ".git"}


def tracked_files():
    for path in ROOT.rglob("*"):
        if path.is_file() and not (set(path.relative_to(ROOT).parts) & SKIP):
            yield path


def main():
    problems = []
    for path in tracked_files():
        rel = path.relative_to(ROOT).as_posix()
        if path.name == "build.rs":
            problems.append("build script present: %s" % rel)
        if path.name == "Cargo.toml":
            text = path.read_text(encoding="utf-8")
            if re.search(r"^\s*build\s*=", text, re.MULTILINE):
                problems.append("Cargo.toml sets a build script: %s" % rel)
            if re.search(r"bindgen", text, re.IGNORECASE):
                problems.append("bindgen referenced: %s" % rel)
    lock = ROOT / "Cargo.lock"
    if lock.exists() and "name = \"bindgen\"" in lock.read_text(encoding="utf-8"):
        problems.append("bindgen appears in Cargo.lock")
    for p in problems:
        print("error:", p)
    if problems:
        return 1
    print("ok: no build scripts and no bindgen")
    return 0


if __name__ == "__main__":
    sys.exit(main())
