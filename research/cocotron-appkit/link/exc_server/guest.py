"""Signed Mach-O exception dispatch via C05's fixed launch closure."""
from pathlib import Path
import runpy
import subprocess as sp
import sys
import tempfile

here = Path(__file__).resolve().parent
start = here.parents[3] / "runtime/start"
run = runpy.run_path(str(start / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {"tstart": str(start / "target/debug/tstart"), "dyld": str(build / "dyld-lookup")}
provider = "/usr/lib/system/libdyld.dylib"
cc = ["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
      "-fno-stack-protector", "-c"]
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-fixup_chains", "-undefined", "error"]

with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    system, lib, client = out / "libSystem.B.dylib", out / "libdyld.dylib", out / "main"
    sp.run(ld + ["-dylib", "-install_name", run["LIBSYS"], "-o", system,
                 build / "libsystem.o"], check=True)
    sp.run(cc + [here / "exc_server.c", "-o", out / "exc.o"], check=True)
    sp.run(cc + ["-DPROVIDER", here / "guest.c", "-o", out / "provider.o"], check=True)
    sp.run(ld + ["-dylib", "-install_name", provider, "-o", lib,
                 out / "exc.o", out / "provider.o", system], check=True)
    for mode, expected in [("present", 37), ("missing", 86)]:
        flags = ["-DOMIT"] if mode == "missing" else []
        sp.run(cc + flags + [here / "guest.c", "-o", out / "main.o"], check=True)
        sp.run(ld + ["-pagezero_size", "0x4000", "-export_dynamic", "-o", client,
                     out / "main.o", system, lib], check=True)
        for label, slides in run["SLIDES"].items():
            dest = out / (mode + label)
            rc, result, err = run["tstart"](str(dest), files, slides,
                images=[(run["MAIN"], str(client)), (run["LIBSYS"], str(system)),
                        (provider, str(lib))],
                extra=["--aliases", "--verify-signatures", "--slide", f"{provider}={slides['fix']:#x}"])
            if rc:
                raise RuntimeError((result, err))
            serial = run["qemu"](str(dest), str(build / "kernel.elf"), 10)
            if f"C05 K EXIT status={expected} via=libSystem" not in serial or "el1_traps=0" not in serial:
                raise RuntimeError((mode, label, serial[-500:]))
            print("PASS signed exc_server", mode, label, expected)
