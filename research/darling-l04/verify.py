#!/usr/bin/env python3
"""Check both reports against freshly replayed links, ignoring previous logs."""
import json
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from relink import markdown, measure, pins
from ordinals import kernel_symbols
from facts import NAMES, image, imports


def verify(out, report, md, **kwargs):
    for name in NAMES:
        path = out / "build" / image(name)["image"]
        if kernel_symbols(path) != imports(path)[0]:
            raise ValueError(f"{name}: kernel ordinal mismatch")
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
    verify(out, json.loads((out / "gaps.json").read_text()), (out / "GAPS.md").read_text())
    print("PASS replayed all links and verified both gap tables")
