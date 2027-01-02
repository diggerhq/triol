# SPDX-License-Identifier: Apache-2.0
"""Strict links and signed replay for process-local IDs and region defaults."""

import subprocess as sp
import sys
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.cf_overlay.boot import draw, replay
from link.strict import CF, FD, OBJC, SYSTEM
from link.surface import INSTALL, measure

if len(sys.argv) not in (8, 9):
    sys.exit("check.py runtime layout sdk darling tstart kernel out [surface]")

runtime, layout, sdk, darling, tstart, kernel, out = (
    Path(x).resolve() for x in sys.argv[1:8]
)
pins, files = draw.inputs(SimpleNamespace(runtime=runtime, layout=layout))
fw = darling / "src/frameworks"
src = fw / "IOSurface/src"
out.mkdir()
base = [
    "ld64.lld",
    "-arch",
    "arm64",
    "-platform_version",
    "macos",
    "11",
    "11",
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
tree = str(darling.parent)
profile = measure.load("profile.json")
profile["appkit"]["prefix"] = []
flags = [
    "-DDARLING",
    "-I" + str(fw / "CoreServices/include"),
    "-I" + str(src.parent / "include"),
    f"-ffile-prefix-map={tree}=/src",
] + measure.header_map(tree, str(out), profile)


def compile(path):
    obj = out / (path.name + ".o")
    sp.run(
        measure.command(
            tree, str(out), profile, None, "clang", str(path), str(obj), flags
        ),
        check=True,
    )
    return obj


if len(sys.argv) == 9:
    surface = Path(sys.argv[8]).resolve()
    draw.require(
        "surface",
        draw.digest(surface),
        "8c048faf52eb238b2445073e156a658887c8dbf1f84fc12697d5bc618d2b7e6c",
    )
    files[INSTALL] = str(surface)
needed = set()
todo = [draw.DYLD, INSTALL, FD, CF, OBJC, SYSTEM]
while todo:
    key = todo.pop()
    if key in needed:
        continue
    needed.add(key)
    todo.extend(
        d["name"]
        for d in draw.probe.macho.read(Path(files[key]).read_bytes())["dylibs"]
    )
selected = {k: v for k, v in pins.items() if k in needed}
providers = {}
for unit, symbol, slot in [
    ("identity.m", "_IOSurfaceGetID", 0),
    ("encoding.c", "_TECGetWebTextEncodings", 1),
]:
    lib = out / (unit.split(".")[0] + ".dylib")
    name = "/usr/lib/" + lib.name
    deps = [files[FD], files[OBJC]] if unit == "identity.m" else []
    sp.run(
        [
            *base,
            "-dylib",
            "-install_name",
            name,
            "-exported_symbol",
            symbol,
            compile(HERE / unit),
            *deps,
            files[SYSTEM],
            "-o",
            lib,
        ],
        check=True,
    )
    draw.require(unit, exports(lib), {symbol})
    providers[symbol] = lib
    files[name] = str(lib)
    selected[name] = {
        "s1": hex(0x180000000 + slot * 0x1000000),
        "s2": hex(0x780000000 + slot * 0x1000000),
    }

client = out / "client"
obj = compile(HERE / "client.m")
for omit in [*providers, None]:
    result = sp.run(
        [
            *base,
            "-pagezero_size",
            "0x4000",
            obj,
            *[v for k, v in providers.items() if k != omit],
            files[INSTALL],
            files[FD],
            files[CF],
            files[OBJC],
            files[SYSTEM],
            "-o",
            client,
        ],
        check=False,
        capture_output=True,
        text=True,
    )
    (out / f"link-{omit}.log").write_text(result.stderr)
    draw.require("link", result.returncode, int(bool(omit)))
    draw.require(
        "undefined",
        [
            line.split("undefined symbol: ")[1]
            for line in result.stderr.splitlines()
            if "undefined symbol: " in line
        ],
        [omit] if omit else [],
    )
for serial in replay(tstart, kernel, out, "/bin/identity", client, selected, files):
    draw.require("marker", serial.splitlines().count("identity+tec"), 1)
