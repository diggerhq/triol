# SPDX-License-Identifier: Apache-2.0
"""Opt-in expansion of strict LaunchServices and UT export filters."""

import subprocess as sp
import sys
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.cf_overlay.boot import draw, replay
from link.strict import CF, FD, OBJC, SYSTEM
from link.uttype import LS, UT

runtime, layout, sdk, units, out = (Path(x).resolve() for x in sys.argv[1:6])
pins, files = draw.inputs(SimpleNamespace(runtime=runtime, layout=layout))
extra = set((HERE / "extra.txt").read_text().splitlines())
for row in (HERE / "units.sha256").read_text().splitlines():
    sha, relative = row.split()
    draw.require(relative, draw.digest(units / relative), sha)
draw.require("added names", len(extra), 19)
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


def link(key, version, objects, deps, add):
    name = Path(key).name
    original = Path(files[key])
    old = exports(original)
    draw.require(name + " old overlap", old & add, set())
    api = out / (name + ".api")
    for label, want in [("baseline", old), ("expanded", old | add)]:
        api.write_text("".join(n + "\n" for n in sorted(want)))
        dst = out / (name + "." + label)
        sp.run(
            [
                *base,
                "-dylib",
                "-compatibility_version",
                "1",
                "-current_version",
                version,
                "-install_name",
                key,
                *objects,
                "-dead_strip",
                "-exported_symbols_list",
                api,
                *deps,
                "-o",
                dst,
            ],
            check=True,
        )
        draw.require(name + " exports", exports(dst), want)
        if label == "baseline":
            draw.require(name + " baseline", draw.digest(dst), draw.digest(original))
        else:
            draw.require(
                name + " bindings",
                set(draw.probe.chained(dst.read_bytes())),
                set(draw.probe.chained(original.read_bytes())),
            )
            files[key] = str(dst)
        print(name, label, len(want), draw.digest(dst))


ls_objects = [
    units / "ls" / (f + ".o")
    for f in [
        "IconsCore.c",
        "constants.c",
        "LSInfo.m",
        "UTType.m",
        "LaunchServices.c",
        "LSOpen.m",
        "LSClassic.c",
        "LaunchServices.cpp",
        "LSRunning.m",
        "LSAccessibility.c",
        "LSDMach.c",
    ]
]


def provider(name):
    (path,) = [p for p in pins if p.endswith("/" + name)]
    return files[path]


link(
    LS,
    "1239.200.12",
    ls_objects,
    [
        provider("CarbonCore"),
        provider("FMDB"),
        *common,
        sdk / "usr/lib/libc++.1.dylib",
        sdk / "usr/lib/libicucore.A.dylib",
        provider("AE"),
    ],
    {n for n in extra if n.startswith("_k")},
)
link(
    UT,
    "709",
    [units / "ut/UTType.m.o", units / "ut/tags.m.o"],
    [files[LS], *common],
    {n for n in extra if n.startswith("_UT")},
)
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
        out / ("UniformTypeIdentifiers." + label),
        out / ("LaunchServices." + label),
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
todo = [draw.DYLD, UT, LS]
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
    "/bin/types",
    client,
    {k: v for k, v in pins.items() if k in needed},
    files,
)
for slide in ("s1", "s2"):
    draw.require(
        slide,
        (out / slide / "serial.log").read_text().splitlines().count("types passed"),
        1,
    )
