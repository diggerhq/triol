"""Rebuild the two layout reexports and optionally check strict I02 links."""
import argparse
from collections import Counter
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import COLLECTION, LAYOUT, build, diagnostic, digest, exports, probe, require
from link.layout_order import compare, link_pair
from link.strict import CF, FD, OBJC, SYSTEM

CXX = "/usr/lib/libc++.1.dylib"
ABI = "/usr/lib/libc++abi.dylib"
ALLOCATORS = {"__Znwm", "__ZdlPvm"}
STRICT = {
    COLLECTION: ("f36b186c292c4207ce204fb5ebec20d4b9a331e6f21f44802758e6809da49757",
                 {1: 2, 2: 7, 3: 8}),
    LAYOUT: ("69d211ec2b113ada358a9bef710a6d929aa54074d84bcef6578a0f2ed88b1a0e",
             {1: 8, 2: 14, 3: 15, 4: 9, 5: 4, 6: 20, -3: 314}),
}
BASE = {
    COLLECTION: ("fec13ef445258858c5bbc8964769745a6b19308b4ea8d5c4a44746a0e1dfa57e", 17, 0),
    LAYOUT: ("e95cdfc3a96a76daea73fa57db71a90c8402883995e40af665b96255f6c82a79", 72, 312),
}


def check_delta(before, after, direct, library_count, coalesced=()):
    """Only the named C++ allocation operators may newly use weak lookup."""
    expected = []
    for name, ordinal, weak in before:
        if ordinal == -3:
            require("local weak lookup", name in direct, True)
            expected.append((name, ordinal, weak))
        else:
            require("unresolved baseline", (ordinal, weak), (-2, False))
            expected.append((name, -3 if name in coalesced else 1, False))
    actual = []
    for name, ordinal, weak in after:
        if ordinal != -3:
            require("provider index", 1 <= ordinal <= library_count, True)
            ordinal = 1
        actual.append((name, ordinal, weak))
    require("layout bindings", sorted(actual), sorted(expected))


def run(a):
    a.metal = a.src/"darling/src/external/metal"
    a.work.mkdir()
    baseline = a.work/"baseline"
    baseline.mkdir()
    for install, units in build(a, layout_only=True).items():
        name = Path(install).name
        _, public, before = diagnostic(baseline, install, units, [], ("1", "1"))
        require(name, (digest(baseline/name), sum(o == -2 for _, o, _ in before),
                       sum(o == -3 for _, o, _ in before)), BASE[install])
        require("local definitions", {n for n, o, _ in before if o == -3} - public, set())
        if not a.sdk:
            continue
        libraries = [FD, CF, OBJC, SYSTEM]
        if install == LAYOUT:
            libraries.append(CXX)
        paths = [a.sdk/lib.lstrip("/") for lib in libraries]
        if install == LAYOUT:
            libraries.append(ABI)  # LLD adds the reexported ABI library.
        image = a.work/name
        cmd = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
               "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name",
               install, "-compatibility_version", "1", "-current_version", "1",
               *units, *paths, "-syslibroot", a.sdk, "-Z", "-o", image]
        subprocess.run(cmd, check=True)
        data = image.read_bytes()
        info = probe.macho.read(data)
        require("identity", (info["id"], info["subtype"], info["filetype"]), (install, "arm64", "dylib"))
        require("libraries", [(d["name"], d["kind"]) for d in info["dylibs"]],
                [(lib, "load") for lib in libraries])
        require("exports", exports(image), public)
        imports = probe.chained(data)
        check_delta(before, imports, public, len(libraries), ALLOCATORS if install == LAYOUT else ())
        require("strict image and ordinals", (digest(image), dict(Counter(o for _, o, _ in imports))),
                STRICT[install])
        if a.upward and install == LAYOUT:
            compare(a.src, a.work, cmd, public, imports)
        if a.ld64 and install == LAYOUT:
            link_pair(a.ld64, a.sdk, units, paths, image, public)
        print(name, digest(image), len(public), "exports,", sum(o > 0 for _, o, _ in imports),
              "external bindings")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "work", "--sdk", "--ld64"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--upward", action="store_true")
    args = parser.parse_args()
    if (args.upward or args.ld64) and not args.sdk:
        parser.error("--upward and --ld64 require --sdk")
    run(args)
