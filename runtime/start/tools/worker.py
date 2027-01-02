"""Run one signed thread lifecycle fixture with the worker profile off and on."""
from pathlib import Path
import os
import runpy
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
system = build / "libSystem.B.dylib"
files = {"tstart": str(root / "target/debug/tstart"), "dyld": str(build / "dyld")}
with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    obj, client = out/"worker.o", out/"worker"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-c", root/"fixtures/worker.c", "-o", obj], check=True)
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                    "-no_uuid", "-adhoc_codesign", "-pagezero_size", "0x4000",
                    "-o", client, obj, system], check=True)
    for enabled, status in [("0", 78), ("1", 37)]:
        subprocess.run(["sh", root/"harness/build.sh", out], check=True,
                       env=dict(os.environ, C05_UNIX="1", C05_WORKER=enabled))
        for label, slides in run["SLIDES"].items():
            dest = out/(enabled + label)
            rc, result, err = run["tstart"](str(dest), files, slides,
                images=[(run["MAIN"], str(client)), (run["LIBSYS"], str(system))],
                extra=["--aliases", "--verify-signatures"])
            if rc:
                raise RuntimeError((result, err))
            # The enabled client measures 9.25 seconds of semaphore waits.
            serial = run["qemu"](str(dest), str(out/"kernel.elf"), 20 if enabled == "1" else 10)
            if f"C05 K EXIT status={status} via=libSystem" not in serial:
                raise RuntimeError((label, serial[-1000:]))
            print("PASS signed worker", label, status)
