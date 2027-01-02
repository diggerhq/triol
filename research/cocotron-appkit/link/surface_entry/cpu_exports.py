# SPDX-License-Identifier: Apache-2.0
"""Relink the existing #811 objects without touching its output directory."""

import hashlib
import subprocess as sp
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from link.appkit import exports
from link.check import probe
from link.strict import CF, FD, OBJC, SYSTEM
from link.surface import INSTALL

CPU = {
    "__IOSurfaceGetDMABuf",
    "__IOSurfaceGPUDidWriteMemory",
    "__IOSurfaceGPUDidWrite",
    "__IOSurfaceIsShared",
    "__IOSurfaceSetGPUCallbacks",
}
LD = [
    "ld64.lld",
    "-arch",
    "arm64",
    "-platform_version",
    "macos",
    "11",
    "11",
    "-Z",
    "-ignore_auto_link",
    "-fixup_chains",
    "-no_uuid",
    "-adhoc_codesign",
    "-undefined",
    "error",
    "--error-limit=0",
]


def inputs(base):
    api = (base / "IOSurface.api").read_bytes()
    if (
        hashlib.sha256(api).hexdigest()
        != "13e0f34034696870c9a76a1da3914d48d0a04fb9aa0c0697b6d34b540a65ff20"
    ):
        sys.exit("expected the 48-name #811 API")
    names = set(api.decode().splitlines())
    units = [
        base / (name + ".m.o")
        for name in ("api", "constants", "surface", "identity", "components")
    ]
    for obj in units:
        defined = set(sp.check_output(["llvm-nm", "-gjU", obj], text=True).splitlines())
        if defined & CPU != (CPU if obj.name == "surface.m.o" else set()):
            sys.exit(f"unexpected CPU definitions in {obj}")
    return names, units


def verify(base, out, names):
    # Non-lazy strong references test the actual Mach-O export trie. No
    # implementation or other library can satisfy them in the probe link.
    refs = out / "refs.o"
    source = ".data\n" + "".join(f".quad {name}\n" for name in sorted(CPU))
    sp.run(
        [
            "clang",
            "-target",
            "arm64-apple-macos11",
            "-x",
            "assembler",
            "-c",
            "-",
            "-o",
            refs,
        ],
        input=source,
        text=True,
        check=True,
    )
    previous = None
    for folder, label, delta in [(base, "omit-cpu", set()), (out, "cpu", CPU)]:
        image = folder / "IOSurface"
        data = image.read_bytes()
        info = probe.macho.read(data)
        if info["id"] != INSTALL or exports(image) != names | delta:
            sys.exit(f"{label} install name or export drift")
        if previous is not None and previous != info["dylibs"]:
            sys.exit("dependency drift")
        previous = info["dylibs"]
        client = out / label
        result = sp.run(
            [*LD, "-dylib", refs, image, "-o", client],
            check=False,
            capture_output=True,
            text=True,
        )
        (out / (label + ".log")).write_text(result.stderr)
        errors = [line for line in result.stderr.splitlines() if "error:" in line]
        expected = [
            f"ld64.lld: error: undefined symbol: {name}" for name in CPU - delta
        ]
        if result.returncode != int(not delta) or sorted(errors) != sorted(expected):
            sys.exit(f"{label} unexpected link result: {result.stderr}")
        if delta and sorted(probe.chained(client.read_bytes())) != sorted(
            (s, 1, False) for s in CPU
        ):
            sys.exit("expected exactly five strong IOSurface bindings")
        print(
            label,
            len(names | delta),
            "exports",
            len(data),
            "bytes",
            hashlib.sha256(data).hexdigest(),
        )


def main(base, sdk, out):
    names, units = inputs(base)
    out.mkdir()
    api = out / "IOSurface.api"
    api.write_text("\n".join(sorted(names | CPU)) + "\n")
    deps = [sdk / path.lstrip("/") for path in (FD, CF, OBJC, SYSTEM)]
    sp.run(
        [
            *LD,
            "-syslibroot",
            sdk,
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
            api,
            *deps,
            "-o",
            out / "IOSurface",
        ],
        check=True,
    )
    verify(base, out, names)


if __name__ == "__main__":
    main(*(Path(arg).resolve() for arg in sys.argv[1:]))
