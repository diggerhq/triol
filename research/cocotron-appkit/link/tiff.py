"""Check ARM64 TIFF bindings in an isolated Onyx2D relink."""
import argparse
from pathlib import Path
import shlex
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.jpeg import WEAK
from link.onyx import O2, ONYX, digest, link, measure, output, require, verify
from link.png import provider

TIFF = "/usr/lib/libtiff.6.dylib"
REV = "d01a94be176f5f6a87f7ee1c0b32e65416aa2b4d"
IMPORTS = "c5608b5ad522d174ade8cb58e6aa5490fac1a49a056323657b0d1d68ed5fe5ff"
UNIT = "O2TIFFImageDirectory.m"


def build(a, build_dir):
    darling = a.src/"darling"
    sdk = darling/"Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    flags = ["-target", "arm64-apple-macos11", "-nostdinc", "-fblocks",
             "-isystem", output("clang", "-print-resource-dir")[0] + "/include",
             "-isystem", sdk/"usr/include", "-isystem", darling/"src/include", "-O1",
             f"-ffile-prefix-map={a.tiff}=/tirol-tiff"]
    disabled = ("tiff-cxx tiff-tests tiff-docs tiff-tools tiff-contrib tiff-install "
                "tiff-opengl zlib libdeflate jbig jpeg old-jpeg lerc lzma pixarlog webp zstd")
    subprocess.run(["cmake", "-G", "Ninja", "-S", a.tiff, "-B", build_dir,
                    "-DCMAKE_SYSTEM_NAME=Darwin", "-DCMAKE_SYSTEM_PROCESSOR=arm64",
                    "-DCMAKE_OSX_ARCHITECTURES=arm64", "-DCMAKE_OSX_SYSROOT=" + str(sdk),
                    "-DCMAKE_C_COMPILER=" + shutil.which("clang"),
                    "-DCMAKE_CXX_COMPILER=" + shutil.which("clang++"),
                    "-DCMAKE_CXX_COMPILER_TARGET=arm64-apple-macos11",
                    "-DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY",
                    "-DCMAKE_C_FLAGS=" + shlex.join(map(str, flags)),
                    "-DBUILD_SHARED_LIBS=OFF", "-Dtiff-static=ON",
                    *["-D" + opt + "=OFF" for opt in disabled.split()]], check=True)
    subprocess.run(["cmake", "--build", build_dir, "--target", "tiff",
                    "--parallel", str(a.jobs)], check=True)
    return build_dir/"libtiff/libtiff.a"


def check_unit(original, rebuilt, names):
    require("TIFF unit demand", {n for n in rebuilt if n.startswith("_TIFF")}, names)
    require("unchanged consumer imports", rebuilt, original)


def consumer(a, build_dir, names):
    root = a.src/"darling-cocotron/Onyx2D"
    profile = measure.load("profile.json")
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src"]
    flags += ["-I" + str(p) for p in (root, root/"include", root.parent,
                                     root.parent/"CoreText", build_dir/"libtiff", a.tiff/"libtiff")]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")
    obj = a.work/(UNIT + ".o")
    subprocess.run(measure.command(str(a.src), str(a.work), profile, None, "clang",
                                   str(root/UNIT), str(obj), flags), check=True)
    check_unit(set(output("llvm-nm", "-ugj", a.onyx/obj.name)),
               set(output("llvm-nm", "-ugj", obj)), names)
    return obj


def run(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    require("libtiff", output("git", "-C", a.tiff, "rev-parse", "HEAD"), [REV])
    flat = a.onyx/"Onyx2D.flat"
    require("original demand", digest(flat), ONYX)
    demand = set(flat.read_text().splitlines())
    names = {n for n in demand if n.startswith("_TIFF")}
    require("TIFF requests", len(names), 16)
    a.work.mkdir()
    build_dir = a.work/"build"
    archive = build(a, build_dir)
    allow = a.work/"exports.txt"
    allow.write_text("".join(n + "\n" for n in sorted(names)))
    args = ["-dead_strip", "-exported_symbols_list", allow,
            *[arg for n in sorted(names) for arg in ("-u", n)], archive]
    image, exports = provider(a, TIFF, args, IMPORTS, [], [], set())
    require("TIFF exports", exports, names)
    obj = consumer(a, build_dir, names)
    objects = [obj if p.name == obj.name else p for p in sorted(a.onyx.glob("*.o"))]
    require("Onyx2D objects", (len(objects), objects.count(obj)), (101, 1))
    info, _, binds = link(a.work, O2, objects, [image], ("1", "1"))
    verify(info, binds, demand, [(TIFF, names, 16)], weak_flat={WEAK})
    print("Host only. Onyx2D binds 16 TIFF imports and retains 329 flat imports.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "tiff", "onyx", "work"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    parser.add_argument("--sdk", type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
