# SPDX-License-Identifier: Apache-2.0
"""Reuse the signed #808 --l04 build without changing it."""

import runpy
import subprocess as sp
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
server, build, out = (Path(x).resolve() for x in sys.argv[1:])
driver = runpy.run_path(str(server / "runtime/start/tools/run.py"))
out.mkdir()
sp.run(
    [
        "clang",
        "--target=arm64-apple-macos14",
        "-O2",
        "-ffreestanding",
        "-fno-stack-protector",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-c",
        here / "probe.c",
        "-o",
        out / "probe.o",
    ],
    check=True,
)
sp.run(
    [
        "ld64.lld",
        "-arch",
        "arm64",
        "-platform_version",
        "macos",
        "14",
        "14",
        "-Z",
        "-undefined",
        "error",
        "-adhoc_codesign",
        "-no_uuid",
        "-dead_strip",
        "-fixup_chains",
        "-pagezero_size",
        "0x4000",
        out / "probe.o",
        *(
            build / unit
            for unit in (
                "mig.o",
                "mach.o",
                "mach_msg.o",
                "errno.o",
                "libSystem.B.dylib",
            )
        ),
        "-o",
        out / "probe",
    ],
    check=True,
)
files = {n: str(build / n) for n in ("dyld", "libSystem.B.dylib", "libc05fix.dylib")}
files.update(
    c05prog=str(out / "probe"), tstart=str(server / "runtime/start/target/debug/tstart")
)
for label, slides in driver["SLIDES"].items():
    dest = str(out / label)
    rc, log, err = driver["tstart"](
        dest, files, slides, extra=["--aliases", "--verify-signatures"]
    )
    if rc:
        raise RuntimeError((log, err))
    for name, kernel, code in [("stock", build / "stock", 46), ("entry", build, 37)]:
        text = driver["qemu"](dest, str(kernel / "kernel.elf"), 20)
        (out / f"{label}-{name}.log").write_text(text)
        if f"C05 K EXIT status={code} via=libSystem" not in text or text.count(
            "pixels passed"
        ) != int(code == 37):
            raise RuntimeError(text)
        print(label, name, text.splitlines()[-1])
