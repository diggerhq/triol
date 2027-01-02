"""Run a signed Swift caller with and without the AppIntents image."""
from pathlib import Path
import runpy
import subprocess
import sys

start = Path(__file__).resolve().parents[4] / "runtime/start"
c05 = runpy.run_path(str(start / "tools/run.py"))
out = Path(sys.argv[1]).resolve()
provider = "/System/Library/Frameworks/AppIntents.framework/Versions/A/AppIntents"
files = {"tstart": str(start / "target/debug/tstart"), "dyld": str(out / "dyld")}
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
                "-fixup_chains"]
subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", "app", "main.o",
                "Client.o", "libSystem.B.dylib", "AppIntents"], cwd=out, check=True)
images = [(c05["MAIN"], str(out / "app")), (c05["LIBSYS"], str(out / "libSystem.B.dylib"))]
for label, slides in c05["SLIDES"].items():
    extra = ["--aliases", "--verify-signatures", "--slide", f"{provider}={slides['fix']:#x}"]
    rc, result, err = c05["tstart"](str(out / ("missing" + label)), files, slides,
                                   extra=extra, images=images)
    if rc != 1 or result.get("reason") != "missing_dylib" or provider not in str(result):
        sys.exit((result, err))
    dest = str(out / ("present" + label))
    rc, result, err = c05["tstart"](dest, files, slides, extra=extra,
                                   images=images + [(provider, str(out / "AppIntents"))])
    if rc:
        sys.exit((result, err))
    serial = c05["qemu"](dest, str(out / "kernel.elf"), 10)
    if "C05 K EXIT status=37 via=libSystem" not in serial or "T0 UNSUPPORTED" in serial:
        sys.exit(serial[-800:])
    print(f"PASS AppIntents {label} missing provider refused, default false")

core = "/usr/lib/swift/libswiftCore.dylib"
subprocess.run(ld + ["-dylib", "-install_name", core, "-o", "test-core", "retain.o"],
               cwd=out, check=True)
subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", "project", "projection.o",
                     "libSystem.B.dylib", "core/AppIntents"], cwd=out, check=True)
images = [(c05["MAIN"], str(out / "project")), (c05["LIBSYS"], str(out / "libSystem.B.dylib")),
          (provider, str(out / "core/AppIntents"))]
for label, slides in c05["SLIDES"].items():
    extra = ["--aliases", "--verify-signatures", "--slide", f"{provider}={slides['fix']:#x}",
             "--slide", f"{core}={slides['fix'] + 0x1000000:#x}"]
    rc, result, err = c05["tstart"](str(out / ("absent" + label)), files, slides,
                                   extra=extra, images=images)
    if rc != 1 or result.get("reason") != "missing_dylib" or core not in str(result):
        sys.exit((result, err))
    dest = str(out / ("projected" + label))
    rc, result, err = c05["tstart"](dest, files, slides, extra=extra,
                                   images=images + [(core, str(out / "test-core"))])
    if rc:
        sys.exit((result, err))
    serial = c05["qemu"](dest, str(out / "kernel.elf"), 10)
    if "C05 K EXIT status=37 via=libSystem" not in serial or "T0 UNSUPPORTED" in serial:
        sys.exit(serial[-800:])
    print(f"PASS AppIntents {label} missing Swift core refused, projection retained once")

subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", "identify", "identity.o",
                     "libSystem.B.dylib", "identity/AppIntents"], cwd=out, check=True)
images = [(c05["MAIN"], str(out / "identify")), (c05["LIBSYS"], str(out / "libSystem.B.dylib"))]
for label, slides in c05["SLIDES"].items():
    extra = ["--aliases", "--verify-signatures", "--slide", f"{provider}={slides['fix']:#x}"]
    for variant in ["AppIntents", "identity/AppIntents"]:
        dest = str(out / (("old" if variant == "AppIntents" else "new") + label))
        rc, result, err = c05["tstart"](dest, files, slides, extra=extra,
                                       images=images + [(provider, str(out / variant))])
        if variant == "AppIntents":
            if (rc != 1 or result.get("reason") != "unresolved_symbol"
                    or "PersistentlyIdentifiable" not in result.get("detail", "")):
                sys.exit((result, err))
            continue
        if rc:
            sys.exit((result, err))
        serial = c05["qemu"](dest, str(out / "kernel.elf"), 10)
        if "C05 K EXIT status=37 via=libSystem" not in serial or "T0 UNSUPPORTED" in serial:
            sys.exit(serial[-800:])
        print(f"PASS AppIntents {label} missing identity refused, descriptor and dispatch verified")
