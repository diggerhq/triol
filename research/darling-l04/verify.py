#!/usr/bin/env python3
"""Check both reports against freshly replayed links, ignoring previous logs."""
import json
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from relink import markdown, measure, pins
from ordinals import ordinal_imports
from facts import NAMES, image, imports


def verify(out, report, md, **kwargs):
    for name in NAMES:
        path = out / "build" / image(name)["image"]
        if ordinal_imports(path) != imports(path):
            raise ValueError(f"{name}: nlist import mismatch")
    with tempfile.TemporaryDirectory(dir=out) as scratch:
        expected = measure(out, Path(scratch), **kwargs)
    if report != expected:
        for a, b in zip(report["rows"], expected["rows"]):
            if a != b:
                raise ValueError(f"{b['name']}: expected {b}, got {a}")
        raise ValueError("row count or metadata mismatch")
    if md != markdown(expected):
        raise ValueError("Markdown mismatch")


if __name__ == "__main__":
    out = Path(sys.argv[1]).resolve()
    pins(out)
    reports = Path(sys.argv[2]) if len(sys.argv) > 2 else out
    verify(out, json.loads((reports / "gaps.json").read_text()), (reports / "GAPS.md").read_text())
    print("PASS replayed all links and verified both gap tables")
