# SPDX-License-Identifier: Apache-2.0
"""Verify SwiftUI shape resolution and host raster output."""

import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.ui_geometry import check as geo

button = geo.button
require = button.require


def prepare(a, work, target):
    src, pins = geo.prepare(a, work, target)
    layout = work / "Layout.swift"
    require(
        "geometry layout",
        button.digest(layout),
        "92d566084b74cbd8070d7e67b6673eae43b9003080c84f2b88bde8329b73f5e5",
    )
    code = (
        layout.read_text()
        .replace("    case reader(", "    case shape(ShapePaint)\n    case reader(")
        .replace(
            "            if case .reader",
            "            if case .shape = rule { return leaf(width ?? 10, height ?? 10) }\n            if case .reader",
        )
        .replace("case .stack, .reader:", "case .stack, .reader, .shape:")
    )
    layout.write_text(code)
    return [*src, geo.HERE / "Geometry.swift"], pins


def abi(image, group):
    lines = button.output("llvm-objdump", "-d", image)

    def instructions(suffix):
        (name,) = [n for n in group if n.endswith(suffix)]
        (idx,) = [i for i, line in enumerate(lines) if line.endswith("<" + name + ">:")]
        body = []
        for line in lines[idx + 1 :]:
            if not line.strip():
                break
            body.append(" ".join(line.split()[2:]).split(";")[0].strip())
        return body

    # Frozen corner radii pass through d0...d3. The erased style returns
    # its box in x0 after destroying the consumed generic input.
    require("radii", instructions("A3JtcfC")[0], "ret")
    erased = instructions("RzlufC")
    require("box result", "mov x0, x21" in erased and "mov x21, x0" in erased, True)
    for suffix, level in [
        ("7primaryACvgZ", 0),
        ("9secondaryACvgZ", 1),
        ("8tertiaryACvgZ", 2),
    ]:
        body = instructions(suffix)
        require(
            suffix, body[:2], [f"mov {'w0' if level else 'x0'}, #0x{level:x}", "ret"]
        )


def build(a):
    extra = [HERE / "Shapes.swift"]
    image, group, *_ = button.check_group(
        a,
        HERE,
        extra,
        "2e75ea8fef224710f81490ac2d13247c9a25e3da021ef4186a924bb8f9feb6e0",
        (654, 31, 438, 4),
        (291, {"rebase": 2118, "bind": 389}),
        prepare,
    )
    abi(image, group)
    raster = Path(os.environ["UI_PAINT"]).resolve()
    for name, sha in {
        "module.modulemap": "94c6e619d414c3831f2eb1366ed4774368463753faecd4585178d033fe53f1ae",
        "canvas.h": "ab9fbac9f8ab446c0acdd700c887a76d4d3f83b7aa789ca84f4f231c6139b7f0",
        "raster.h": "ce77b7db14e74e3cb6d99ac4cd97ffc06f55b59104f1e62f6a821229a3473363",
        "raster.c": "acf59c38d1cad14a9614bc7658b8936860498fda448545dbb64450136b54c4df",
    }.items():
        require(name, button.digest(raster / name), sha)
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
                    HERE / "Raster.swift",
                ],
            ),
            ("geometry", ["-parse-as-library", geo.HERE / "Client.swift"]),
            (
                "gestures",
                ["-parse-as-library", HERE.parent / "ui_gesture/Client.swift"],
            ),
        ],
        prepare,
    )
    print("PASS 31 new strong, 438 strong and 4 weak total, 216 strong remaining")


if __name__ == "__main__":
    build(button.arguments(__doc__))
