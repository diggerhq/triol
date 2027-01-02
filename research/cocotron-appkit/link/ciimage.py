"""Host-only CoreImage import check for the AppKit baseline."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import BASE, exports
from link.check import AK, UI, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require, verify


CI = "/System/Library/Frameworks/CoreImage.framework/Versions/A/CoreImage"
# Inclusive ranges in the pinned inputs. Only CGImage-backed images are built.
SOURCES = {
    "CIColor.m": ("9d158936b3c49fdea463c600491478d435911842863f1bcd066ee29e9708b012",
                  [(1, 20), (23, 149), (167, 167)]),
    "CIImage.m": ("803394c16717d0564e358f62a19b7491f6ed9f3ee3b4e35a8487f70924aa59e1",
                  [(1, 20), (41, 56), (226, 226), (234, 235), (256, 258),
                   (487, 496), (500, 505), (523, 523)]),
    "CIContext.m": ("991667857c49453548b7dd7839af1ebb3097dd0af9d71168334f5f33933a0b16",
                    [(1, 21), (24, 24), (26, 26), (110, 127), (129, 171), (202, 212), (317, 317)]),
}
API = {"_OBJC_CLASS_$_" + Path(name).stem for name in SOURCES}


def subset(path):
    sha, ranges = SOURCES[path.name]
    require(path.name, digest(path), sha)
    lines = path.read_bytes().splitlines(keepends=True)
    if path.name == "CIContext.m":
        # No graph renderer. Refuse crops outside the backing image.
        lines[126] += b"    return NULL;\n"
    return b"".join(b"".join(lines[start-1:end]) for start, end in ranges)


def build(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling/src/frameworks/CoreImage"
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src", "-DDARLING",
             "-I" + str(root/"include"), "-iquote", str(root/"src")]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")

    def compile_one(name):
        obj = a.work/(name + ".o")
        source = a.work/name
        source.write_bytes(subset(root/"src"/name))
        cmd = measure.command(str(a.src), str(a.work), profile, None,
                              "clang", str(source), str(obj), flags)
        subprocess.run(cmd, check=True)
        return obj

    with ThreadPoolExecutor(a.jobs) as pool:
        return list(pool.map(compile_one, SOURCES))


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    a.work.mkdir()
    units = build(a)
    (a.work/"CoreImage.inputs").write_text(shlex.join(map(str, units)) + "\n")
    info, public, imports = diagnostic(a.work, CI, units, [], ("1", "1"))
    demand = set((a.work/"CoreImage.flat").read_text().splitlines())
    require("CoreImage exports", digest(a.work/"CoreImage.exports"),
            "b0c8a69993e0927d1a0aa8e844936f51af75f3f389b6c0779dc85a36424a759a")
    require("CoreImage imports", digest(a.work/"CoreImage.flat"),
            "631fb930a14c8eca33c7c19a402da0813e14c4296b666eafa2c5cdc056f6f48d")
    require("bitmap operations", {"_CGContextDrawImage", "_CGImageCreateWithImageInRect",
            "_CGColorGetComponents"} <= demand, True)
    verify(info, imports, demand, [])
    image = a.work/"CoreImage"
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    ui = a.base/"UIFoundation"
    info, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui, image],
                                     ("45", "1499.11"))
    require("AppKit exports", direct, exports(baseline))
    requests = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    require("CoreImage imports", requests & public, API)
    verify(info, binds, requests, [(UI, exports(ui), 40), (CI, public, 3)],
           weak_flat={"__LSOpenFileOnHost"}, reexports={UI})
    print("Host only. AppKit binds 3 CoreImage imports.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
