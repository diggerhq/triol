# SPDX-License-Identifier: Apache-2.0
"""Strict CoreUI options provider and signed standalone client."""

import subprocess as sp
import sys
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.catalog import CUI, LIB
from link.cf_overlay.boot import draw, replay
from link.imageio import IO
from link.strict import CF, FD, OBJC, SYSTEM

runtime, layout, sdk, units, out = (Path(x).resolve() for x in sys.argv[1:6])
pins, files = draw.inputs(SimpleNamespace(runtime=runtime, layout=layout))
extra = set((HERE / "extra.txt").read_text().splitlines())
for row in (HERE / "units.sha256").read_text().splitlines():
    sha, relative = row.split()
    draw.require(relative, draw.digest(units / relative), sha)
draw.require("added names", len(extra), 33)
out.mkdir()
base = [
    "ld64.lld",
    "-arch",
    "arm64",
    "-platform_version",
    "macos",
    "11",
    "11",
    "-fixup_chains",
    "-no_uuid",
    "-adhoc_codesign",
    "-syslibroot",
    sdk,
    "-Z",
    "-undefined",
    "error",
    "--error-limit=0",
]
common = [sdk / k[1:] for k in (FD, CF, OBJC, SYSTEM)]


darling, tstart, kernel = (Path(x).resolve() for x in sys.argv[6:])
headers = darling / "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
root = darling / "src/private-frameworks/CoreUI"
options = root / "src/CUIDrawOptions.m"
draw.require(
    "options",
    draw.digest(options),
    "74c7c9999a718da0650b722abe22b71ad7ff0d3038ad5c6da7832ead53616987",
)
draw.require(
    "header",
    draw.digest(root / "include/CoreUI/CUIDrawOptions.h"),
    "6f7f122ce605ab9d2ae27b31205be626daf8568e5bceaa8b95ef19f59fc88b31",
)


def compile_unit(src, obj):
    sp.run(
        [
            "clang",
            "-target",
            "arm64-apple-macos11",
            "-isysroot",
            headers,
            "-I",
            root / "include",
            "-O2",
            "-c",
            src,
            "-o",
            obj,
        ],
        check=True,
    )


compile_unit(options, out / "options.o")
old = Path(files[CUI])
original = exports(old)
draw.require("old names", len(original), 45)
draw.require("overlap", original & extra, set())
cg = "/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics"
objects = [
    units / row.split()[1] for row in (HERE / "units.sha256").read_text().splitlines()
]
for label, added in [("baseline", set()), ("expanded", extra)]:
    want = original | added
    flags = []
    if added:
        api = out / "expanded.api"
        api.write_text("".join(n + "\n" for n in sorted(want)))
        flags = [out / "options.o", "-exported_symbols_list", api]
    dst = out / ("CoreUI." + label)
    sp.run(
        [
            *base,
            "-dylib",
            "-compatibility_version",
            "1",
            "-current_version",
            "608.3",
            "-install_name",
            CUI,
            *objects,
            *flags,
            files[LIB],
            common[1],
            common[0],
            common[3],
            common[2],
            files[cg],
            files[IO],
            "-o",
            dst,
        ],
        check=True,
    )
    draw.require(label + " exports", exports(dst), want)
    if label == "baseline":
        draw.require("original", draw.digest(dst), draw.digest(old))
    else:
        draw.require(
            "binding set",
            set(draw.probe.chained(dst.read_bytes())),
            set(draw.probe.chained(old.read_bytes())),
        )
        files[CUI] = str(dst)
    print(label, len(want), draw.digest(dst))
obj = out / "client.o"
compile_unit(HERE / "client.c", obj)
client = out / "client"
for label in ("baseline", "expanded"):
    cmd = [
        *base,
        "-pagezero_size",
        "0x4000",
        obj,
        out / ("CoreUI." + label),
        files[cg],
        *common,
        "-o",
        client,
    ]
    if label == "baseline":
        r = sp.run(cmd, capture_output=True, text=True, check=False)
        draw.require("omission", r.returncode, 1)
        draw.require(
            "missing",
            {
                line.split("undefined symbol: ")[1]
                for line in r.stderr.splitlines()
                if "undefined symbol: " in line
            },
            extra,
        )
    else:
        sp.run(cmd, check=True)
needed = set()
todo = [draw.DYLD, CUI, cg]
while todo:
    key = todo.pop()
    if key in needed:
        continue
    if key not in pins:
        raise ValueError(key)
    needed.add(key)
    todo.extend(
        d["name"]
        for d in draw.probe.macho.read(Path(files[key]).read_bytes())["dylibs"]
    )
replay(
    tstart,
    kernel,
    out,
    "/bin/options",
    client,
    {k: v for k, v in pins.items() if k in needed},
    files,
)
for slide in ("s1", "s2"):
    draw.require(
        slide,
        (out / slide / "serial.log").read_text().splitlines().count("options passed"),
        1,
    )
