# SPDX-License-Identifier: Apache-2.0
"""Check inline shape storage, stroked paths, clip and content regions."""

import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.ui_shapes import check as shapes
from link.ui_stroke import abi

button = shapes.button
require = button.require


def prepare(a, work, target):
    src, pins = shapes.prepare(a, work, target)
    for name, sha in [
        ("Layout", "9b0d5740fd1c742ac023962855d269e86ce67b17f6c128b7bbffb5de71606812"),
        ("Shapes", "96516f8e1a32a8559b5a592059f4bb1494fb1f6d0548d981b4380f5e109946c5"),
    ]:
        path = work / (name + ".swift")
        if name == "Shapes":
            path.write_bytes((shapes.HERE / path.name).read_bytes())
            src.append(path)
        require(name, button.digest(path), sha)
        subprocess.run(
            ["patch", "-F0", path, HERE / (name.lower() + ".patch")], check=True
        )
    return src, pins


def build(a):
    extra = [HERE / "Paths.swift", HERE / "Effects.swift"]
    image, _, _, flags, run = button.check_group(
        a,
        HERE,
        extra,
        "5b4d3d7de85a126d3a02eb7b88d27663d0b07e6062ed382e8c0d3b66267c76a6",
        (654, 10, 448, 4),
        (292, {"rebase": 2280, "bind": 394}),
        prepare,
    )

    prior = a.work / "FillClient.o"
    run(
        *flags,
        "-module-name",
        "FillClient",
        "-I",
        a.work,
        "-emit-object",
        shapes.HERE / "Client.swift",
        "-o",
        prior,
    )
    before = set((shapes.HERE / "imports.txt").read_text().splitlines())
    require(
        "retained fill references",
        before - set(button.output("llvm-nm", "-uj", prior)),
        set(),
    )
    abi.check(button, a, image, flags, run)
    native(a, extra)
    print("PASS 10 new strong, 448 strong and 4 weak total, 206 strong remaining")


def raster_source():
    raster = Path(os.environ["UI_PAINT"]).resolve()
    for name, sha in {
        "module.modulemap": "94c6e619d414c3831f2eb1366ed4774368463753faecd4585178d033fe53f1ae",
        "canvas.h": "ab9fbac9f8ab446c0acdd700c887a76d4d3f83b7aa789ca84f4f231c6139b7f0",
        "raster.h": "ce77b7db14e74e3cb6d99ac4cd97ffc06f55b59104f1e62f6a821229a3473363",
        "raster.c": "acf59c38d1cad14a9614bc7658b8936860498fda448545dbb64450136b54c4df",
    }.items():
        require(name, button.digest(raster / name), sha)
    return raster


def native(a, extra, prepare=prepare, additional=None, link_raster=False, module_flags=(), library_flags=()):
    old_client = a.work / "FillClient.swift"
    old_client.write_bytes((shapes.HERE / "Client.swift").read_bytes())
    baseline = shapes.HERE / "Raster.swift"
    require(
        "fill raster",
        button.digest(baseline),
        "3457c3e34ba8e8d6bfd86eb7649510243bc42e2b6876f5b97f9b325268a1ceb1",
    )
    controls = a.work / "Raster.swift"
    controls.write_bytes(baseline.read_bytes())
    subprocess.run(["patch", "-F0", controls, HERE / "raster.patch"], check=True)
    raster = raster_source()
    obj = a.work / "raster.o"
    subprocess.run(
        [
            "clang",
            "-I",
            os.environ["FREETYPE_INCLUDE"],
            "-c",
            raster / "raster.c",
            "-o",
            obj,
        ],
        check=True,
    )
    lib = os.environ["FREETYPE_LIB"]
    button.native(
        a,
        extra,
        [
            (
                "shapes",
                [
                    "-parse-as-library",
                    "-I",
                    raster,
                    "-L",
                    lib,
                    "-Xlinker",
                    "-rpath",
                    "-Xlinker",
                    lib,
                    "-lfreetype",
                    obj,
                    HERE / "Client.swift",
                    HERE / "Pixels.swift",
                    old_client,
                    controls,
                ],
            ),
            *(additional(raster, obj, lib) if additional else []),
            ("geometry", ["-parse-as-library", shapes.geo.HERE / "Client.swift"]),
            (
                "gestures",
                ["-parse-as-library", HERE.parent / "ui_gesture/Client.swift"],
            ),
        ],
        prepare,
        library_flags=[
            obj,
            "-L",
            lib,
            "-lfreetype",
            "-Xlinker",
            "-rpath",
            "-Xlinker",
            lib,
            *library_flags,
        ]
        if link_raster
        else [*library_flags],
        module_flags=[*(["-I", raster] if link_raster else []), *module_flags],
    )


if __name__ == "__main__":
    build(button.arguments(__doc__))
