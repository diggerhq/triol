# SPDX-License-Identifier: Apache-2.0
"""Verify both Swift overlays together without rebuilding or running the SDK."""

import argparse
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.check import digest, probe

CF = "/usr/lib/swift/libswiftCoreFoundation.dylib"
CG = "/usr/lib/swift/libswiftCoreGraphics.dylib"
SCALAR = "_$s12CoreGraphics7CGFloatV"
IDENTITY = {SCALAR + suffix for suffix in ("Mn", "N", "SEAAMc", "SeAAMc")}
require = probe.require_equal


def demand():
    import csv

    names = {CF: set(), CG: set()}
    with (HERE.parents[2] / "v2-demand/matrix.tsv").open() as stream:
        for row in csv.DictReader(stream, delimiter="\t"):
            if row["lib"] in names and "ghostty" in row["app_ids"].split(","):
                names[row["lib"]].add(row["symbol"])
    require("demand", (len(names[CF]), len(names[CG])), (9, 7))
    require("scalar imports", {s for s in names[CF] if s.startswith(SCALAR)}, IDENTITY)
    return names


def verify(names, cf, cg):
    foundation = probe.macho.read(cf.read_bytes())
    graphics = probe.macho.read(cg.read_bytes())
    require("install names", (foundation["id"], graphics["id"]), (CF, CG))
    require("CoreFoundation -> CoreGraphics",
            [d["kind"] for d in foundation["dylibs"] if d["name"] == CG], ["reexport"])
    direct, owner = exports(cf), exports(cg)
    require("duplicate CGFloat definitions", {n for n in direct if n.startswith(SCALAR)}, set())
    require("direct CoreFoundation", direct & names[CF], names[CF] - IDENTITY)
    require("reexported CGFloat", owner & names[CF], IDENTITY)
    require("direct CoreGraphics", names[CG] - owner, set())


def check(thin, cf, cg):
    names = demand()
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    data = thin.read_bytes()
    libraries = probe.macho.read(data)["dylibs"]
    rows = probe.chained(data)
    for ordinal, lib in [(26, CF), (47, CG)]:
        dep = libraries[ordinal - 1]
        require("dependency", (dep["name"], dep["kind"]), (lib, "load"))
        require(lib, sorted((n, w) for n, o, w in rows if o == ordinal),
                [(n, False) for n in sorted(names[lib])])
    verify(names, cf, cg)
    pins = {name: sha for name, sha, *_ in json.loads((HERE / "closure.json").read_text())}
    for lib, image in [(CF, cf), (CG, cg)]:
        require(lib, digest(image), pins[lib])
    print("PASS ordinal 26: 5 direct + 4 reexported, ordinal 47: 7 direct, one CGFloat")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("thin", "foundation", "graphics"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    check(args.thin, args.foundation, args.graphics)
