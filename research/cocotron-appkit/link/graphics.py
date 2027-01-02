"""Measure a diagnostic CoreGraphics link against pinned AppKit and Ghostty demand."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.check import digest, inspect, measure, output, probe

CG = "/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics"
FLAT_SHA = "cc758884b17fcc3b89207bc86df5256d46bdfc04b32c35680e25980f8fa1f807"
SKIP = {"CGUnimplemented.c", "CGPrivateFailLoud.c"}
GAPS = {"_CGColorCreateGenericGrayGamma2_2", "_CGSCopySpacesForWindows",
        "_CGSDefaultConnectionForThread", "_CGSGetActiveSpace", "_CGSSpaceGetType"}


def compile_objects(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        probe.require_equal(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling-cocotron/CoreGraphics"
    block = (root/"CMakeLists.txt").read_text().split("set(CoreGraphics_sources", 1)[1].split(")", 1)[0]
    names = set(re.findall(r"^\s*([\w/]+\.[cm])\s*$", block, re.M))
    probe.require_equal("pinned units", (len(names), names & SKIP), (81, SKIP))
    profile = measure.load("profile.json")
    headers = measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")
    flags = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src"]
    flags += ["-I" + str(p) for p in (root, root/"include", a.cairo, a.fontconfig, a.freetype)]

    def compile_one(name):
        unit = dict(profile, appkit=profile["appkit"].copy())
        if name.endswith(".c"):
            unit["appkit"]["prefix"] = [h for h in unit["appkit"]["prefix"]
                                        if h != "Foundation/Foundation.h"]
        obj = a.work/(name + ".o")
        obj.parent.mkdir(exist_ok=True)
        cmd = measure.command(str(a.src), str(a.work), unit, None, "clang",
                              str(root/name), str(obj), flags + headers)
        if name == "CGPathClipper.c":
            cmd.append("-ffp-contract=off")
        subprocess.run(cmd, check=True)
        return obj

    with ThreadPoolExecutor(a.jobs) as pool:
        return list(pool.map(compile_one, sorted(names - SKIP)))


def verify(arm, flat, exports):
    probe.require_equal("Ghostty", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    probe.require_equal("ordinal 13", probe.macho.read(arm)["dylibs"][12]["name"], CG)
    required = {n for n, o, w in probe.chained(arm) if o == 13 and not w}
    probe.require_equal("required", len(required), 53)
    probe.require_equal("Ghostty gaps", required - exports, GAPS)
    probe.require_equal("AppKit list", digest(flat), FLAT_SHA)
    matched = set(flat.read_text().splitlines()) & exports
    probe.require_equal("AppKit overlap", len(matched), 325)
    return matched, required


def negatives(arm, flat, exports, required, work):
    changed = work/"changed.list"
    changed.write_bytes(flat.read_bytes() + b"_unexpected\n")
    for label, data, names, available in [
        ("Ghostty", arm[:-1], flat, exports),
        ("AppKit list", arm, changed, exports),
        ("Ghostty gaps", arm, flat, exports - {min(required & exports)}),
    ]:
        try:
            verify(data, names, available)
        except ValueError as exc:
            if not str(exc).startswith(label + " changed"):
                raise
        else:
            raise ValueError(f"accepted changed {label}")


def run(a):
    a.work.mkdir()
    objects = compile_objects(a)
    cmd = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
           "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name", CG,
           "-compatibility_version", "64", "-current_version", "1070.22", *objects]
    strict = subprocess.run(cmd + ["-o", a.work/"strict"], stderr=subprocess.PIPE, text=True)
    (a.work/"strict.errors").write_text(strict.stderr)
    if not strict.returncode or "undefined symbol:" not in strict.stderr:
        raise ValueError("review CoreGraphics strict link result")
    path = a.work/"CoreGraphics"
    subprocess.run(cmd + ["-undefined", "dynamic_lookup", "-o", path], check=True)
    _, exports, imports = inspect(path, CG)
    probe.require_equal("flat imports", sum(o == -2 for _, o, _ in imports), 705)
    arm = a.thin.read_bytes() if a.thin else probe.pinned_main(a.work, False)[1]
    matched, required = verify(arm, a.flat, exports)
    negatives(arm, a.flat, exports, required, a.work)
    (a.work/"AppKit.matched").write_text("\n".join(sorted(matched)) + "\n")
    print("Diagnostic only. 325 AppKit names and 48/53 required Ghostty names. Strict link failed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "work", "flat", "cairo", "fontconfig", "freetype"):
        parser.add_argument(field, type=lambda x: Path(x).resolve())
    parser.add_argument("--thin", type=Path)
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
