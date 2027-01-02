"""Build a serial keyboard backend object and a separate window dispatch probe."""
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.first_window import compile_probe, measure, output, require

here = Path(__file__).resolve().parent
repeat = sys.argv[1:2] == ["--two-submits"]
bell = sys.argv[1:2] == ["--serial-bell"]
src, work = (Path(x).resolve() for x in sys.argv[2 if repeat or bell else 1:])
client = work / "key_input.o"
compile_probe(src, work, here / "key_input.m", client)
profile = measure.load("profile.json")
flags = ["-iquote", str(src / "darling-cocotron/AppKit"), "-iquote", str(here),
         f"-ffile-prefix-map={src}=/tirol-src", f"-ffile-prefix-map={work}=/tirol-work",
         f"-ffile-prefix-map={here.parent}=/tirol-appkit"]
# compile_probe already populated the header map in work.
headers = work / "backend"
headers.mkdir()
flags += measure.header_map(str(src), str(headers), profile)
for enabled in (False, True):
    obj = work / ("tirol_display.o" if enabled else "baseline.o")
    cmd = measure.command(str(src), str(headers), profile, str(here.parent / "shim/tirol_appkit_shim.h"),
                          "clang", str(here / "tirol_display.m"), str(obj), flags)
    if enabled:
        cmd.append("-DTIROL_SERIAL_KEYS")
        if bell:
            cmd.append("-DTIROL_SERIAL_BELL")
        if repeat:
            cmd.append("-DTIROL_TWO_SUBMITS")
    subprocess.run(cmd + ["-fvisibility=hidden"], check=True)
    imports = set(output("llvm-nm", "-u", obj))
    if not enabled:
        baseline = imports
        continue
    extra = {"_NSApp", "_read", "_strchr"} | {
        "_OBJC_CLASS_$_" + name for name in ("NSEvent", "NSProcessInfo", "NSString", "NSTimer")}
    if bell:
        extra.add("_write")
    require("serial backend imports", imports, baseline | extra)
    methods = set(output("llvm-nm", obj))
    for name in ("willWaitForEvents", "tirolReadKey:"):
        require(name, any(row.endswith(f" t -[TirolDisplay {name}]") for row in methods), True)
print("PASS ARM64 backend and client objects only")
