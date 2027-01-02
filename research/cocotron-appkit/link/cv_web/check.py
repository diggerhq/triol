# SPDX-License-Identifier: Apache-2.0
"""Strict CoreVideo display link and signed standalone client."""

import subprocess as sp
import sys
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.cf_overlay.boot import draw, replay
from link.corevideo import API, CV
from link.graphics import CG
from link.strict import CF, OBJC, SYSTEM

runtime, layout, sdk, darling, tstart, kernel, out = (
    Path(x).resolve() for x in sys.argv[1:]
)
pins, files = draw.inputs(SimpleNamespace(runtime=runtime, layout=layout))
headers = darling / "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
fw = darling / "src/frameworks"
src = fw / "CoreVideo/src"
out.mkdir()
base = [
    "ld64.lld",
    "-arch",
    "arm64",
    "-platform_version",
    "macos",
    "14",
    "27",
    "-Z",
    "-syslibroot",
    sdk,
    "-ignore_auto_link",
    "-fixup_chains",
    "-no_uuid",
    "-adhoc_codesign",
    "-undefined",
    "error",
    "--error-limit=0",
]
cc = [
    "clang",
    "-target",
    "arm64-apple-macos14.0",
    "-isysroot",
    headers,
    "-O2",
    "-fPIC",
    "-DDARLING",
    "-I",
    fw / "CoreVideo/include",
    "-I",
    fw / "OpenGLES/include",
    "-iframework",
    headers / "System/Library/Frameworks/CoreServices.framework/Frameworks",
]
units = []
for row in (HERE / "units.sha256").read_text().splitlines():
    sha, name = row.split()
    draw.require(name, draw.digest(src / name), sha)
    obj = out / (name + ".o")
    flags = (
        ["-std=c++17", "-fno-exceptions", "-fno-rtti", "-fblocks"]
        if name.endswith(".mm")
        else []
    )
    sp.run([*cc, *flags, "-c", src / name, "-o", obj], check=True)
    if flags:
        worker = obj
    else:
        units.append(obj)
extra = set((HERE / "extra.txt").read_text().splitlines())
stock = set((HERE / "base.txt").read_text().splitlines())
draw.require("WebCore demand", len(extra), 6)
draw.require("combined API", len(stock | API | extra), 45)
surface = "/System/Library/Frameworks/IOSurface.framework/Versions/A/IOSurface"
for label, added in [("baseline", set()), ("expanded", API | extra)]:
    api = out / (label + ".api")
    api.write_text("".join(n + "\n" for n in sorted(stock | added)))
    dst = out / ("CoreVideo." + label)
    deps = [sdk / n[1:] for n in [SYSTEM, CF, CG, surface]]
    if added:
        deps.append(sdk / OBJC[1:])
    sp.run(
        [
            *base,
            "-dylib",
            "-install_name",
            CV,
            "-compatibility_version",
            "1.2",
            "-current_version",
            "1.5",
            "-dead_strip",
            "-exported_symbols_list",
            api,
            *sorted(units),
            *([worker] if added else []),
            *deps,
            "-o",
            dst,
        ],
        check=True,
    )
    draw.require(label, exports(dst), stock | added)
    if not added:
        draw.require(
            "stock digest",
            draw.digest(dst),
            "21ae9b4fcfa721adfb4c9cbff800cf6a094b271aec78cc9735c38864eca4f563",
        )
        previous = set(draw.probe.chained(dst.read_bytes()))
    else:
        draw.require(
            "lost imports", previous - set(draw.probe.chained(dst.read_bytes())), set()
        )
        files[CV] = str(dst)
        pins[CV] = {"s1": "0x118000000", "s2": "0x73b400000"}
obj = out / "client.o"
sp.run([*cc, "-fblocks", "-c", HERE / "client.c", "-o", obj], check=True)
client = out / "client"
for label in ("baseline", "expanded"):
    cmd = [
        *base,
        "-pagezero_size",
        "0x4000",
        obj,
        out / ("CoreVideo." + label),
        files[CG],
        files[SYSTEM],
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
todo = [draw.DYLD, CV, CG]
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
    "/bin/ticks",
    client,
    {k: v for k, v in pins.items() if k in needed},
    files,
)
for slide in ("s1", "s2"):
    draw.require(
        slide,
        (out / slide / "serial.log").read_text().splitlines().count("stopped"),
        1,
    )
