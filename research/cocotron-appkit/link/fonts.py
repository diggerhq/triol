"""Measure pinned CoreText font and shaping exports. Host diagnostics only."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.check import digest, inspect, measure, output, probe
from link.graphics import FLAT_SHA
from link.strict import CT

SKIP = {"CTNotImplemented.c", "CTUnimplemented.c", "CTFontSPIFailLoud.c"}
IMPORTS = "b6d2d50e35a6d40932fc0c6217e971bad2f12a77d272369e93274ecbf3325306"


def compile_objects(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        probe.require_equal(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling-cocotron/CoreText"
    block = (root/"CMakeLists.txt").read_text().split("set(CoreText_sources", 1)[1].split(")", 1)[0]
    names = set(re.findall(r"^\s*(\w+\.[mc])\s*$", block, re.M))
    probe.require_equal("CoreText sources", (len(names), names & SKIP), (28, SKIP))
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = measure.header_map(str(a.src), str(a.work), profile)
    flags += ["-I" + str(p) for p in (root, root/"include", a.freetype, a.fontconfig, a.harfbuzz)]
    flags += ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src"]
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")

    def compile_one(name):
        obj = a.work/(name + ".o")
        subprocess.run(measure.command(str(a.src), str(a.work), profile, None, "clang",
                                       str(root/name), str(obj), flags), check=True)
        return obj

    with ThreadPoolExecutor(a.jobs) as pool:
        return list(pool.map(compile_one, sorted(names - SKIP)))


def verify(required, appkit, constants, exports):
    probe.require_equal("required count", len(required), 60)
    probe.require_equal("constants overlap", (len(required & constants), len(appkit & constants)), (5, 5))
    probe.require_equal("Ghostty missing", required - exports, set())
    probe.require_equal("AppKit overlap", len(appkit & exports), 57)


def run(a):
    a.work.mkdir()
    arm = a.thin.read_bytes() if a.thin else probe.pinned_main(a.work, False)[1]
    probe.require_equal("Ghostty", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    probe.require_equal("ordinal 15", probe.macho.read(arm)["dylibs"][14]["name"], CT)
    required = {n for n, o, w in probe.chained(arm) if o == 15 and not w}
    probe.require_equal("AppKit list", digest(a.flat), FLAT_SHA)
    appkit = set(a.flat.read_text().splitlines())
    objects = compile_objects(a)
    constants = set(output("llvm-nm", "-gjU", a.work/"constants.c.o"))
    cmd = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
           "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name", CT,
           "-compatibility_version", "1", "-current_version", "1", *objects]
    strict = subprocess.run(cmd + ["-o", a.work/"strict"], stderr=subprocess.PIPE, text=True)
    (a.work/"strict.errors").write_text(strict.stderr)
    if not strict.returncode or "undefined symbol:" not in strict.stderr:
        raise ValueError("review CoreText strict link result")
    path = a.work/"CoreText"
    subprocess.run(cmd + ["-undefined", "dynamic_lookup", "-o", path], check=True)
    _, exports, _ = inspect(path, CT)
    probe.require_equal("CoreText imports", digest(a.work/"CoreText.flat"), IMPORTS)
    verify(required, appkit, constants, exports)
    for label, demand in (("Ghostty", required), ("AppKit", appkit)):
        (a.work/(label + ".matched")).write_text("\n".join(sorted(exports & demand)) + "\n")
    print("Diagnostic only. 57 AppKit names and 60/60 required Ghostty names. Strict link failed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "work", "flat", "fontconfig", "freetype", "harfbuzz"):
        parser.add_argument(field, type=lambda x: Path(x).resolve())
    parser.add_argument("--thin", type=Path)
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
