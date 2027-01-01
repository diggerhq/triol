"""Cross-stack check with the 64-image A12 planner and C05 check.sh outputs."""
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
runner = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("libSystem.B.dylib", "libc05fix.dylib", "dyld", "kernel.elf")}
files["tstart"] = str(root / "target/debug/tstart")
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
      "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info"]


def check(count, out):
    # Link actual load commands. Extra store entries alone do not exercise C03.
    main = out / "prog"
    images = [(runner["MAIN"], str(main)), (runner["LIBSYS"], files["libSystem.B.dylib"]),
              (runner["FIX"], files["libc05fix.dylib"])]
    extra = []
    for i in range(count - 3):
        name = f"/usr/lib/libcap{i}.dylib"
        path = out / Path(name).name
        subprocess.run(ld + ["-dylib", "-install_name", name, "-o", path, build / "libsystem.o"],
                       check=True)
        images.append((name, str(path)))
        extra += ["--slide", f"{name}={0x400000000 + i * 0x100000:#x}"]
    subprocess.run(ld + ["-no_fixup_chains", "-pagezero_size", "0x4000", "-o", main,
                         build / "prog_s.o", build / "prog.o"] + [p for _, p in images[1:]], check=True)
    subprocess.run([sys.executable, "-I", root / "tools/round_linkedit.py", main,
                    *[p for _, p in images[3:]]], check=True)
    for label, slides in runner["SLIDES"].items():
        dest = str(out / label)
        rc, launch, err = runner["tstart"](dest, files, slides, extra=extra, images=images)
        if rc:
            raise RuntimeError((launch, err))
        texts = {r["name"] for r in launch["regions"] if r["name"].startswith("libcap")
                 and r["name"].endswith(":__TEXT")}
        if len(texts) != count - 3:
            raise RuntimeError("missing mapped dependencies")
        serial = runner["qemu"](dest, files["kernel.elf"], 10)
        if "C05 K EXIT status=37 via=libSystem" not in serial:
            raise RuntimeError(serial[-500:])
        print("PASS", count, "loaded images plus dyld", label)


for size in (39, 63):
    with tempfile.TemporaryDirectory() as directory:
        check(size, Path(directory))
