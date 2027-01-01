"""Inputs and arm64 two-level import facts for I02-1."""
import csv
import json
import re
import runpy
import subprocess
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
I02 = HERE.parent / "darling-userland"
L04 = runpy.run_path(str(HERE.parents[1] / "runtime/libsystem_kernel/tools/run.py"))
MATRIX = HERE.parent / "v2-demand/matrix.tsv"
TABLE = json.loads((I02 / "table.json").read_text())
NAMES = ("libsystem_c", "libsystem_pthread", "libsystem_malloc", "libsystem_platform",
         "libdispatch", "libdyld", "libsystem_info", "libsystem_blocks", "libxpc",
         "libobjc.A", "libSystem.B")


def image(name):
    row, = (r for r in TABLE["rows"] if Path(r["image"]).name == name + ".dylib")
    return row


def demand():
    apps = defaultdict(set)
    with MATRIX.open() as f:
        for row in csv.DictReader(f, delimiter="\t"):
            apps[row["symbol"]].update(row["app_ids"].split(","))
    return {k: len(v) for k, v in apps.items()}


def imports(path):
    out = subprocess.check_output(["llvm-nm", "--arch=arm64", "-um", path], text=True)
    kernel, private = set(), set()
    for line in out.splitlines():
        match = re.search(r"external (\S+)(?: \(from ([^)]+)\))?$", line)
        if not match:
            raise ValueError(f"unparsed import in {path}: {line}")
        symbol, provider = match.groups()
        if provider == "libsystem_kernel":
            kernel.add(symbol)
        if re.match(r"_*(?:darling|dserver_|mldr|linux_|elfcalls?_)", symbol):
            private.add(symbol)
    return kernel, private
