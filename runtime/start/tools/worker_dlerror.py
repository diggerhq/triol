"""Verify per-thread dyld error consumption through a signed guest provider."""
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
files = {"tstart": str(root / "target/debug/tstart"), "dyld": str(build / "dyld-lookup")}
provider = "/usr/lib/system/libdyld.dylib"
cc = ["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
      "-fno-stack-protector", "-c", root / "fixtures/worker_dlerror.c"]
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-fixup_chains"]
with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    obj, lib, client = out / "test.o", out / "libdyld.dylib", out / "client"
    subprocess.run(cc + ["-DPROVIDER", "-o", obj], check=True)
    subprocess.run(ld + ["-dylib", "-install_name", provider, "-o", lib, obj], check=True)
    subprocess.run(cc + ["-o", obj], check=True)
    subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", client, obj, system, lib], check=True)
    subprocess.run(["sh", root / "harness/build.sh", out], check=True,
                   env=dict(os.environ, C05_WORKER="1"))
    for label, slides in run["SLIDES"].items():
        dest = out / label
        rc, result, err = run["tstart"](str(dest), files, slides,
            images=[(run["MAIN"], str(client)), (run["LIBSYS"], str(system)), (provider, str(lib))],
            extra=["--aliases", "--verify-signatures", "--slide", f"{provider}={slides['fix']:#x}"])
        if rc:
            raise RuntimeError((result, err))
        serial = run["qemu"](str(dest), str(out / "kernel.elf"), 10)
        if "C05 K EXIT status=37 via=libSystem" not in serial:
            raise RuntimeError((label, serial[-1000:]))
        print("PASS signed worker dlerror", label)
        # Reboot the same signed images without installing initial TSD.
        # Change only descriptor word 6, leaving the handoff and guest intact.
        descriptor = dest / "launch.bin"
        data = bytearray(descriptor.read_bytes())
        if data[48] != 6:
            raise RuntimeError("unexpected verified launch flags")
        data[48] &= ~4
        descriptor.write_bytes(data)
        serial = run["qemu"](str(dest), str(out / "kernel.elf"), 10)
        if "C05 K EXIT status=38 via=libSystem" not in serial:
            raise RuntimeError((label, serial[-1000:]))
        print("PASS startup dlerror without TSD", label)
