# SPDX-License-Identifier: Apache-2.0
"""Serial input through the signed typed SwiftUI label client only."""

import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.ui_draw import check as draw
from link.ui_image import check as image

scroll = "--scroll" in sys.argv
if scroll:
    sys.argv.remove("--scroll")
editor = "--editor" in sys.argv
if editor:
    sys.argv.remove("--editor")
scene = HERE.parent / "ui_editor" if editor else HERE
if scroll:
    if editor:
        raise ValueError("select one scene")
    scene = HERE.parent / "ui_scroll"
layout, runtime, src, sdk, tstart, kernel, cache, repeat, typed, out = (
    Path(v).resolve() for v in sys.argv[1:]
)
a = SimpleNamespace(
    layout=layout,
    runtime=runtime,
    src=src,
    sdk=sdk,
    tstart=tstart,
    cache=cache,
    work=out,
)
pins, paths = draw.inputs(a)
out.mkdir()
provider = typed / "SwiftUI"
lib = image.button.prior.LIB
draw.require(
    "typed provider",
    draw.digest(provider),
    "0b9e1377ae6e9eec58d89e0b681c87696281c97dc6b65e7115d0958d3ad5b75f",
)
draw.require(
    "two-submit AppKit",
    draw.digest(repeat),
    "cafc5433eee494201c24cb06cf56b85c64f4d9869702eb0061e221eaa8e38906",
)
root = HERE.parents[3]
path = "research/cocotron-appkit/link/ui_image"
tree = out / "headers"
tree.mkdir()
subprocess.run(
    ["tar", "-xC", tree],
    input=subprocess.check_output(
        [
            "git",
            "-C",
            root,
            "archive",
            "28763a2191a8de4655861ffbc51f31ce70cc5087",
            path + "/runtime",
            path + "/Bridge.h",
        ]
    ),
    check=True,
)
modules = [tree / path / "runtime", image.PRESENT, image.stroke.raster_source(), HERE]
extra = [
    "-I",
    typed,
    *[
        arg
        for module in modules
        for arg in ["-Xcc", f"-fmodule-map-file={module}/module.modulemap"]
    ],
]
draw.clients(
    a,
    paths,
    Path(paths[draw.APP]),
    sources=[
        HERE / "Keys.swift",
        scene / "Scene.swift",
        *([scene / "Offset.swift"] if scroll else []),
        *([scene / "Editing.swift"] if editor else []),
    ],
    flags_extra=extra,
    link_extra=[provider],
    driver=(scene if editor else HERE) / "Driver.m",
)
loads = [
    d["name"] for d in draw.probe.macho.read((out / "draw").read_bytes())["dylibs"]
]
draw.require(
    "keyboard loads", loads, [draw.APP, lib, draw.CORE, draw.OBJC, draw.SYSTEM, draw.CF]
)
draw.require(
    "typed dependencies",
    {d["name"] for d in draw.probe.macho.read(provider.read_bytes())["dylibs"]}
    - set(pins),
    set(),
)
pins[lib] = {"s1": "0x110000000", "s2": "0x733400000"}
paths[lib] = str(provider)
add, letter = "6cf0f0bcdf97d255", "75db6fb8d2cd74a5"
pixels = {
    letter: "8ba021ec91e6ad1f53330ce1f8973293fd3176e3b855fd75ef05de4bdc5ca0f4",
    add: "3f5497cffe68f1c9d28ea491d8eaabcd4108eef6d8b4273edfe24fb1a9dd7d0f",
}
before, after = (letter, add) if editor else (add, letter)


def replay(case):
    slide, cancel = case
    dest = out / (slide + ("-blur" if cancel else ""))
    cmd = draw.launch_command(a, pins, paths, slide, dest, out / "draw", repeat, cancel)
    with dest.with_suffix(".log").open("w") as log:
        subprocess.run(cmd, stdout=log, check=True)
    cases = [b"q"] if cancel else [b"q", b"x", b"Q"]
    if editor:
        cases = [b"\x08" if cancel else b"\x08Add"]
    for key in cases:
        name = "edit" if editor else key.decode()
        fired = (editor or key == b"q") and not cancel
        draw.scanout(dest, kernel, key=key)
        serial = dest / "ramfb.log"
        text = serial.read_text()
        serial.rename(dest / (name + ".log"))
        ppm = dest / "screen.ppm"
        draw.require("QMP pixels", draw.digest(ppm), pixels[after if fired else before])
        ppm.rename(dest / (name + ".ppm"))
        draw.require(
            "key order",
            re.findall(r"^(key .+|focus changed|Swift\.draw)$", text, re.MULTILINE),
            [
                "Swift.draw",
                "key ready",
                *(["key down", "key up"] * (len(key) - 1)),
                "key down",
                *(["focus changed", "Swift.draw"] if cancel else []),
                "key up",
                *(["Swift.draw"] if fired else []),
                "key done",
            ],
        )
        draw.require(
            "input", re.findall(r"^input (.)$", text, re.MULTILINE), list(key.decode())
        )
        draw.require(
            "submissions",
            re.findall(r"FRAME surface=1 hash=(\w+)", text),
            [before] + ([after] if fired else [before] if cancel else []),
        )
        draw.require("exit", re.findall(r"EXIT status=(\d+)", text), ["37"])
        draw.require(
            "display",
            re.findall(r"DISPLAY mapped=1 hash=(\w+)", text),
            [after if fired else before],
        )
        print("PASS", slide, key, cancel, flush=True)


with ThreadPoolExecutor(2) as pool:
    list(pool.map(replay, [(s, c) for c in (True, False) for s in ("s1", "s2")]))
