# SPDX-License-Identifier: Apache-2.0
"""Compile isolated provider objects against the open pinned inputs. No link or export."""
from pathlib import Path
import subprocess
import sys

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[1] / "tools"))
import measure

src, out = (Path(p).resolve() for p in sys.argv[1:])
pins = measure.load("pins.json")
for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
    rev = subprocess.check_output(["git", "-C", src / name, "rev-parse", "HEAD"], text=True)
    if rev.strip() != pin["rev"]:
        raise SystemExit(f"pin mismatch: {name}")
out.mkdir()
profile = measure.load("profile.json")
private = src / "darling/src/frameworks/ApplicationServices/HIServices/src"
flags = ["-DDARLING", "-I", str(private)] + measure.header_map(str(src), str(out), profile)
for name in ("RemoteElement.m", "registration_test.m", "RemoteAX.c", "codec_test.c"):
    if name.endswith(".c"):
        profile["appkit"]["prefix"] = []
    obj = out / (name + ".o")
    cmd = measure.command(str(src), str(out), profile, None, "clang", str(here / name),
                          str(obj), flags)
    cmd[cmd.index("-O0")] = "-O2"
    cmd[cmd.index("-w")] = "-Werror=implicit-function-declaration"
    subprocess.run(cmd, check=True)
    print(obj.name)
