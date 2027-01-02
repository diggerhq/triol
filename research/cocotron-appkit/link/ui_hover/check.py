# SPDX-License-Identifier: Apache-2.0
"""Exercise real CPU layout and compare independent client symbols to Ghostty."""
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK.parent))
from link.ui_transition.check import sources, digest, image, output, probe


def check(work, thin, color, numeric):
    require = probe.require_equal
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    expected = set((HERE / "imports.txt").read_text().splitlines())
    strong = {n for n, ordinal, weak in probe.chained(thin.read_bytes()) if ordinal == 22 and not weak}
    require("pointer imports", {n for n in strong if "_HoverRegionModifier" in n or "contextMenu9" in n}, expected)
    require("five names", len(expected), 5)
    # Read the actual ARM64 caller, including the inlined closure pair,
    # the two metadata arguments and both View conformance witnesses.
    asm = output("llvm-objdump", "-d", "--start-address=0x10001dff0",
                 "--stop-address=0x10001e144", thin)
    lines = {line.split(":")[0]: " ".join(line.split()[2:]) for line in asm if ":" in line}
    for pc, instruction in {
        "10001dff8": "stp x8, x9, [x29, #-0x80]",
        "10001dffc": "stur x0, [x29, #-0x70]",
        "10001e11c": "add x0, x0, #0x9a0",
        "10001e120": "add x1, x19, #0x70",
        "10001e128": "mov x8, x28",
        "10001e12c": "mov x2, x27",
        "10001e130": "mov x3, x21",
        "10001e134": "mov x4, x22",
        "10001e138": "mov x5, x23",
        "10001e13c": "mov x20, x24",
        "10001e140": "bl 0x1008ed81c",
    }.items():
        require(pc, lines[pc].startswith(instruction), True)
    raster = image.stroke.raster_source()
    ft = os.environ["FREETYPE_LIB"]
    files = sources(work, color)
    selection = LINK / "ui_selection"
    files.extend([selection / "Selection.swift", selection / "Session.swift"])
    swift = ["swiftc", "-swift-version", "6", "-parse-as-library", "-I", numeric, "-I", raster]

    def run(*args, **kwargs):
        sp.run(args, check=True, cwd=work, **kwargs)

    run("patch", "-F0", "-p1", "-i", selection / "view.patch")
    run(*swift, "-enable-library-evolution", "-whole-module-optimization", "-emit-object",
        "-module-name", "SwiftUI", *files, "-o", "before.o")
    before = {"_" + s for s in output("nm", "-gj", "--defined-only", work / "before.o")}
    require("before", before & expected, set())
    run("patch", "-F0", "-p1", "-i", HERE / "layout.patch")
    files.append(HERE / "Hover.swift")
    run("clang", "-fPIC", "-I", os.environ["FREETYPE_INCLUDE"], "-c", raster / "raster.c", "-o", "raster.o")
    run(*swift, "-enable-library-evolution", "-emit-library", "-emit-module", "-module-name", "SwiftUI",
        *files, "-L", numeric, "-lCoreGraphics", "-L", ft, "-lfreetype", "raster.o", "-o", "libSwiftUI.so")
    client = [*swift, "-I", work, "-O", HERE / "HoverDemand.swift"]
    run(*client, "-emit-object", "-o", "client.o")
    run(*client, "-emit-ir", "-o", "client.ll")
    imports = {"_" + s for s in output("nm", "-uj", work / "client.o")}
    exports = {"_" + s for s in output("nm", "-Dj", "--defined-only", work / "libSwiftUI.so")}
    require("provider", expected - exports, set())
    conformance = "_$s7SwiftUI20_HoverRegionModifierVAA04ViewE0AA"
    witness = conformance + "WP"
    require("extra witness", witness in exports and witness not in strong, True)
    demand = (expected - {conformance + "Mc"}) | {witness, "_$s7SwiftUI4ViewMp"}
    require("independent client", {n for n in imports if n.startswith("_$s7SwiftUI")}, demand)
    method, = (s[1:] for s in expected if s.endswith("lF"))
    signature = "ptr noalias sret(%swift.opaque), ptr, ptr, ptr, ptr, ptr, ptr, ptr noalias swiftself"
    require("opaque menu ABI", f'declare swiftcc void @"{method}"({signature})' in
            (work / "client.ll").read_text(), True)
    print("PASS pinned ARM64 caller, five new providers, optimized consumer and indirect result", flush=True)
    env = dict(os.environ, LD_LIBRARY_PATH=os.pathsep.join(map(str, (work, numeric, ft))))
    for layer in ("hover", "layering", "transition", "selection"):
        run(*swift, "-I", work, "-L", work, "-L", numeric, "-lSwiftUI", "-lCoreGraphics",
            LINK / ("ui_" + layer) / "Host.swift", "client.o", "-o", layer, env=env)
        run(work / layer, env=env)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp), *(Path(p).resolve() for p in sys.argv[1:]))
