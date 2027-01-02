# SPDX-License-Identifier: Apache-2.0
"""Strict SDK link plus signed C05 replay using a test-only CGS fixture."""

import runpy
import subprocess as sp
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
start = here.parents[3] / "runtime/start"
driver = runpy.run_path(str(start / "tools/run.py"))
out = Path(sys.argv[2]).resolve()
sp.run(["sh", here / "build.sh", sys.argv[1], out], check=True)
guest = out / "guest"
guest.mkdir()
for unit in ("fixtures", "guest", "harness"):
    sp.run(["sh", start / unit / "build.sh", guest], check=True)
sp.run(["cargo", "build", "--locked", "--bin", "tstart"], cwd=start, check=True)


def run(*args):
    sp.run(args, cwd=guest, check=True)


for src in ("fixture.c", "client.c"):
    run("clang", "--target=arm64-apple-macos14", "-ffreestanding",
        "-fno-stack-protector", "-O2", "-Wall", "-Wextra", "-Werror", "-c", here / src)

ld = ("ld64.lld -arch arm64 -platform_version macos 14 14 -Z -undefined error "
      "-adhoc_codesign -no_uuid -fixup_chains -no_function_starts -no_data_in_code_info").split()
system = "libSystem.B.dylib"
lib = "libc05fix.dylib"
for name, obj, key in [(system, "libsystem.o", "LIBSYS"), (lib, "fixture.o", "FIX")]:
    run(*ld, "-dylib", "-install_name", driver[key], "-compatibility_version", "1",
        "-current_version", "1", obj, "-o", name)
run(*ld, "-pagezero_size", "0x4000", "client.o", out / "probe.o", out / "provider.o",
    system, lib, "-o", "client")
files = {name: str(guest / name) for name in [system, lib, "dyld"]}
files.update(c05prog=str(guest / "client"), tstart=str(start / "target/debug/tstart"))
for label, slides in driver["SLIDES"].items():
    dest = str(guest / label)
    rc, result, err = driver["tstart"](
        dest, files, slides, extra=["--aliases", "--verify-signatures"]
    )
    if rc:
        raise RuntimeError((result, err))
    serial = driver["qemu"](dest, str(guest / "kernel.elf"), 15)
    (guest / (label + ".log")).write_text(serial)
    if serial.count("drag passed") != 1 or "C05 K EXIT status=37 via=libSystem" not in serial:
        raise RuntimeError(serial)
    print(label, "PASS drag lifecycle, exit 37")
