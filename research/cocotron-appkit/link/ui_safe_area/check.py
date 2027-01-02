# SPDX-License-Identifier: Apache-2.0
"""Linux CPU behavior and independent optimized client on the #889 stack."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.ui_transition.check import digest, image, output, probe, sources


def check(work, thin, color, numeric):
    require = probe.require_equal
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    entries = probe.chained(thin.read_bytes())
    expected = (HERE / "imports.txt").read_text().splitlines()
    require("Ghostty slots", [entries[i] for i in (1598, 1599, 1783, 1784, 1785)],
            [(name, 22, False) for name in expected])
    support = "_$s7SwiftUI30_EnvironmentKeyWritingModifierVMa"
    require("client-only accessor", any(n == support for n, _, _ in entries), False)
    raster = image.stroke.raster_source()
    ft = os.environ["FREETYPE_LIB"]
    subprocess.run(["clang", "-fPIC", "-I", os.environ["FREETYPE_INCLUDE"], "-c",
                    raster / "raster.c", "-o", work / "raster.o"], check=True)
    swift = ["swiftc", "-swift-version", "6", "-parse-as-library", "-I", numeric, "-I", raster]
    files = sources(work, color)
    selection = HERE.parent / "ui_selection"
    files.extend([selection / "Selection.swift", selection / "Session.swift"])
    subprocess.run(["patch", "-F0", work / "View.swift", selection / "view.patch"], check=True)

    def provider():
        subprocess.run([*swift, "-enable-library-evolution", "-emit-library", "-emit-module",
                        "-module-name", "SwiftUI", *files, "-L", numeric, "-lCoreGraphics",
                        "-L", ft, "-lfreetype", "raster.o", "-o", "libSwiftUI.so"], cwd=work, check=True)
        return {"_" + n for n in output("nm", "-Dj", "--defined-only", work / "libSwiftUI.so")}

    require("unexpected #889 coverage", set(expected) & provider(), set())
    subprocess.run(["patch", "-F0", work / "Layout.swift", HERE / "layout.patch"], check=True)
    files.append(HERE / "SafeArea.swift")
    exports = provider()
    client = [*swift, "-I", work, "-O", HERE / "SafeAreaDemand.swift"]
    obj = work / "client.o"
    subprocess.run([*client, "-emit-object", "-o", obj], check=True)
    imports = {"_" + n for n in output("nm", "-uj", obj) if n.startswith("$s7SwiftUI")}
    require("SwiftUI client", imports, {*expected, support})
    require("provider", imports - exports, set())
    ir = subprocess.check_output([*client, "-emit-ir", "-o", "-"], text=True)
    for name in expected[:2]:
        require(name, f'declare swiftcc i64 @"{name[1:]}"()' in ir, True)
    print("PASS five pinned imports, client accessor and both 64-bit returns", flush=True)
    env = dict(os.environ, LD_LIBRARY_PATH=os.pathsep.join(map(str, (work, numeric, ft))))
    for layer in (HERE, selection, HERE.parent / "ui_transition", HERE.parent / "ui_layering"):
        binary = work / layer.name
        subprocess.run([*swift, "-I", work, "-L", work, "-L", numeric, "-lSwiftUI",
                        "-lCoreGraphics", layer / "Host.swift", obj, "-o", binary], check=True, env=env)
        subprocess.run([binary], check=True, env=env)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp), *(Path(p).resolve() for p in sys.argv[1:]))
