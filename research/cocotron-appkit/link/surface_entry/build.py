# SPDX-License-Identifier: Apache-2.0
"""Strict link of the opt-in CPU surface, the #787 ID implementation and client."""

import hashlib
import subprocess as sp
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[1]))
from link.appkit import exports
from link.strict import CF, FD, OBJC, SYSTEM
from link.surface import INSTALL, NAMES, measure

darling, sdk, out = (Path(x).resolve() for x in sys.argv[1:])
out.mkdir()
src = darling / "src/frameworks/IOSurface/src"
tree = str(darling.parent)
profile = measure.load("profile.json")
profile["appkit"]["prefix"] = []
flags = [
    "-DDARLING",
    "-I" + str(src.parent / "include"),
    "-I" + str(src),
    f"-ffile-prefix-map={tree}=/src",
] + measure.header_map(tree, str(out), profile)
owner = "_IOSurfaceSetOwnershipIdentity"
identity = "_IOSurfaceGetID"
api = (src / "api.m").read_bytes()
if (
    hashlib.sha256(api).hexdigest()
    != "77b69e7e5c1b1b8032a1ed7db6fafd10e40b56c90b6f4fc60157d3b75ff08e0d"
):
    sys.exit("unexpected Darling api.m")
# The pinned file ends with the unconditional implementation. Exclude it
# from compilation entirely, including the omission build.
(out / "api.m").write_bytes(api[: api.index(b"// Moves the memory accounting")])


def compile_unit(path, *extra):
    obj = out / (path.name + ".o")
    sp.run(
        measure.command(
            tree,
            str(out),
            profile,
            None,
            "clang",
            str(path),
            str(obj),
            flags + list(extra),
        ),
        check=True,
    )
    return obj


units = [
    compile_unit(out / "api.m"),
    compile_unit(src / "constants.m"),
    compile_unit(here.parent / "surface.m", "-DTIROL_SURFACE_ENTRY"),
    compile_unit(here.parent / "web_identity/identity.m"),
    compile_unit(src / "components.m"),
]
definitions = [
    obj
    for obj in units
    if owner in sp.check_output(["llvm-nm", "-gjU", obj], text=True).splitlines()
]
if definitions != [units[2]]:
    sys.exit(f"unexpected ownership definitions: {definitions}")
client = compile_unit(here / "client.m")
# retry783/sf uses the 42 pre-#699 names plus four geometry exports.
expanded = (
    NAMES
    - {
        "__IOSurfaceGPUDidWrite",
        "__IOSurfaceGPUDidWriteMemory",
        "__IOSurfaceGetDMABuf",
        "__IOSurfaceIsShared",
        "__IOSurfaceSetGPUCallbacks",
    }
) | {
    "_IOSurfaceGetPropertyAlignment",
    "_IOSurfaceGetPropertyMaximum",
    "_kIOSurfaceElementHeight",
    "_kIOSurfaceName",
}
baseline = out / "expanded.api"
baseline.write_text("\n".join(sorted(expanded)) + "\n")
if (
    hashlib.sha256(baseline.read_bytes()).hexdigest()
    != "d34b8436d654b826dd54d0579f06b2a1a22f18ba1d169bc1fb1997cac9209bc6"
):
    sys.exit("unexpected expanded API")
ld = [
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
deps = [sdk / key.lstrip("/") for key in (FD, CF, OBJC, SYSTEM)]
for omit in (True, False):
    label = "omit" if omit else "IOSurface"
    names = expanded | {identity} | (set() if omit else {owner})
    symbols = out / (label + ".api")
    symbols.write_text("\n".join(sorted(names)) + "\n")
    dylib = out / label
    sp.run(
        [
            *ld,
            "-dylib",
            "-install_name",
            INSTALL,
            "-compatibility_version",
            "1",
            "-current_version",
            "1",
            *units,
            "-dead_strip",
            "-exported_symbols_list",
            symbols,
            *deps,
            "-o",
            dylib,
        ],
        check=True,
    )
    if exports(dylib) != names:
        sys.exit(f"{label} export drift: {exports(dylib) ^ names}")
    result = sp.run(
        [*ld, "-pagezero_size", "0x4000", client, dylib, *deps, "-o", out / "client"],
        check=False,
        capture_output=True,
        text=True,
    )
    (out / (label + ".log")).write_text(result.stderr)
    missing = [
        line.split("undefined symbol: ")[1]
        for line in result.stderr.splitlines()
        if "undefined symbol: " in line
    ]
    if result.returncode != int(omit) or missing != ([owner] if omit else []):
        sys.exit(result.stderr)
    print(label, len(names), "exports, missing", missing)
