#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Run after fonts.py in a private CPU guest tree.
set -euo pipefail
here=$(dirname "$(realpath "$0")")
out=$(realpath "$2")
host=$(realpath "$3")
cd "$1/runtime/start"
mkdir -p "$out"
C05_CPU_FRAMES=1 C05_WORKER=1 C05_DISPLAY=1 C05_DISPLAY_INPUT=1 C05_SAMPLE_FILES=1 \
    sh harness/build.sh "$out"
sh guest/build.sh "$out"
sh fixtures/build.sh "$out"
clang --target=arm64-apple-macos14 -ffreestanding -fno-builtin -fno-stack-protector -O2 \
    -I fixtures -c "$here/font_probe.c" -o "$out/font_probe.o"
clang --target=arm64-apple-macos14 -ffreestanding -fno-builtin -fno-stack-protector -O2 -c fixtures/xrgb.c -o "$out/xrgb.o"
python3 -IB - "$out" "$host" <<'PY'
from pathlib import Path
import runpy
import subprocess
import sys

out = Path(sys.argv[1])
cpu = runpy.run_path("tools/cpu_guest.py")
run = cpu["RUN"]
ld, classic = cpu["LD"], cpu["CLASSIC"]
version = ["-compatibility_version", "1", "-current_version", "1"]
system, fix, main = [out / name for name in ("libSystem.B.dylib", "libc05fix.dylib", "c05prog")]
subprocess.run(ld + ["-fixup_chains", "-dylib", "-install_name", run["LIBSYS"], *version,
                     "-o", system, out / "libsystem.o"], check=True)
subprocess.run(classic + ["-dylib", "-install_name", run["FIX"], *version,
                          "-o", fix, out / "fix.o", system], check=True)
subprocess.run(classic + ["-pagezero_size", "0x4000", "-o", main, out / "prog_s.o",
                          out / "font_probe.o", out / "xrgb.o", system, fix], check=True)
files = {p.name: str(p) for p in (system, fix, main, out / "dyld")}
files["tstart"] = sys.argv[2]
for label, slides in run["SLIDES"].items():
    dest = out / label
    rc, info, err = run["tstart"](str(dest), files, slides, extra=cpu["FLAGS"] + ["--cpu-frames"])
    if rc or not info.get("k08_main_slots"):
        raise RuntimeError((info, err))
    serial = run["qemu"](dest, str(out / "kernel.elf"), 45, cpu_frames=True)
    (dest / "serial.log").write_text(serial)
    # Scale 2, clipped at the output edge from (64,48), BGRA framebuffer.
    if ("C05 DISPLAY mapped=1 hash=4b2ffcd7debef865" not in serial or
            "C05 K EXIT status=37 via=libSystem" not in serial or "el1_traps=0 done" not in serial):
        raise RuntimeError(serial[-500:])
    print("PASS", label, "four fonts, XRGB readback, 248 spare blocks, ENOSPC, EFBIG and scanout")
PY
