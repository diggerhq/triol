"""Boot signed Darwin clients against X01 and verify the whole framebuffer."""
from pathlib import Path
import os
import runpy
import subprocess
import sys
import tempfile


def readback(mapped):
    # X01 places the first unscaled buffer at logical (32,24) on a 2x output.
    fb = bytearray(b"\x36\x2b\x1d\xff" * (800 * 600))
    if mapped:
        for y in range(400):
            for x in range(640):
                off = 4 * ((48 + y) * 800 + 64 + x)
                r, g = (x // 2) % 256, y // 2
                fb[off:off+4] = bytes((r ^ g, g, r, 255))
    h = 0xcbf29ce484222325
    for byte in fb:
        h = ((h ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    return f"C05 DISPLAY mapped={int(mapped)} hash={h:016x}"


root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("libSystem.B.dylib", "dyld", "kernel.elf")}
files["tstart"] = str(root / "target/debug/tstart")
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
      "-no_fixup_chains"]

with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    subprocess.run(["cargo", "build", "--locked", "--manifest-path",
                    root.parents[1]/"desktop/compositor/Cargo.toml", "--target-dir", out],
                   check=True)
    subprocess.run(["rustc", "--edition", "2021", "--test", root/"harness/display.rs",
                    "--extern", f"tirol_compositor={out}/debug/libtirol_compositor.rlib",
                    "-o", out/"test-adapter"], check=True)
    subprocess.run([out/"test-adapter"], check=True)
    subprocess.run(["sh", root/"harness/build.sh", out], check=True,
                   env=dict(os.environ, C05_DISPLAY="1"))
    for mapped in (True, False):
        want = readback(mapped)
        probe = out/("display" if mapped else "uncommitted")
        obj = probe.with_suffix(".o")
        flags = [] if mapped else ["-DSKIP_COMMIT"]
        subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                        "-fno-stack-protector", *flags, "-c", root/"fixtures/display.c",
                        "-o", obj], check=True)
        subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", probe, obj,
                             files["libSystem.B.dylib"]], check=True)
        for label, slides in run["SLIDES"].items():
            dest = out/(probe.name + "-" + label)
            images = [(run["MAIN"], str(probe)), (run["LIBSYS"], files["libSystem.B.dylib"])]
            rc, result, err = run["tstart"](str(dest), files, slides, images=images,
                                           extra=["--aliases", "--verify-signatures"])
            if rc:
                raise RuntimeError((result, err))
            if mapped:
                serial = run["qemu"](str(dest), files["kernel.elf"], 10)
                if "C05 K EXIT status=78 via=libSystem" not in serial or "C05 DISPLAY" in serial:
                    raise RuntimeError(("default kernel", label, serial[-1000:]))
            serial = run["qemu"](str(dest), str(out/"kernel.elf"), 10)
            seen = [line for line in serial.splitlines() if line.startswith("C05 DISPLAY")]
            if seen != [want] or "C05 K EXIT status=37 via=libSystem" not in serial:
                raise RuntimeError((label, want, serial[-1000:]))
            print("PASS signed Wayland", label, want)
