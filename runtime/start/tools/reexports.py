"""Exercise C05 with a real constructor reached through a dylib umbrella."""
from pathlib import Path
import runpy
import struct
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
runner = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("c05prog", "libSystem.B.dylib", "dyld", "kernel.elf")}
files["tstart"] = str(root / "target/debug/tstart")
leaf = "/usr/lib/libprovider.dylib"
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
      "-no_uuid", "-no_adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
      "-dylib", "-compatibility_version", "1.0.0", "-current_version", "1.0.0"]

with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    provider = out / "provider"
    umbrella = out / "umbrella"
    subprocess.run(ld + ["-no_fixup_chains", "-install_name", leaf, "-o", provider,
                         build / "fix.o", files["libSystem.B.dylib"]], check=True)
    subprocess.run(ld + ["-install_name", runner["FIX"], "-o", umbrella,
                         "-reexport_library", provider], check=True)
    subprocess.run([sys.executable, "-I", root / "tools/round_linkedit.py", provider, umbrella],
                   check=True)
    images = [(runner["MAIN"], files["c05prog"]), (runner["LIBSYS"], files["libSystem.B.dylib"]),
              (runner["FIX"], str(umbrella)), (leaf, str(provider))]
    for label, slides in runner["SLIDES"].items():
        extra = ["--slide", f"{leaf}={slides['fix'] + 0x100000:#x}"]
        for name, reason in (("strict", "reexport_dylib"), ("absent", "missing_dylib"), ("enabled", None)):
            dest = out / (label + name)
            rc, launch, err = runner["tstart"](str(dest), files, slides,
                extra=extra if name == "strict" else extra + ["--reexports"],
                images=images[:-1] if name == "absent" else images)
            if reason:
                if rc != 1 or launch.get("reason") != reason or (dest / "launch.bin").exists():
                    raise RuntimeError((launch, err))
            else:
                if rc:
                    raise RuntimeError((launch, err))
                serial = runner["qemu"](str(dest), files["kernel.elf"], 10)
                if "init_pid_matches=1" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
                    raise RuntimeError(serial[-500:])
            print("PASS reexports", label, name)

    # Turn the generated unsigned provider's getpid dependency into an
    # upward load without changing the ordinal or its bound pointer.
    data = bytearray(provider.read_bytes())
    offset = 32
    loads = []
    for _ in range(struct.unpack_from("<I", data, 16)[0]):
        cmd, size = struct.unpack_from("<II", data, offset)
        if cmd == 0xc:
            loads.append(offset)
        offset += size
    if len(loads) != 1:
        raise RuntimeError("expected exactly one normal dependency")
    struct.pack_into("<I", data, loads[0], 0x80000023)
    provider.write_bytes(data)
    for label, slides in runner["SLIDES"].items():
        extra = ["--slide", f"{leaf}={slides['fix'] + 0x100000:#x}"]
        for mode in ("--reexports", "--upward"):
            dest = out / (label + mode)
            rc, launch, err = runner["tstart"](str(dest), files, slides,
                                               extra=extra + [mode], images=images)
            if mode == "--reexports":
                if rc != 1 or launch.get("reason") != "upward_dylib" or (dest / "launch.bin").exists():
                    raise RuntimeError((launch, err))
            else:
                if rc:
                    raise RuntimeError((launch, err))
                serial = runner["qemu"](str(dest), files["kernel.elf"], 10)
                if "init_pid_matches=1" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
                    raise RuntimeError(serial[-500:])
            print("PASS upward fixture", label, mode)
