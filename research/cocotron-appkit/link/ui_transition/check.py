# SPDX-License-Identifier: Apache-2.0
"""Standalone Linux transition check on the attributed text stack."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK.parent))
from link.check import digest, output, probe
from link.ui_image import check as image
from link.ui_direct import check as direct
from link.ui_transaction import check as transaction


def sources(work, color):
    for path in (color, LINK/"ui_font/Font.swift", LINK/"ui_animation/Animation.swift"):
        direct.freeze(path, work)
    transaction.freeze(work/"Animation.swift", work/"Animation.swift")
    files, _ = image.prepare(SimpleNamespace(direct=work, transaction=work), work, False)
    # Apply the routing layers to private copies. Never patch an input.
    files.extend(LINK/("ui_" + path + ".swift") for path in (
        "image/Image", "image/GlyphLine", "image/TextPlane", "routing/Routing",
        "keyboard/Keys", "keyboard/Keyboard", "editor/Editing", "editor/TextEditor",
        "scroll/Offset", "scroll/Scroll", "accessibility/Accessibility", "layering/Layering",
        "items/Items", "field/Field", "controls/Controls", "effects/Compositing",
        "timeline/Timeline", "attributed/Attributed", "transition/Transition"))
    for i, path in enumerate(files):
        if path.stem in ("Image", "Effects", "Accessibility", "Environment", "Keyboard", "Text"):
            files[i] = work/path.name
            shutil.copyfile(path, files[i])
    for layer in ("scroll", "accessibility", "layering", "items", "effects", "transition"):
        directory = LINK/("ui_" + layer)
        subprocess.run(["patch", "-F0", work/"Layout.swift", directory/"layout.patch"], check=True)
    for patch in ("layering/render", "effects/render", "field/input", "attributed/text", "transition/render"):
        subprocess.run(["patch", "-p1", "-F0", "-i", LINK/("ui_" + patch + ".patch")],
                       cwd=work, check=True)
    return files


def check(work, thin, color, numeric):
    require = probe.require_equal
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    expected = set((HERE/"imports.txt").read_text().splitlines())
    strong = {n for n, ordinal, weak in probe.chained(thin.read_bytes()) if ordinal == 22 and not weak}
    require("transition imports", {n for n in strong if n.startswith(
        ("_$s7SwiftUI13AnyTransitionV", "_$s7SwiftUI18TransitionTraitKeyV"))}, expected)
    raster = image.stroke.raster_source()
    ft = os.environ["FREETYPE_LIB"]
    subprocess.run(["clang", "-fPIC", "-I", os.environ["FREETYPE_INCLUDE"], "-c",
                    raster/"raster.c", "-o", work/"raster.o"], check=True)
    swift = ["swiftc", "-swift-version", "6", "-parse-as-library", "-I", numeric, "-I", raster]
    subprocess.run([*swift, "-enable-library-evolution", "-emit-library", "-emit-module",
                    "-module-name", "SwiftUI", *sources(work, color), "-L", numeric,
                    "-lCoreGraphics", "-L", ft, "-lfreetype", "raster.o", "-o", "libSwiftUI.so"],
                   cwd=work, check=True)
    client = [*swift, "-I", work, "-O", HERE/"TransitionDemand.swift"]
    subprocess.run([*client, "-emit-object", "-o", work/"client.o"], check=True)
    imports = {"_" + s for s in output("nm", "-uj", work/"client.o")}
    exports = {"_" + s for s in output("nm", "-Dj", "--defined-only", work/"libSwiftUI.so")}
    require("client", expected - imports, set())
    require("provider", expected - exports, set())
    ir = subprocess.check_output([*client, "-emit-ir", "-o", "-"], text=True)
    for prefix, args in (("4move", "i8"), ("5scale", "double, double, double"),
                         ("7opacity", ""), ("8combined", "ptr, ptr")):
        name, = (s[1:] for s in expected if s.startswith("_$s7SwiftUI13AnyTransitionV" + prefix))
        require(prefix, f'declare swiftcc ptr @"{name}"({args})' in ir, True)
    print("PASS five Ghostty names and independent client calling conventions", flush=True)
    env = dict(os.environ, LD_LIBRARY_PATH=os.pathsep.join(map(str, (work, numeric, ft))))
    for layer in ("transition", "items", "effects", "timeline", "attributed"):
        subprocess.run([*swift, "-I", work, "-L", work, "-L", numeric, "-lSwiftUI",
                        "-lCoreGraphics", LINK/("ui_" + layer)/"Host.swift", work/"client.o",
                        "-o", work/layer], check=True, env=env)
        subprocess.run([work/layer], check=True, env=env)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp), *(Path(p).resolve() for p in sys.argv[1:]))
