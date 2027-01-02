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
with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    obj, client = out / "child.o", out / "child"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-DTEST_CHILD_WORKER", "-c",
                    root / "fixtures/commpage.c", "-o", obj], check=True)
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                    "-no_uuid", "-adhoc_codesign", "-no_fixup_chains", "-pagezero_size", "0x4000",
                    "-o", client, obj, system], check=True)
    cases = [("S", "0", 78), ("S", "1", 37), ("P", "1", 37),
             ("%", "0", 78), ("%", "1", 37)]
    if os.getenv("C05_TEST_PARENT_EXEC") == "1":
        cases.append(("@", "1", 37))
    for mode, enabled, expected in cases:
        env = dict(os.environ, C05_SINGLE_CHILD="1", C05_CHILD_WORKER=enabled)
        env["C05_SPAWN"] = enabled if mode in ("%", "@") else "0"
        if mode == "@":
            env.update(C05_PARENT_EXEC="1", C05_PEER_CHILD="1")
        env.pop("C05_BOOTSTRAP_SERVICE", None)
        env.pop("C05_BOOTSTRAP_SECOND_SERVICE", None)
        if mode == "P":
            env["C05_BOOTSTRAP_SERVICE"] = "com.apple.coreservices.launchservicesd.mach"
        subprocess.run(["sh", root / "harness/build.sh", out], check=True,
                       env=env)
        for label, slides in run["SLIDES"].items():
            dest = out / (mode + enabled + label)
            main = "/bin/axpeer" if mode == "@" else run["MAIN"]
            opts = ["--aliases", "--verify-signatures"]
            if mode == "@":
                opts += ["--slide", f"{main}={slides['exe']:#x}"]
            rc, result, err = run["tstart"](str(dest), files, slides, main=main,
                images=[(main, str(client)), (run["LIBSYS"], str(system))],
                extra=opts, args=[main, mode])
            if rc:
                raise RuntimeError((result, err))
            catalog = out / "catalog"
            if mode == "@":
                writer = out / ("writer" + label)
                path = "/bin/writer"
                rc, result, err = run["tstart"](str(writer), files, slides, main=path,
                    images=[(path, str(client)), (run["LIBSYS"], str(system))],
                    extra=["--aliases", "--verify-signatures", "--slide", f"{path}={slides['exe']:#x}"],
                    args=[path, "Z"])
                if rc:
                    raise RuntimeError((result, err))
                pack(catalog, [writer, dest], peer_child=True)
            else:
                pack(catalog, [dest], **({"large_child": True} if large else {}))
            serial = run["qemu"](str(dest), str(out / "kernel.elf"), 15, catalog=catalog)
            if f"C05 K EXIT status={expected} via=libSystem" not in serial or "el1_traps=0" not in serial:
                raise RuntimeError((mode, label, enabled, serial[-1000:]))
            print("PASS signed child worker", mode, label, enabled, expected)
