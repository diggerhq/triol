"""Cross-stack check with the default 64-entry store and C05 check.sh outputs."""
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
        extra += ["--slide", f"{name}={0x400000000 + i * 0x1000000:#x}"]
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
        if count == 42:
            # Match the complete closure's file count and page pressure together.
            for pages in (1222, 1317):
                stack = (16 + pages - launch["pages"]) * 0x4000
                dest = str(out / f"{label}-{pages}")
                rc, loaded, err = runner["tstart"](dest, files, slides, images=images,
                    extra=extra + ["--stack-size", hex(stack)])
                if rc or loaded["pages"] != pages:
                    raise RuntimeError((loaded, err))
                serial = runner["qemu"](dest, files["kernel.elf"], 10)
                if f"C05 K ENTER pages={pages} fp=on" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
                    raise RuntimeError(serial[-500:])
                print("PASS 43 files", pages, "pages", label)


for size in (39, 42, 63):
    with tempfile.TemporaryDirectory() as directory:
        check(size, Path(directory))


def page_budget(out):
    # The standard layout uses 16 stack pages. Grow only that mapping to
    # exercise the exact frame limit, plus one unmapped guard slot.
    slides = runner["SLIDES"]["s1"]
    rc, base, err = runner["tstart"](str(out / "base"), files, slides)
    if rc:
        raise RuntimeError((base, err))
    for pages in (1536, 1537):
        dest = out / str(pages)
        stack = (16 + pages - base["pages"]) * 0x4000
        rc, launch, err = runner["tstart"](str(dest), files, slides, extra=["--stack-size", hex(stack)])
        if pages > 1536:
            if rc != 1 or launch.get("reason") != "memory" or (dest / "launch.bin").exists():
                raise RuntimeError((launch, err))
            print("PASS rejected", pages, "pages before launch")
            continue
        if rc or launch["pages"] != pages:
            raise RuntimeError((launch, err))
        serial = runner["qemu"](str(dest), files["kernel.elf"], 10)
        if f"C05 K ENTER pages={pages} fp=on" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
            raise RuntimeError(serial[-500:])
        print("PASS guest pages", pages)
        if pages == 1536:
            # A descriptor over the limit must stop before any table walk.
            desc = dest / "launch.bin"
            data = bytearray(desc.read_bytes())
            data[40:48] = (pages + 1).to_bytes(8, "little")
            desc.write_bytes(data)
            serial = runner["qemu"](str(dest), files["kernel.elf"], 10)
            if "C05 K PANIC too many pages" not in serial or "C05 K ENTER" in serial:
                raise RuntimeError(serial[-500:])
            print("PASS rejected oversized descriptor")


files["c05prog"] = str(build / "c05prog")
with tempfile.TemporaryDirectory() as directory:
    page_budget(Path(directory))
