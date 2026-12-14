#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 TPT Solutions

"""Fail if a hand-written `unsafe` site has no SAFETY comment nearby.

Scans crates/**/*.rs except the generated FFI (sys.rs). An `unsafe` block, fn
or impl passes if one of the four lines above it, or the line itself, contains
"SAFETY" or a "# Safety" doc heading. See docs/unsafe-audit.md.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
UNSAFE = re.compile(r"unsafe\s*\{|unsafe\s+fn|unsafe\s+impl")


def main():
    missing = []
    total = 0
    for path in sorted((ROOT / "crates").rglob("*.rs")):
        if path.name == "sys.rs":
            continue
        lines = path.read_text(encoding="utf-8").splitlines()
        for i, line in enumerate(lines):
            if not UNSAFE.search(line.split("//")[0]):
                continue
            total += 1
            window = lines[max(0, i - 4): i + 1]
            if not any("SAFETY" in w or "# Safety" in w for w in window):
                rel = path.relative_to(ROOT).as_posix()
                missing.append(f"{rel}:{i + 1}: {line.strip()}")
    if missing:
        print("unsafe sites without a SAFETY comment:")
        for m in missing:
            print(f"  {m}")
        sys.exit(1)
    print(f"ok: {total} unsafe sites, all with a SAFETY comment")


if __name__ == "__main__":
    main()
