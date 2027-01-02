"""Build and check the three AX imports, then exercise trust.o in signed EL0."""
from pathlib import Path
import csv
import runpy
import subprocess
import sys
import tempfile

here = Path(__file__).resolve().parent
root = here.parents[2]
start = root / "runtime/start"
run = runpy.run_path(str(start / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("libSystem.B.dylib", "dyld", "kernel.elf")}
files["tstart"] = str(build.parents[1] / "debug/tstart")
install = "/System/Library/Frameworks/ApplicationServices.framework/Versions/A/ApplicationServices"
with (root / "research/v2-demand/matrix.tsv").open() as f:
    wanted = {r["symbol"] for r in csv.DictReader(f, delimiter="\t")
              if r["lib"] == install and "ghostty" in r["app_ids"].split(",")
              and r["symbol"].startswith(("_AX", "_kAX"))}


def output(*args):
    return subprocess.check_output(args, text=True)


with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    subprocess.run([here / "build.sh", out], check=True)
    lib = out / "ApplicationServices"
    exports = set(output("llvm-nm", "-gjU", lib).splitlines())
    if len(wanted) != 3 or exports != wanted:
        sys.exit(f"AX export mismatch {exports ^ wanted}")
    imports = output("llvm-nm", "-gu", lib).splitlines()
    if imports != ["___CFConstantStringClassReference"]:
        sys.exit(f"unexpected imports {imports}")
    binds = output("llvm-objdump", "--macho", "--bind", lib).splitlines()
    if not any("__cfstring" in row and "CoreFoundation" in row and imports[0] in row
               for row in binds):
        sys.exit("missing CF string class binding")
    if install not in output("llvm-objdump", "--macho", "--dylib-id", lib).splitlines():
        sys.exit("wrong install name")
    print("PASS ApplicationServices AX exports and CF binding")
    # No substitute CF library. Exercise the policy object alone in C05.
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-c", here / "policy_test.c", "-o", out / "test.o"],
                   check=True)
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                    "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
                    "-no_fixup_chains", "-pagezero_size", "0x4000", "-o", out / "test",
                    out / "test.o", out / "trust.o", files["libSystem.B.dylib"]], check=True)
    images = [(run["MAIN"], str(out / "test")), (run["LIBSYS"], files["libSystem.B.dylib"])]
    for label, slides in run["SLIDES"].items():
        dest = str(out / label)
        rc, result, err = run["tstart"](dest, files, slides, images=images,
                                       extra=["--aliases", "--verify-signatures"])
        if rc:
            sys.exit((result, err))
        serial = run["qemu"](dest, files["kernel.elf"], 10)
        if "C05 K EXIT status=37 via=libSystem" not in serial or "T0 UNSUPPORTED" in serial:
            sys.exit(serial[-800:])
        print(f"PASS signed AX policy object {label}")
