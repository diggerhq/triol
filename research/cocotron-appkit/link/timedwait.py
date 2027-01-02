"""Replay one signed caller against all four L04 timing variants with a timed C05 kernel."""
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

here = Path(__file__).resolve().parent
start, libs, kernel = map(lambda x: Path(x).resolve(), sys.argv[1:])
run = runpy.run_path(str(start / "tools/run.py"))
build = start / "target/c05-run/build"
system = build / "libSystem.B.dylib"
files = {"dyld": str(build / "dyld"), "tstart": str(start / "target/debug/tstart")}
provider = "/usr/lib/system/libsystem_kernel.dylib"
with tempfile.TemporaryDirectory() as scratch:
    out = Path(scratch)
    obj, client = out / "test.o", out / "client"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-ffreestanding", "-O2",
                    "-fno-stack-protector", "-c", here / "timedwait.c", "-o", obj], check=True)
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                    "-no_uuid", "-adhoc_codesign", "-pagezero_size", "0x4000", "-o", client,
                    obj, system, libs / "timed.dylib"], check=True)
    for name, status in [("reply", 11), ("sleep", 11), ("timed", 37), ("combined", 37)]:
        for label, slides in run["SLIDES"].items():
            dest = str(out / (name + label))
            images = [(run["MAIN"], str(client)), (run["LIBSYS"], str(system)),
                      (provider, str(libs / (name + ".dylib")))]
            rc, report, err = run["tstart"](dest, files, slides, images=images,
                extra=["--aliases", "--verify-signatures",
                       "--slide", f"{provider}={slides['fix'] + 0x4000000:#x}"])
            if rc:
                raise RuntimeError((report, err))
            serial = run["qemu"](dest, str(kernel), 10)
            if f"C05 K EXIT status={status} via=libSystem " not in serial:
                raise RuntimeError((name, label, serial[-500:]))
            print("PASS", name, label, status)
