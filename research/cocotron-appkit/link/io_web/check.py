# SPDX-License-Identifier: Apache-2.0
"""Strict native ImageIO provider and signed standalone client."""

import subprocess as sp
import sys
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.cf_overlay.boot import draw, replay
from link.imageio import IO, NAMES
from link.onyx import O2
from link.strict import CF, FD, OBJC, SYSTEM

runtime, layout, sdk, units, out = (Path(x).resolve() for x in sys.argv[1:6])
pins, files = draw.inputs(SimpleNamespace(runtime=runtime, layout=layout))
extra = set((HERE / "extra.txt").read_text().splitlines())
for row in (HERE / "units.sha256").read_text().splitlines():
    sha, relative = row.split()
    draw.require(relative, draw.digest(units / relative), sha)
draw.require("added names", len(extra), 35)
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


old = Path(files[IO])
draw.require("stock exports", exports(old), NAMES)
objects = [
    units / row.split()[1] for row in (HERE / "units.sha256").read_text().splitlines()
]
for label, want in [("baseline", NAMES), ("expanded", NAMES | extra)]:
    api = out / (label + ".api")
    api.write_text("".join(n + "\n" for n in sorted(want)))
    dst = out / ("ImageIO." + label)
    sp.run(
        [
            *base,
            "-dylib",
            "-compatibility_version",
            "1",
            "-current_version",
            "1",
            "-install_name",
            IO,
            "-dead_strip",
            "-exported_symbols_list",
            api,
            *objects,
            files[O2],
            common[2],
            common[0],
            common[1],
            common[3],
            "-o",
            dst,
        ],
        check=True,
    )
    draw.require(label + " exports", exports(dst), want)
    if label == "baseline":
        draw.require("stock provider", draw.digest(dst), draw.digest(old))
    else:
        draw.require(
            "load order",
            draw.probe.macho.read(dst.read_bytes())["dylibs"],
            draw.probe.macho.read(old.read_bytes())["dylibs"],
        )
        binds = set(draw.probe.chained(dst.read_bytes()))
        draw.require(
            "lost imports", set(draw.probe.chained(old.read_bytes())) - binds, set()
        )
        draw.require(
            "host or flat bindings",
            {k for k, o, _ in binds if o < 1 or k == "__elfcalls"},
            set(),
        )
        files[IO] = str(dst)
    print(label, len(want), draw.digest(dst))
cg = "/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics"
headers, tstart, kernel = (Path(x).resolve() for x in sys.argv[6:])
obj = out / "client.o"
sp.run(
    [
        "clang",
        "-target",
        "arm64-apple-macos11",
        "-isysroot",
        headers,
        "-fblocks",
        "-O2",
        "-c",
        HERE / "client.m",
        "-o",
        obj,
    ],
    check=True,
)
client = out / "client"
for label in ("baseline", "expanded"):
    cmd = [
        *base,
        "-pagezero_size",
        "0x4000",
        obj,
        out / ("ImageIO." + label),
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
todo = [draw.DYLD, IO, cg]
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
    "/bin/images",
    client,
    {k: v for k, v in pins.items() if k in needed},
    files,
)
for slide in ("s1", "s2"):
    draw.require(
        slide,
        (out / slide / "serial.log").read_text().splitlines().count("images passed"),
        1,
    )
