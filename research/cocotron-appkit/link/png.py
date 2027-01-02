"""Host-only ARM64 PNG, zlib, GIF and JPEG bindings from the Onyx2D objects."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.gif import GIF, NAMES as GIF_NAMES
from link.jpeg import DEC, ELF, ENC, JPEG, WEAK
from link.check import probe
from link.onyx import O2, ONYX, diagnostic, digest, link, measure, output, require, verify
from link.strict import SYSTEM, verify as strict

PNG = "/usr/lib/libpng16.16.dylib"
Z = "/usr/lib/libz.1.dylib"
Z_NAMES = {"_compress2", "_compressBound", "_inflate", "_inflateEnd", "_inflateInit2_"}
PNG_Z = {"_crc32", "_deflate", "_deflateEnd", "_deflateInit2_", "_deflateReset",
         "_inflate", "_inflateEnd", "_inflateInit2_", "_inflateReset", "_inflateReset2"}


def objects(a):
    d = a.src/"darling"
    z = d/"src/external/zlib"
    for path, rev in [(d, measure.load("pins.json")["darling"]["rev"]),
                      (z, "f24da17e0b071cf40726b8fbc625d692558af668"),
                      (a.png, "cd952f49f95bb27154ae77dbb103032d95f6e580")]:
        require(path.name, output("git", "-C", path, "rev-parse", "HEAD"), [rev])
    zsrc = [z/name for name in re.findall(r"^\s*(zlib/\w+\.c)$",
                                           (z/"CMakeLists.txt").read_text(), re.M)]
    pngsrc = sorted(set(a.png.glob("png*.c")) - {a.png/"pngtest.c"})
    require("codec source counts", (len(set(zsrc)), len(pngsrc)), (15, 15))
    shutil.copyfile(a.png/"scripts/pnglibconf.h.prebuilt", a.work/"pnglibconf.h")
    headers = d/"Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include"

    def compile_one(source):
        obj = a.work/(source.stem + ".o")
        flags = ["-DPNG_ARM_NEON_OPT=0"] if source in pngsrc else [
            "-Dfdopen=fdopen", "-D_LARGEFILE64_SOURCE=1", "-DUSE_MMAP", "-Wno-deprecated-non-prototype"]
        subprocess.run(["clang", "-target", "arm64-apple-macos11", "-nostdinc", "-fblocks",
                        "-isystem", output("clang", "-print-resource-dir")[0] + "/include",
                        "-isystem", headers, "-isystem", d/"src/include", "-O1", "-DNDEBUG",
                        "-I", a.work, "-I", z/"zlib", *flags, "-c", source, "-o", obj], check=True)
        return obj

    with ThreadPoolExecutor(a.jobs) as pool:
        return sorted(pool.map(compile_one, zsrc)), sorted(pool.map(compile_one, pngsrc))


def provider(a, name, units, checksum, deps, providers, extra):
    info, exports, binds = diagnostic(a.work, name, units, deps, ("1", "1"))
    image = a.work/Path(name).name
    flat = a.work/(image.name + ".flat")
    require(name, digest(flat), checksum)
    system = set(flat.read_text().splitlines())
    verify(info, binds, system | extra, providers)
    if a.sdk and name == Z:
        system_z = a.sdk/Z.lstrip("/")
        require("I02 zlib", digest(system_z),
                "5f691017556463d882ded44f4f79b1a723924911295868ca70d2003aeb6c5b84")
        exported = {line.split()[1] for line in output("llvm-objdump", "--macho", "--exports-trie", system_z)
                    if line.startswith("0x")}
        require("I02 zlib exports", (PNG_Z | Z_NAMES) - exported, set())
        return system_z, exported
    if a.sdk:
        image = a.work/(image.name + ".strict")
        subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
                        "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name",
                        name, "-compatibility_version", "1", "-current_version", "1", *units,
                        *deps, "-Z", "-syslibroot", a.sdk, a.sdk/SYSTEM.lstrip("/"),
                        "-o", image], check=True)
        counts = {lib: count for lib, _, count in providers}
        counts[SYSTEM] = len(system)
        bound = strict(image, name, counts, exports)
        verify(probe.macho.read(image.read_bytes()),
               bound, system | extra, providers + [(SYSTEM, system, len(system))])
    return image, exports


def consumer_objects(onyx, jpeg, gif):
    # Preserve the original link slots regardless of scratch directory names.
    replacements = {ENC + ".o": jpeg, DEC + ".o": jpeg, "O2ImageSource_GIF.m.o": gif}
    return [replacements.get(p.name, onyx)/p.name for p in sorted(onyx.glob("*.o"))]


def run(a):
    a.work.mkdir()
    flat = a.onyx/"Onyx2D.flat"
    require("Onyx2D demand", digest(flat), ONYX)
    demand = set(flat.read_text().splitlines()) - {ELF}
    zu, pu = objects(a)
    z, ze = provider(a, Z, zu, "4467c9f0b6dbbfa851801cef167c9d578161a31357d31343bb4453df3a82ee77",
                     [], [], set())
    png, pe = provider(a, PNG, pu, "0750b9e5b86e1d372e84b6a7354adf572babc4b1e491b00bfb5bb76e19131539",
                       [z], [(Z, ze, 10)], PNG_Z)
    require("zlib names", demand & ze, Z_NAMES)
    require("PNG names", demand & pe, {n for n in demand if n.startswith("_png_")})
    jpeg = a.jpeg/(Path(JPEG).name + (".strict" if a.sdk else ""))
    gif = a.gif/(Path(GIF).name + (".strict" if a.sdk else ""))
    oo = consumer_objects(a.onyx, a.jpeg, a.gif)
    require("Onyx2D objects", len(oo), 101)
    info, _, binds = link(a.work, O2, oo, [jpeg, png, z, gif], ("1", "1"))
    verify(info, binds, demand, [(JPEG, {n for n in demand if n.startswith("_jpeg_")}, 17),
                                  (PNG, pe, 39), (Z, ze, 5), (GIF, GIF_NAMES, 4)], weak_flat={WEAK})
    print("Host only. Onyx2D binds 17 JPEG, 39 PNG, 5 zlib and 4 GIF names. 279 flat imports remain.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "png", "onyx", "jpeg", "gif", "work"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    parser.add_argument("--sdk", type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
