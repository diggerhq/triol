"""Run a signed constructor cycle with four upward loads in C05."""
from pathlib import Path
import runpy
import struct
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("libSystem.B.dylib", "dyld", "kernel.elf")}
files["tstart"] = str(root / "target/debug/tstart")
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-no_function_starts", "-no_data_in_code_info", "-no_fixup_chains"]
dylib = ["-dylib", "-compatibility_version", "1", "-current_version", "1"]


def compile_c(src, obj):
    subprocess.run(["clang", "-target", "arm64-apple-macos14", "-ffreestanding",
                    "-x", "c", "-c", "-", "-o", obj], input=src, text=True, check=True)


def upward(data):
    # LLD lacks -upward_library. Set the single edge before signing.
    data = bytearray(data)
    pos = 32
    loads = []
    for _ in range(struct.unpack_from("<I", data, 16)[0]):
        cmd, size = struct.unpack_from("<II", data, pos)
        if cmd == 12:
            loads.append(pos)
        pos += size
    if len(loads) != 1:
        raise RuntimeError("expected one dependency")
    struct.pack_into("<I", data, loads[0], 0x80000023)
    return data


with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    lib = out / "libc05fix.dylib"
    obj = out / "fix.o"
    main = out / "c05prog"
    system = files["libSystem.B.dylib"]
    src = (root / "fixtures/fix.c").read_text().replace(
        "int getpid(void);", "unsigned ready;\nint getpid(void);").replace(
        "st.pid = fix_getpid();", "st.pid = ready == 15 ? fix_getpid() : -1;")
    if "ready == 15" not in src:
        raise RuntimeError("fixture no longer checks constructor state")
    compile_c(src, obj)
    link = ld + ["-adhoc_codesign", *dylib, "-install_name", run["FIX"], "-o", lib, obj, system]
    subprocess.run(link, check=True)
    leaves = []
    for i in range(4):
        name = f"/usr/lib/libleaf{i}.dylib"
        path = out / Path(name).name
        leaf = out / "leaf.o"
        compile_c(f"""extern unsigned ready;
            __attribute__((constructor)) static void init(void) {{ ready |= {1 << i}; }}""", leaf)
        subprocess.run(ld + ["-no_adhoc_codesign", *dylib, "-install_name", name,
                             "-o", path, leaf, lib], check=True)
        original = path.read_bytes()
        variants = []
        for data in (original, upward(original)):
            path.write_bytes(data)
            subprocess.run(["ldid", "-Cadhoc", "-S", path], check=True)
            variants.append(path.read_bytes())
        leaves.append((name, str(path), variants))
    subprocess.run(link + [p for _, p, _ in leaves], check=True)
    subprocess.run(ld + ["-adhoc_codesign", "-pagezero_size", "0x4000", "-o", main,
                         build / "prog_s.o", build / "prog.o", system, lib], check=True)
    images = [(run["MAIN"], str(main)), (run["LIBSYS"], system), (run["FIX"], str(lib)),
              *[(n, p) for n, p, _ in leaves]]
    for mask in range(16):
        for i, (_, path, variants) in enumerate(leaves):
            Path(path).write_bytes(variants[(mask >> i) & 1])
        for label, slides in run["SLIDES"].items():
            opts = ["--aliases", "--verify-signatures"]
            for i, (name, _, _) in enumerate(leaves, 1):
                opts += ["--slide", f"{name}={slides['fix'] + i * 0x100000:#x}"]
            dest = out / f"{label}-{mask}"
            rc, launch, err = run["tstart"](str(dest), files, slides, extra=opts, images=images)
            if mask != 15:
                if rc != 1 or launch.get("reason") != "dependency_cycle" or dest.exists():
                    raise RuntimeError((launch, err))
                continue
            if rc:
                raise RuntimeError((launch, err))
            serial = run["qemu"](str(dest), files["kernel.elf"], 10)
            if "init_pid_matches=1" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
                raise RuntimeError(serial[-600:])
            print("PASS signed four upward constructors", label)
