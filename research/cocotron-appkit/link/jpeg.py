"""Host-only JPEG bindings from pinned ARM64 Onyx2D objects."""
import argparse
from pathlib import Path
import shlex
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.onyx import O2, ONYX, diagnostic, digest, link, measure, output, require, verify
from link.strict import SYSTEM, verify as verify_strict

JPEG = "/usr/lib/libjpeg.62.dylib"
REV = "7b4993786d856cbccabfc0ed2f923ba000e326cc"
ENC = "O2Encoder_JPG.m"
DEC = "O2ImageDecoder_JPEG_libjpeg.m"
ELF = "__elfcalls"
WEAK = "___darling_vchroot_expand"


def archive(src, jpeg, build, jobs):
    d = src/"darling"
    sdk = d/"Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    flags = ["-target", "arm64-apple-macos11", "-nostdinc", "-fblocks",
             "-isystem", output("clang", "-print-resource-dir")[0] + "/include",
             "-isystem", sdk/"usr/include", "-isystem", d/"src/include"]
    subprocess.run(["cmake", "-G", "Ninja", "-S", jpeg, "-B", build,
                    "-DCMAKE_SYSTEM_NAME=Darwin", "-DCMAKE_SYSTEM_PROCESSOR=arm64",
                    "-DCMAKE_OSX_ARCHITECTURES=arm64", "-DCMAKE_OSX_SYSROOT=" + str(sdk),
                    "-DCMAKE_C_COMPILER=" + shutil.which("clang"),
                    "-DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY",
                    "-DCMAKE_C_FLAGS=" + shlex.join(map(str, flags)), "-DBUILD=20261026",
                    "-DENABLE_STATIC=ON", "-DENABLE_SHARED=OFF", "-DWITH_SIMD=OFF",
                    "-DWITH_TURBOJPEG=OFF"], check=True)
    subprocess.run(["cmake", "--build", build, "--target", "jpeg-static",
                    "--parallel", str(jobs)], check=True)
    return build/"libjpeg.a"


def check_unit(name, original, native):
    # The standalone native encoder must retain all JPEG calls and free its
    # output locally. Omitting LIBJPEG_PRESENT silently loses the entire unit.
    if name == ENC:
        require("original encoder bridge", ELF in original, True)
        require("native allocator", "_free" in native, True)
    require("unexpected ELF bridge", ELF in native, False)
    require(name, native, original - {ELF})


def direct_frees(relocations):
    return sum("BR26" in line.split() and line.split()[-1] == "_free" for line in relocations)


def consumers(a, build):
    objects = sorted(a.onyx.glob("*.o"))
    require("Onyx2D object count", len(objects), 101)
    root = a.src/"darling-cocotron/Onyx2D"
    profile = measure.load("profile.json")
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src", "-DLIBJPEG_PRESENT=1"]
    flags += ["-I" + str(p) for p in (root, root/"include", root.parent,
                                     root.parent/"CoreText", build, a.jpeg/"src")]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")
    for name in (ENC, DEC):
        obj = a.work/(name + ".o")
        orig = a.onyx/obj.name
        cmd = measure.command(str(a.src), str(a.work), profile, None, "clang",
                              str(root/name), str(obj), flags)
        subprocess.run(cmd, check=True)
        check_unit(name, set(output("llvm-nm", "-ugj", orig)), set(output("llvm-nm", "-ugj", obj)))
        if name == ENC:
            counts = [direct_frees(output("llvm-objdump", "--macho", "--reloc", f))
                      for f in (orig, obj)]
            require("direct free calls", counts, [4, 5])
        objects[objects.index(orig)] = obj
    return objects


def run(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    require("libjpeg-turbo", output("git", "-C", a.jpeg, "rev-parse", "HEAD"), [REV])
    flat = a.onyx/"Onyx2D.flat"
    require("Onyx2D requests", digest(flat), ONYX)
    demand = set(flat.read_text().splitlines())
    names = {n for n in demand if n.startswith("_jpeg_")}
    require("JPEG count", len(names), 17)
    w = a.work
    w.mkdir()
    build = w/"build"
    lib = archive(a.src, a.jpeg, build, a.jobs)
    allow = w/"jpeg.txt"
    allow.write_text("".join(n + "\n" for n in sorted(names)))
    args = ["-dead_strip", "-exported_symbols_list", allow,
            *[arg for n in sorted(names) for arg in ("-u", n)], lib]
    info, exports, imports = diagnostic(w, JPEG, args, [], ("62", "62.4"))
    require("codec exports", exports, names)
    image = w/Path(JPEG).name
    requests = w/(image.name + ".flat")
    require("codec imports", digest(requests),
            "3893a7820e2096809f0ad4b7db899c776505819c690935280c29620ff954e9ab")
    verify(info, imports, requests.read_text().splitlines(), [])
    if a.sdk:
        image = w/(image.name + ".strict")
        subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
                        "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name",
                        JPEG, "-compatibility_version", "62", "-current_version", "62.4", *args,
                        "-Z", "-syslibroot", a.sdk, a.sdk/SYSTEM.lstrip("/"), "-o", image], check=True)
        bound = verify_strict(image, JPEG, {SYSTEM: 17}, names)
        require("strict names", sorted(n for n, _, _ in bound), sorted(n for n, _, _ in imports))
    info, _, binds = link(w, O2, consumers(a, build), [image], ("1", "1"))
    verify(info, binds, demand - {ELF}, [(JPEG, names, 17)], weak_flat={WEAK})
    print("Host only. 17 strong JPEG bindings. No remaining __elfcalls. Onyx2D strict link failed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "jpeg", "onyx", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--sdk", type=lambda p: Path(p).resolve())
    run(parser.parse_args())
