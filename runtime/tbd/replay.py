#!/usr/bin/env python3
"""Replay the import names recorded at L15 #270, independently of Swift compilation."""
from pathlib import Path
import re
import subprocess
import argparse
import tempfile

here = Path(__file__).resolve().parent
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("swift", type=Path)
parser.add_argument("--all", action="store_true", help="link the other providers explicitly")
args = parser.parse_args()
stubs = args.swift.resolve() / "tests/stubs/tbd"
names = set()
for lib in ("libSystem", "libobjc", "libc++"):
    text = (stubs / (lib + ".tbd")).read_text()
    symbols = re.search(r"symbols: *\[(.*?)\]", text, re.S)[1]
    names.update(re.findall(r"'([^']+)'", symbols))
    if "objc-classes: [ NSObject ]" in text:
        names.update(("_OBJC_CLASS_$_NSObject", "_OBJC_METACLASS_$_NSObject"))

with tempfile.TemporaryDirectory() as tmp:
    obj = Path(tmp) / "imports.o"
    asm = ".data\n" + "".join(f'.quad "{name}"\n' for name in sorted(names))
    subprocess.run(["clang", "-target", "arm64-apple-macos14", "-x", "assembler",
                    "-c", "-", "-o", obj], input=asm, text=True, check=True)
    for directory in (stubs, here):
        print(f"Linking {len(names)} references against {directory}", flush=True)
        extra = []
        if args.all and directory == here:
            extra = ["-lsystem_m", "-lsystem_kernel", "-lsystem_pthread", "-lunwind", "-lcompiler_rt"]
        result = subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version",
                                 "macos", "27", "27", "-Z", "-dylib", "--error-limit=0",
                                 "-L" + str(directory), obj, "-lSystem", "-lc++", "-lobjc", *extra,
                                 "-o", Path(tmp) / "probe.dylib"])
        if result.returncode:
            raise SystemExit(result.returncode)
