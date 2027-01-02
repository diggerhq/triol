# SPDX-License-Identifier: Apache-2.0
"""Check both submitted frames against independent host pixels."""

import json
import sys
from pathlib import Path
from types import SimpleNamespace

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[2]))
from link.ui_draw import check as draw
from link.ui_image import check as image
from link.ui_image.presentation import bridge

typed = sys.argv[-1] == "--typed"
if typed:
    sys.argv.pop()
layout, runtime, src, sdk, tstart, kernel, cache, repeat, reference, out = (
    Path(p).resolve() for p in sys.argv[1:]
)
a = SimpleNamespace(
    layout=layout,
    runtime=runtime,
    src=src,
    sdk=sdk,
    tstart=tstart,
    stock_kernel=kernel,
    repeat_kernel=kernel,
    cache=cache,
    work=out,
    jobs=2,
)
pins, paths = draw.inputs(a)
draw.require(
    "two-submit AppKit",
    draw.digest(repeat),
    "cafc5433eee494201c24cb06cf56b85c64f4d9869702eb0061e221eaa8e38906",
)
out.mkdir()
headers = src / "darling/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
bridge.build(cache, runtime, headers, out)
raster = image.stroke.raster_source()
image.compile_raster(headers, out, raster)
image.compile_present(headers, out)
if typed:
    from link.ui_image.runtime.build import build

    build(a, headers, raster, pins, paths)
else:
    image.compile_present(headers, out, "Orientation")
    (out / "Orientation.h").write_bytes((here / "Orientation.h").read_bytes())
    (out / "module.modulemap").write_text(
        'module LabelBridge { header "Bridge.h" header "Orientation.h" export * }\n'
    )
    (out / "Bridge.h").write_bytes((here.parent / "Bridge.h").read_bytes())
    flags = [
        v
        for path in [here, raster, out]
        for v in ["-Xcc", f"-fmodule-map-file={path}/module.modulemap"]
    ]
    draw.clients(
        a,
        paths,
        Path(paths[draw.APP]),
        sources=[here / "Scene.swift", here.parent / "GlyphLine.swift"],
        flags_extra=["-I", out, *flags],
        link_extra=[
            out / "raster.o",
            out / "Present.o",
            out / "Orientation.o",
            paths[image.CG],
            paths[image.FT],
            paths[image.button.prior.FD],
        ],
    )

    def generic_imports(client):
        data = client.read_bytes()
        loads = [d["name"] for d in draw.probe.macho.read(data)["dylibs"]]
        required = {
            "_swift_allocateGenericClassMetadata",
            "_swift_allocateGenericValueMetadata",
            "_swift_getGenericMetadata",
            "_swift_getTypeByMangledNameInContext2",
            "_swift_initClassMetadata2",
        }
        draw.require(
            "generic metadata",
            {
                n
                for n, o, weak in draw.probe.chained(data)
                if o > 0 and loads[o - 1] == draw.CORE and not weak and n in required
            },
            required,
        )
        draw.require("standalone providers", set(loads) - set(pins), set())

    for executable in ("draw", "stale"):
        generic_imports(out / executable)


def screen(name):
    data = (reference / name).read_bytes()
    w, h = data[:2]
    draw.require(name, len(data), 2 + 4 * w * h)
    pixels = bytearray(bytes.fromhex("1d2b36") * (800 * 600))
    for y in range(224):
        row = bytearray(b"\xff" * 672 * 3)
        if y < h:
            for x in range(w):
                k = 2 + (y * w + x) * 4
                alpha = data[k + 3]
                row[x * 6 : x * 6 + 6] = (
                    bytes(
                        255 - alpha + (v * alpha + 127) // 255 for v in data[k : k + 3]
                    )
                    * 2
                )
        for j in range(2):
            start = ((48 + 2 * y + j) * 800 + 64) * 3
            pixels[start : start + len(row)] = row
    return bytes(pixels)


colors = [screen("label.rgba"), screen("short.rgba")]
draw.require(
    "independent frames",
    [draw.fnv(raw) for raw in colors],
    ["6cf0f0bcdf97d255", "75db6fb8d2cd74a5"],
)
draw.replay(a, pins, paths, Path(paths[draw.APP]), repeat, colors, ("repeat", "stale"))

proof = json.loads((out / "proof.json").read_text())["results"]
draw.require("display cases", len(proof), 8)
if typed:
    from link.ui_image.runtime.client import verify

    verify(a, pins, paths, repeat)
    sys.exit(0)
for name, result in proof.items():
    serial = result["serial"].splitlines()
    draw.require(name + " BOOL", serial.count("Swift BOOL Y/N"), 1)
    draw.require(
        name + " dispatch before drawing",
        serial.index("Swift BOOL Y/N") < serial.index("Swift.draw"),
        True,
    )
