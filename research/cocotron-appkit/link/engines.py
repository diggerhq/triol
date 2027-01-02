"""Rebuild both font engines and attribute the Cocotron imports on the host."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.onyx import (CG, CT, O2, GRAPHICS, IMPORTS, ONYX, diagnostic, digest,
                       link, measure, output, require, verify)

FT = "/usr/lib/libfreetype.6.dylib"
HB = "/usr/lib/libharfbuzz.0.dylib"
VERSION = ("1", "1")


def compile_engines(a):
    d = a.src/"darling"
    libcxx = d/"src/external/libcxx"
    for repo, rev in [(d, measure.load("pins.json")["darling"]["rev"]),
                      (libcxx, "bdf7aa12d20d217bf600f3e429e611d44d0c0bf8"),
                      (a.ft, "526ec5c47b9ebccc4754c85ac0c0cdf7c85a5e9b"),
                      (a.hb, "bb9801b92b568ba84df446aadff3a1e18bcb6302")]:
        require(repo.name, output("git", "-C", repo, "rev-parse", "HEAD"), [rev])
    sdk = d/"Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    flags = ["-target", "arm64-apple-macos11", "-nostdinc", "-fblocks",
             "-isystem", output("clang", "-print-resource-dir")[0] + "/include",
             "-isystem", sdk/"usr/include", "-isystem", d/"src/include", "-O1", "-DNDEBUG"]
    sources = re.findall(r"^ +(src/[^\s]+\.c)$", (a.ft/"CMakeLists.txt").read_text(), re.M)
    sources += ["src/base/ftsystem.c", "src/base/ftdebug.c"]
    require("FreeType units", (len(sources), len({Path(s).name for s in sources})), (42, 42))

    def build(src):
        obj = a.work/(Path(src).name + ".o")
        subprocess.run(["clang", *flags, "-I", a.ft/"include", "-DFT2_BUILD_LIBRARY",
                        "-c", a.ft/src, "-o", obj], check=True)
        return obj

    hb = a.work/"harfbuzz.o"
    with ThreadPoolExecutor(a.jobs) as pool:
        objects = pool.map(build, sources)
        subprocess.run(["clang++", "-isystem", libcxx/"include", *flags, "-std=c++17",
                        "-fno-exceptions", "-fno-rtti", "-c", a.hb/"src/harfbuzz.cc",
                        "-o", hb], check=True)
        return sorted(objects), hb


def check_engines(ft, hb, onyx, text):
    required = {n for n in onyx | text if n.startswith("_FT_")}
    require("FreeType union", len(required), 47)
    require("FreeType missing", required - ft, set())
    shaping = {n for n in text if n.startswith("_hb_")}
    require("HarfBuzz count", len(shaping), 48)
    require("HarfBuzz exports", hb, shaping)


def run(a):
    a.work.mkdir()

    def demand(path, sha):
        require(path.name, digest(path), sha)
        return set(path.read_text().splitlines())

    onyx = demand(a.onyx/"Onyx2D.flat", ONYX)
    text = demand(a.text/"CoreText.flat", IMPORTS)
    graphics = demand(a.graphics/"CoreGraphics.flat", GRAPHICS)
    oo = sorted(a.onyx.glob("*.o"))
    cg = sorted(a.graphics.rglob("*.o"))
    ct = sorted(a.text.glob("*.o"))
    require("object counts", (len(oo), len(cg), len(ct)), (101, 79, 25))
    objects, hbobj = compile_engines(a)
    names = a.work/"shaping.txt"
    names.write_text("".join(n + "\n" for n in sorted(text) if n.startswith("_hb_")))

    def engine(install, inputs, sha):
        info, exports, binds = diagnostic(a.work, install, inputs, [], VERSION)
        verify(info, binds, demand(a.work/(Path(install).name + ".flat"), sha), [])
        return exports

    ft = engine(FT, objects, "7536770211f97a54d670887141bcd9507da819824f63bedb5cc046c1ddeb5800")
    hb = engine(HB, ["-exported_symbols_list", names, hbobj],
                "9237dbc475bf2e6595d7905496ad35e85b20917ddb2575af43a3919a2791840b")
    check_engines(ft, hb, onyx, text)
    libft, libhb, o2, core = [a.work/Path(i).name for i in (FT, HB, O2, CG)]
    info, oe, binds = link(a.work, O2, oo, [libft], VERSION)
    verify(info, binds, onyx, [(FT, ft, 46)], weak_flat={"___darling_vchroot_expand"})
    info, ge, binds = link(a.work, CG, cg, [o2], ("64", "1070.22"))
    verify(info, binds, graphics, [(O2, oe, 383)])
    info, _, binds = link(a.work, CT, ct, [core, o2, libft, libhb], VERSION)
    verify(info, binds, text, [(CG, ge, 47), (O2, oe, 33), (FT, ft, 9), (HB, hb, 48)])
    print("Host only. All five strict links failed. Verified 47 FreeType and 48 HarfBuzz names.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("src", "work", "ft", "hb", "onyx", "graphics", "text"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
