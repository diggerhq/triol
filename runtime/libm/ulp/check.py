#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Measure L12 in a temporary build and compare every export with table.csv."""
import csv
import difflib
import hashlib
import io
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
LIB = HERE.parent
sys.path.insert(0, str(LIB / "tools"))
import run as l12

# Largest L12 edge prefix is the 12**3 Cartesian product for fma.
N = 100_000 + 12**3
GRADE = "grade_within_documented_ulp"
DIRECTED = set("""
__math_errhandling feclearexcept fegetenv fegetexceptflag fegetround
feholdexcept feraiseexcept fesetenv fesetexceptflag fesetround fetestexcept
feupdateenv nan nanf nanl
""".split())


def measure(root, mutant=False):
    source = LIB
    extra = []
    if mutant:
        # Use L12's existing rename/link hook with our own range fault.
        source = root / "negative/runtime/libm"
        shutil.copytree(LIB / "tools", source / "tools")
        shutil.copytree(LIB / "harness", source / "harness")
        shutil.copyfile(HERE / "mutant.c", source / "harness/mutant.c")
        for name in ("facts", "third_party", "src"):
            (source / name).symlink_to(LIB / name)
        (source.parent / "libsystem").symlink_to(LIB.parent / "libsystem")
        extra = ["--only", "sin", "--mutant", "sin_up_sparse"]
    out = root / ("mutant" if mutant else "clean")
    proc = subprocess.run([sys.executable, "-B", source / "tools/run.py",
                           "--out", out, "--vectors-dir", root / "vectors",
                           "--n", str(N), *extra])
    result = json.loads((out / "result.json").read_text())
    failed = [s["name"] for s in result["steps"] if not s["ok"]]
    if proc.returncode != int(mutant) or failed != ([GRADE] if mutant else []):
        raise SystemExit(f"unexpected L12 outcome: exit {proc.returncode}, failed {failed}")
    return result["lines"]


def read_max(name, line, vectors):
    key, fields = l12.parse_f(line)
    if key != name or int(fields["n"]) != N or any(
            int(fields[k]) for k in ("bad", "zs", "aux")):
        raise ValueError(line)
    maximum = int(fields["max"])
    if maximum == 0:
        return maximum, "", "", "", ""
    index = int(fields["worst"])
    with (vectors / (name + ".bin")).open("rb") as f:
        f.seek(index * 48)
        args = struct.unpack("<3Q", f.read(24))
    return maximum, index, *(f"{x:016x}" for x in args)


def table(lines, vectors):
    exports = json.loads((LIB / "facts/exports.json").read_text())["exports"]
    bounds = json.loads((LIB / "facts/ulp.json").read_text())["max_ulp"]
    if lines.keys() != bounds.keys():
        raise ValueError(f"unmatched numeric rows: {lines.keys() ^ bounds.keys()}")
    digest = hashlib.sha256()
    for name in sorted(lines):
        digest.update((vectors / (name + ".bin")).read_bytes())
    print("vector SHA256", digest.hexdigest())
    buf = io.StringIO()
    rows = csv.writer(buf, lineterminator="\n")
    rows.writerow("v,symbol,source,mode,n,skip,L12_limit,max_ulp,index,a,b,c,proposal".split(","))
    children = 0
    for export in exports:
        name = export["sym"][1:]
        alias = (export["by"] or "")[1:]
        source = name if name in lines else alias
        if source in lines:
            maximum, index, *args = read_max(source, lines[source], vectors)
            _, fields = l12.parse_f(lines[source])
            proposal = ""
            if maximum > 1:
                children += 1
                proposal = f"L12-1-{children}"
            rows.writerow([0, name, source, "numeric", N, fields["skip"], bounds[source],
                           maximum, index, *args, proposal])
        else:
            if export["kind"] == "unsupported":
                mode = "unsupported"
            elif name in ("_FE_DFL_ENV", "signgam"):
                mode = "data"
            elif name in DIRECTED:
                mode = "directed"
            else:
                raise ValueError(f"unclassified export: {name}")
            rows.writerow([0, name, alias or name, mode] + [""] * 9)
    print(f"{len(exports)} exports, {len(lines)} numeric kernels, {children} proposals")
    return buf.getvalue()


def main():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        lines = measure(root)
        vectors, = (root / "vectors").iterdir()
        actual = table(lines, vectors)
        expected = (HERE / "table.csv").read_text()
        if actual != expected:
            sys.exit("".join(difflib.unified_diff(expected.splitlines(True),
                                                  actual.splitlines(True), "table.csv", "run")))
        print("PASS table reproduced. Expect one grade failure for the sin mutant.", flush=True)
        mutant = measure(root, mutant=True)
        maximum, _, a, _, _ = read_max("sin", mutant["sin"], vectors)
        x, = struct.unpack(">d", bytes.fromhex(a))
        if maximum <= 1 or not 0.5 <= x < 0.75:
            sys.exit("range mutant escaped detection")
        print(f"PASS sin range mutant rejected at {x.hex()} ({maximum} ULP)")


if __name__ == "__main__":
    main()
