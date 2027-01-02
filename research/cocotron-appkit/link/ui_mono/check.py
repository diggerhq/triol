# SPDX-License-Identifier: Apache-2.0
"""Run the monospaced host client and verify independent ARM64 demand."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK))
from combine import symbols, probe, prepare

VIEW = (LINK / "ui_view/View.swift").read_text().replace("fileprivate ", "internal ")
BASE = [LINK / "ui_environment/Environment.swift", LINK / "ui_values/Values.swift"]


def run(*args, **kwargs):
    sp.run(args, check=True, **kwargs)


def arm(work, thin):
    data = thin.read_bytes()
    probe.require_equal("slice", hashlib.sha256(data).hexdigest(), probe.PIN["sha256"])
    expected = {name for name, ordinal, weak in probe.chained(data)
                if ordinal == 22 and not weak and name.startswith("_$s7SwiftUI4ViewPAAE10monospacedy")}
    probe.require_equal("pinned slots", len(expected), 2)
    probe.require_equal("group", sorted(expected), sorted((HERE / "imports.txt").read_text().splitlines()))
    target = "arm64-apple-macosx15.0"
    prepare(work, target)
    # Keep the actual View requirements, witnesses and environment. This
    # modifier-only diagnostic does not need the platform text/color leaves.
    graph = VIEW.split("extension Text: View")[0]
    (work / "View.swift").write_text("\n".join(line for line in graph.splitlines()
                                               if "case text(" not in line and "case color(" not in line))
    flags = ["swiftc", "-frontend", "-swift-version", "6", "-target", target, "-I", work,
             "-disable-implicit-string-processing-module-import", "-parse-as-library",
             "-enable-library-evolution", "-O"]
    base = [*flags, "-module-name", "SwiftUI", *BASE, "View.swift"]
    run(*base, "-emit-object", "-o", "before.o", cwd=work)
    for action, suffix in [("module", "swiftmodule"), ("object", "o")]:
        run(*base, HERE / "Monospaced.swift", "-emit-" + action, "-o", "SwiftUI." + suffix, cwd=work)
    run(*flags, "-module-name", "Consumer", HERE / "MonoDemand.swift",
        "-emit-object", "-o", "client.o", cwd=work)
    before, _ = symbols(work / "before.o")
    public, _ = symbols(work / "SwiftUI.o")
    _, client = symbols(work / "client.o")
    probe.require_equal("omission", sorted(expected & before), [])
    probe.require_equal("missing providers", sorted(expected - public), [])
    probe.require_equal("missing consumer imports", sorted(expected - client), [])
    print("PASS both ARM64 names, consumer and omission", flush=True)


def host(work, color, numeric):
    sys.path.insert(0, str(LINK.parent))
    from link.ui_transition.check import sources, image
    files = sources(work, color)
    plane = LINK / "ui_image/TextPlane.swift"
    shutil.copy(plane, work)
    files[files.index(plane)] = work / plane.name
    for patch in ("text.patch", "render.patch"):
        run("patch", "-F0", "-p1", "-i", HERE / patch, cwd=work)
    raster = image.stroke.raster_source()
    ft = os.environ["FREETYPE_LIB"]
    run("clang", "-fPIC", "-I", os.environ["FREETYPE_INCLUDE"], "-c",
        raster / "raster.c", "-o", work / "raster.o")
    flags = ["swiftc", "-swift-version", "6", "-I", numeric, "-I", raster,
             "-L", numeric, "-lCoreGraphics", "-L", ft, "-lfreetype"]
    run(*flags, "-whole-module-optimization", "-parse-as-library", "-module-name", "SwiftUI", *files,
        HERE / "Monospaced.swift", HERE / "Host.swift", "raster.o", "-o", "host", cwd=work)
    run(work / "host", env=dict(os.environ, LD_LIBRARY_PATH=f"{numeric}:{ft}"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("thin", "color", "numeric"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        (work / "arm").mkdir()
        arm(work / "arm", args.thin)
        host(work, args.color.resolve(), args.numeric.resolve())
