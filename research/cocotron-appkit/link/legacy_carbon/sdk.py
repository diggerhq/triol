# SPDX-License-Identifier: Apache-2.0
"""Recompile only the three changed units using the AppKit scratch tree."""
import argparse
from pathlib import Path
import subprocess
import sys

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[1] / "tools"))
import measure

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("src", type=Path)
parser.add_argument("out", type=Path)
args = parser.parse_args()
src, out = args.src.resolve(), args.out.resolve()
dar = src / "darling/src"
fw = dar / "frameworks"
subprocess.run([sys.executable, "-IB", here / "prepare.py", fw, out], check=True)
profile = measure.load("profile.json")
profile["appkit"]["prefix"] = []
headers = measure.header_map(str(src), str(out), profile)
(out / "qd.h").write_text("#include <QD/QD.h>\nvoid SetPort(GrafPtr);\nvoid SetGDevice(GDHandle);\n")
for name in ("TextServices.c", "DateTimeUtils.cpp", "Debugging.cpp"):
    flags = ["-DDARLING", f"-ffile-prefix-map={src}=/tirol-src",
             "-iquote", str(fw / "CoreServices/src/CarbonCore")]
    if name.endswith(".c"):
        flags += ["-I", str(fw / "Carbon/HIToolbox/include"), "-include", str(out / "qd.h")]
    else:
        flags += ["-isystem", str(dar / "external/libcxx/include"), "-std=c++17"]
    obj = out / (name + ".o")
    cmd = measure.command(str(src), str(out), profile, None, "clang", str(out / name),
                          str(obj), flags + headers)
    subprocess.run(cmd, check=True)
    with (out / (name + ".imports")).open("w") as imports:
        subprocess.run(["llvm-nm", "-uj", obj], stdout=imports, check=True)
