"""Signed checks for opt-in nonblocking serial input in the display kernel."""
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("libSystem.B.dylib", "dyld")}
files["tstart"] = str(root / "target/debug/tstart")

with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    obj, probe = out / "client.o", out / "client"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-c", root / "fixtures/display_input.c", "-o", obj],
                   check=True)
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                    "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
                    "-no_fixup_chains", "-pagezero_size", "0x4000", "-o", probe, obj,
                    files["libSystem.B.dylib"]], check=True)
    for enabled in ("0", "1"):
        subprocess.run(["sh", root / "harness/build.sh", out], check=True,
                       env=dict(os.environ, C05_DISPLAY="1", C05_DISPLAY_INPUT=enabled))
        for label, slides in run["SLIDES"].items():
            dest = str(out / (enabled + label))
            images = [(run["MAIN"], str(probe)), (run["LIBSYS"], files["libSystem.B.dylib"])]
            rc, result, err = run["tstart"](dest, files, slides, images=images,
                                           extra=["--aliases", "--verify-signatures"])
            if rc:
                raise RuntimeError((result, err))
            cases = [(b"qZ", 42)] if enabled == "0" else [(b"qZ", 37), (b"", 44), (b"xZ", 45)]
            for data, status in cases:
                serial = run["qemu"](dest, str(out / "kernel.elf"), 10, serial_input=data)
                if f"C05 K EXIT status={status} via=libSystem" not in serial:
                    raise RuntimeError((label, enabled, data, serial[-800:]))
                print("PASS signed display input", label, enabled, data, status)
