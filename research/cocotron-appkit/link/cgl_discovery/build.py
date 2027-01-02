# SPDX-License-Identifier: Apache-2.0
"""Build two signed C05 probes against an existing SDK. No framework rebuilds."""

import subprocess as sp
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[1]))
from link.check import AK, digest, probe
from link.first_window import compile_probe
from link.onyx import CG
from link.strict import CF, FD, OBJC, SYSTEM

src, sdk, out = (Path(arg).resolve() for arg in sys.argv[1:])
out.mkdir()
cg = sdk / CG.lstrip("/")
if digest(cg) != "48ddc4b443623091e2ddd6abe971d70d11b0d831f688ba1542f9b4948e94c033":
    sys.exit("unexpected CoreGraphics image")
for name in ("cg", "screen"):
    obj = out / (name + ".o")
    work = out / (name + "-build")
    compile_probe(src, work, here / "display.m", obj, screen=name == "screen")
    deps = [AK, FD, CF] if name == "screen" else []
    exe = out / name
    sp.run(
        [
            "ld64.lld",
            "-arch",
            "arm64",
            "-platform_version",
            "macos",
            "11",
            "11",
            "-pagezero_size",
            "0x4000",
            "-fixup_chains",
            "-no_uuid",
            "-adhoc_codesign",
            "-Z",
            "-syslibroot",
            sdk,
            "-ignore_auto_link",
            "-undefined",
            "error",
            obj,
            *(sdk / key.lstrip("/") for key in [CG, *deps, OBJC, SYSTEM]),
            "-o",
            exe,
        ],
        check=True,
    )
    data = exe.read_bytes()
    loads = [d["name"] for d in probe.macho.read(data)["dylibs"]]
    if any("OpenGL.framework" in n for n in loads):
        sys.exit("unexpected hard OpenGL load")
    bindings = {
        symbol: loads[ordinal - 1]
        for symbol, ordinal, weak in probe.chained(data)
        if not weak and 0 < ordinal <= len(loads)
    }
    for sym in (
        "CGGetActiveDisplayList",
        "CGGetOnlineDisplayList",
        "CGMainDisplayID",
        "CGDisplayIDToOpenGLDisplayMask",
        "CGOpenGLDisplayMaskToDisplayID",
    ):
        if bindings.get("_" + sym) != CG:
            sys.exit(f"incorrect provider for {sym}")
    if name == "screen" and bindings.get("_OBJC_CLASS_$_NSScreen") != AK:
        sys.exit("incorrect NSScreen provider")
    print(name, digest(exe), loads)
