"""Host-only ARM64 provider attribution for the Cocotron graphics and text builds."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.check import digest, inspect, measure, output, probe
from link.fonts import IMPORTS
from link.graphics import CG, FLAT_SHA
from link.strict import CT

O2 = "/System/Library/PrivateFrameworks/Onyx2D.framework/Versions/A/Onyx2D"
GRAPHICS = "63483c88ba5596e6620e85369b3bb3fb9b4ef707b1d4ffd618c25c2cc4ead436"
ONYX = "47745083920976d6446f5c805c0c7a6964490eeba0b3e7cd91a80d661f259162"
require = probe.require_equal


def build(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling-cocotron/Onyx2D"
    block = (root/"CMakeLists.txt").read_text().split("set(Onyx2D_sources", 1)[1].split(")", 1)[0]
    names = re.findall(r"^\s*([\w+]+\.[mc])\s*$", block, re.M)
    require("Onyx2D sources", (len(names), len(set(names))), (101, 101))
    profile = measure.load("profile.json")
    flags = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src"]
    flags += ["-I" + str(p) for p in (root, root/"include", root.parent, root.parent/"CoreText", *a.include)]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")

    def compile_one(name):
        obj = a.work/(name + ".o")
        cmd = measure.command(str(a.src), str(a.work), profile, None, "clang",
                              str(root/name), str(obj), flags)
        subprocess.run(cmd, check=True)
        return obj

    with ThreadPoolExecutor(a.jobs) as pool:
        return list(pool.map(compile_one, sorted(names)))


def diagnostic(work, install, objects, providers, version):
    path = work/Path(install).name
    cmd = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
           "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name", install,
           "-compatibility_version", version[0], "-current_version", version[1], *objects, *providers]
    strict = subprocess.run(cmd + ["-o", str(path) + ".strict"], stderr=subprocess.PIPE, text=True)
    (work/(path.name + ".errors")).write_text(strict.stderr)
    if not strict.returncode or "undefined symbol:" not in strict.stderr:
        raise ValueError("review strict link for " + install)
    subprocess.run(cmd + ["-undefined", "dynamic_lookup", "-o", path], check=True)
    info, exports, imports = inspect(path, install)
    names = work/(path.name + ".exports")
    names.write_text("\n".join(sorted(exports)) + "\n")
    return info, exports, imports


def link(work, install, objects, providers, version):
    info, exports, imports = diagnostic(work, install, objects, providers, version)
    names = work/(Path(install).name + ".exports")
    expected = {CG: "473a748a82cfe454fc76791b37f5e9061e524e73466c5c0339b4a6afafe639de",
                CT: "25251453cc3d1ad93a3a47197bf73b6bf708373af15000426f04e8bc78976c53",
                O2: "0f78c4ac8c72488918c11b3e351368db1fe850d9a35f96271c8ec5faceb391fc"}
    require(names.name, digest(names), expected[install])
    return info, exports, imports


def verify(info, binds, demand, providers, *, weak_flat=(), reexports=()):
    """Check every import, including those still requiring a flat lookup."""
    require("load order", [(d["name"], d["kind"]) for d in info["dylibs"]],
            [(name, "reexport" if name in reexports else "load") for name, _, _ in providers])
    expected = []
    remaining = set(demand)
    for ordinal, (name, exports, count) in enumerate(providers, 1):
        found = remaining & exports
        require(name, len(found), count)
        expected.extend((symbol, ordinal, False) for symbol in found)
        remaining -= found
    require("weak flat subset", set(weak_flat) - remaining, set())
    expected.extend((symbol, -2, symbol in weak_flat) for symbol in remaining)
    require("provider bindings", sorted(binds), sorted(expected))


def run(a):
    a.work.mkdir()
    for path, sha in [(a.appkit, FLAT_SHA), (a.graphics/"CoreGraphics.flat", GRAPHICS),
                      (a.text/"CoreText.flat", IMPORTS)]:
        require(path.name, digest(path), sha)
    cg = sorted(a.graphics.rglob("*.o"))
    ct = sorted(a.text.glob("*.o"))
    require("input object counts", (len(cg), len(ct)), (79, 25))
    _, onyx, _ = link(a.work, O2, build(a), [], ("1", "1"))
    require("Onyx2D imports", digest(a.work/"Onyx2D.flat"), ONYX)
    require("Onyx2D direct exports", len(onyx), 1562)
    appkit = set(a.appkit.read_text().splitlines()) & onyx
    require("AppKit overlap", len(appkit), 24)
    (a.work/"AppKit.matched").write_text("\n".join(sorted(appkit)) + "\n")
    provider = a.work/"Onyx2D"
    info, graphics, binds = link(a.work, CG, cg, [provider], ("64", "1070.22"))
    verify(info, binds, (a.graphics/"CoreGraphics.flat").read_text().splitlines(), [(O2, onyx, 383)])
    info, text, binds = link(a.work, CT, ct, [a.work/"CoreGraphics", provider], ("1", "1"))
    verify(info, binds, (a.text/"CoreText.flat").read_text().splitlines(),
           [(CG, graphics, 47), (O2, onyx, 33)])
    require("direct exports", (len(graphics), len(text)), (1567, 556))
    print("Host diagnostics only. CoreText binds 47 CoreGraphics and 33 Onyx2D names."
          " CoreGraphics binds 383 Onyx2D names. All three strict links failed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "work", "appkit", "graphics", "text"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    parser.add_argument("-I", dest="include", type=Path, action="append", default=[])
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
