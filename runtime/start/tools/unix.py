"""Check the opt-in Unix stream kernel with the same signed guest on two layouts."""
from pathlib import Path
import os
import runpy
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("c05prog", "libSystem.B.dylib", "libc05fix.dylib", "dyld", "kernel.elf")}
files["tstart"] = str(root / "target/debug/tstart")
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
      "-no_fixup_chains"]

with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    subprocess.run(["sh", root/"harness/build.sh", out], check=True,
                   env=dict(os.environ, C05_UNIX="1"))
    obj = out/"unix.o"
    probe = out/"unix"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-c", root/"fixtures/unix.c", "-o", obj], check=True)
    subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", probe, obj,
                         files["libSystem.B.dylib"]], check=True)
    for label, slides in run["SLIDES"].items():
        dest = out/label
        images = [(run["MAIN"], str(probe)), (run["LIBSYS"], files["libSystem.B.dylib"])]
        rc, result, err = run["tstart"](str(dest), files, slides, images=images,
                                       extra=["--aliases", "--verify-signatures"])
        if rc:
            raise RuntimeError((result, err))
        for kernel, expected in [(files["kernel.elf"], 78), (out/"kernel.elf", 37)]:
            serial = run["qemu"](str(dest), str(kernel), 10)
            if f"C05 K EXIT status={expected} via=libSystem" not in serial:
                raise RuntimeError((label, serial[-1000:]))
            print("PASS signed Unix stream", label, expected)
