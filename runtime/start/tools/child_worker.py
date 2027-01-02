"""Exercise K01 in two signed exec banks and a later replacement."""
from pathlib import Path
import os
import runpy
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
pack = runpy.run_path(str(root / "tools/execpack.py"))["pack"]
build = Path(sys.argv[1]).resolve() / "build"
system = build / "libSystem.B.dylib"
files = {"tstart": str(root / "target/debug/tstart"), "dyld": str(build / "dyld")}
large = os.getenv("C05_LARGE_CHILD") == "1"
pending = os.getenv("C05_TEST_PENDING") == "1"
with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    obj, client = out / "child.o", out / "child"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-DTEST_CHILD_WORKER", "-c",
                    *(["-DTEST_PENDING"] if pending else []),
                    root / "fixtures/commpage.c", "-o", obj], check=True)
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                    "-no_uuid", "-adhoc_codesign", "-no_fixup_chains", "-pagezero_size", "0x4000",
                    "-o", client, obj, system], check=True)
    cases = [
            ("%", "1", "1", 37),
            ("S", "0", "0", 78), ("S", "1", "0", 37), ("P", "1", "0", 37), ("P", "1", "1", 37),
            ("T", "1", "0", 78), ("T", "1", "1", 37), ("#", "1", "1", 37), ("&", "1", "1", 37)]
    cases.append(("H", "1", "1", 37))
    if os.getenv("C05_SPAWN") == "1":
        cases.extend([("G", "1", "1", 37), ("V", "1", "1", 37)])
    if pending:
        # #805 accepts a pending request behind a busy worker.
        cases.extend((mode, "1", "1", 205) for mode in ("H", "V")
                     if mode == "H" or os.getenv("C05_SPAWN") == "1")
    for mode, enabled, queues, expected in cases:
        env = dict(os.environ, C05_SINGLE_CHILD="1", C05_CHILD_WORKER=enabled, C05_CHILD_KQUEUE=queues)
        env["C05_CHILD_DISPATCH"] = "1" if mode in ("H", "V") and expected == 37 else "0"
        env["C05_SPAWN"] = "1" if mode in ("G", "V") else "0"
        env.pop("C05_BOOTSTRAP_SERVICE", None)
        env.pop("C05_BOOTSTRAP_SECOND_SERVICE", None)
        if mode in ("P", "#", "&", "G", "H", "V"):
            env["C05_BOOTSTRAP_SERVICE"] = "com.apple.coreservices.launchservicesd.mach"
        subprocess.run(["sh", root / "harness/build.sh", out], check=True,
                       env=env)
        for label, slides in run["SLIDES"].items():
            dest = out / (mode + enabled + queues + env["C05_CHILD_DISPATCH"] + label)
            rc, result, err = run["tstart"](str(dest), files, slides,
                images=[(run["MAIN"], str(client)), (run["LIBSYS"], str(system))],
                extra=["--aliases", "--verify-signatures"], args=[run["MAIN"], mode])
            if rc:
                raise RuntimeError((result, err))
            catalog = out / "catalog"
            pack(catalog, [dest], **({"large_child": True} if large else {}))
            serial = run["qemu"](str(dest), str(out / "kernel.elf"), 15, catalog=catalog)
            if f"C05 K EXIT status={expected} via=libSystem" not in serial or "el1_traps=0" not in serial:
                raise RuntimeError((mode, label, enabled, queues, serial[-1000:]))
            if mode in ("H", "V") and serial.count("manager accepted request") != 1:
                raise RuntimeError((mode, label, expected, serial[-1000:]))
            print("PASS signed child worker", mode, label, enabled, queues, expected)
