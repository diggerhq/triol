# SPDX-License-Identifier: Apache-2.0
"""Strict links and C05 signed replay in a new output directory."""

import runpy
import subprocess as sp
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
start = here.parents[3] / "runtime/start"
driver = runpy.run_path(str(start / "tools/run.py"))
out = Path(sys.argv[1]).resolve()
out.mkdir()
for unit in ("fixtures", "guest", "harness"):
    sp.run(["sh", start / unit / "build.sh", out], check=True)
sp.run(["cargo", "build", "--locked", "--bin", "tstart"], cwd=start, check=True)
for name in ("provider", "client"):
    sp.run(
        [
            "clang",
            "--target=arm64-apple-macos14",
            "-ffreestanding",
            "-fblocks",
            "-fno-stack-protector",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-command-line-argument",
            "-c",
            here / (name + ".c"),
            "-o",
            name + ".o",
        ],
        cwd=out,
        check=True,
    )
ld = [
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
    "--error-limit=0",
    "-adhoc_codesign",
    "-no_uuid",
    "-fixup_chains",
    "-no_function_starts",
    "-no_data_in_code_info",
]
system = "libSystem.B.dylib"
lib = "libc05fix.dylib"
for name, obj, key in [(system, "libsystem.o", "LIBSYS"), (lib, "provider.o", "FIX")]:
    sp.run(
        ld
        + [
            "-dylib",
            "-install_name",
            driver[key],
            "-compatibility_version",
            "1",
            "-current_version",
            "1",
            obj,
            "-o",
            name,
        ],
        cwd=out,
        check=True,
    )
client = ld + ["-pagezero_size", "0x4000", "client.o", system, "-o", "client"]
negative = sp.run(client, check=False, cwd=out, text=True, capture_output=True)
(out / "omitted.log").write_text(negative.stderr)
missing = sorted(
    line.split("undefined symbol: ")[1]
    for line in negative.stderr.splitlines()
    if "undefined symbol: " in line
)
exports = sorted(
    sp.check_output(["llvm-nm", "-gjU", lib], cwd=out, text=True).splitlines()
)
expected = (here / "exports.txt").read_text().splitlines()
if not negative.returncode or missing != expected or exports != expected:
    raise RuntimeError((negative.stderr, exports))
sp.run(client + [lib], cwd=out, check=True)
files = {name: str(out / name) for name in [system, lib, "dyld"]}
files.update(c05prog=str(out / "client"), tstart=str(start / "target/debug/tstart"))
for label, slides in driver["SLIDES"].items():
    dest = str(out / label)
    rc, result, err = driver["tstart"](
        dest, files, slides, extra=["--aliases", "--verify-signatures"]
    )
    if rc:
        raise RuntimeError((result, err))
    serial = driver["qemu"](dest, str(out / "kernel.elf"), 15)
    (out / (label + ".log")).write_text(serial)
    if (
        serial.count("audio AX passed") != 1
        or "C05 K EXIT status=37 via=libSystem" not in serial
    ):
        raise RuntimeError(serial)
    print(label, "PASS", len(exports), "exports, exit 37")
