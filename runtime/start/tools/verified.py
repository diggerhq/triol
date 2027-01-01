"""K08 preflight and staged code comparison with real linker signatures."""
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("c05prog", "libSystem.B.dylib", "libc05fix.dylib", "dyld", "kernel.elf")}
files["tstart"] = str(root / "target/debug/tstart")
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
      "-no_fixup_chains"]
with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    main = out / "c05prog"
    lib = out / "libc05fix.dylib"
    subprocess.run(ld + ["-dylib", "-install_name", run["FIX"], "-compatibility_version", "1.0.0",
                         "-current_version", "1.0.0", "-o", lib, build / "fix.o",
                         files["libSystem.B.dylib"]], check=True)
    subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", main, build / "prog_s.o",
                         build / "prog.o", files["libSystem.B.dylib"], lib], check=True)
    signed = dict(files, c05prog=str(main))
    signed[lib.name] = str(lib)
    opts = ["--aliases", "--verify-signatures"]
    for label, slides in run["SLIDES"].items():
        dest = out / label
        rc, result, err = run["tstart"](str(dest), signed, slides, extra=opts)
        if rc or not result["k08_main_slots"] or not result["k08_main_text_bytes"]:
            raise RuntimeError((result, err))
        serial = run["qemu"](str(dest), files["kernel.elf"], 10)
        if "init_pid_matches=1" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
            raise RuntimeError(serial[-500:])
        print("PASS verified main and dylib", label)
    def reject(name, inputs, flags, detail):
        dest = out / name
        rc, result, err = run["tstart"](str(dest), inputs, slides, extra=flags)
        if rc != 1 or detail not in result.get("detail", "") or (dest / "launch.bin").exists():
            raise RuntimeError((name, result, err))
        print("PASS refused", name)
    reject("default", signed, [], "UnsupportedCommand")
    reject("aliases", signed, ["--aliases"], "UnsupportedCommand")
    reject("unsigned", files, opts, "signature command")
    for path in (main, lib):
        bad = out / ("bad-" + path.name)
        data = bytearray(path.read_bytes())
        data[0x1000] ^= 1
        bad.write_bytes(data)
        reject("tampered-" + path.name, {**signed, path.name: str(bad)}, opts, "signature preflight denied")
