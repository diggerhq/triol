"""Host-only ARM64 giflib decoder bindings for the Onyx2D diagnostic."""
import argparse
from pathlib import Path
import subprocess
import sys
import tarfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.onyx import O2, ONYX, diagnostic, digest, link, measure, output, require, verify
from link.strict import SYSTEM, verify as verify_strict

ARCHIVE = "b65b66b99f0424b93525f987386f22fc5efb9da2bfc92ad4a532249aaffbab0e"
GIF = "/usr/lib/libgif.7.dylib"
NAMES = {"_DGifOpen", "_DGifSlurp", "_DGifSavedExtensionToGCB", "_DGifCloseFile"}
WEAK = "___darling_vchroot_expand"
UNITS = ("dgif_lib.c", "gifalloc.c", "openbsd-reallocarray.c")


def unpack(path, work):
    require("giflib 6.1.3", digest(path), ARCHIVE)
    # Extract only the pinned decoder sources and their headers.
    with tarfile.open(path, "r:gz") as archive:
        for name in (*UNITS, "gif_lib.h", "gif_lib_private.h", "gif_hash.h"):
            member = archive.getmember("giflib-6.1.3/" + name)
            require(name, member.isfile(), True)
            (work/name).write_bytes(archive.extractfile(member).read())


def codec(d, w):
    sdk = d/"Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    cc = ["clang", "-target", "arm64-apple-macos11", "-nostdinc", "-fblocks",
          "-isystem", output("clang", "-print-resource-dir")[0] + "/include",
          "-isystem", sdk/"usr/include", "-isystem", d/"src/include", "-O2"]
    allow = w/"gif.txt"
    allow.write_text("".join(n + "\n" for n in sorted(NAMES)))
    args = ["-dead_strip", "-exported_symbols_list", allow]
    for unit in UNITS:
        obj = w/(unit + ".o")
        subprocess.run([*cc, "-c", w/unit, "-o", obj], check=True)
        args.append(obj)
    return args


def consumer(a):
    objects = sorted(a.onyx.glob("*.o"))
    require("Onyx2D objects", len(objects), 101)
    # Recompile the reader against the exact decoder header, including the
    # callback signature and the structure layouts accessed by Objective-C.
    root = a.src/"darling-cocotron/Onyx2D"
    profile = measure.load("profile.json")
    flags = ["-DDARLING", f"-ffile-prefix-map={a.src}=/tirol-src"]
    flags += ["-I" + str(p) for p in (root, root/"include", root.parent, root.parent/"CoreText", a.work)]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")
    obj = a.work/"O2ImageSource_GIF.m.o"
    cmd = measure.command(str(a.src), str(a.work), profile, None, "clang",
                          str(root/"O2ImageSource_GIF.m"), str(obj), flags)
    subprocess.run(cmd, check=True)
    original = a.onyx/obj.name
    require("GIF reader imports", sorted(output("llvm-nm", "-ugj", obj)),
            sorted(output("llvm-nm", "-ugj", original)))
    objects[objects.index(original)] = obj
    return objects


def check_onyx(info, binds, demand):
    require("decoder requests", {n for n in demand if n.startswith("_DGif")}, NAMES)
    verify(info, binds, demand, [(GIF, NAMES, 4)], weak_flat={WEAK})


def run(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    flat = a.onyx/"Onyx2D.flat"
    require("Onyx2D requests", digest(flat), ONYX)
    w = a.work
    w.mkdir()
    unpack(a.archive, w)
    exe = w/"gif_check"
    subprocess.run(["cc", "-I", w, Path(__file__).with_name("gif_check.c"),
                    *[w/u for u in UNITS], "-o", exe], check=True)
    subprocess.run([exe], check=True)

    args = codec(a.src/"darling", w)
    info, exports, imports = diagnostic(w, GIF, args, [], ("7", "7.2"))
    require("decoder exports", exports, NAMES)
    image = w/Path(GIF).name
    requests = w/(image.name + ".flat")
    require("decoder imports", digest(requests),
            "7c74eba6f122927379e4c343ef8c8c50b956d9d36c7bd4b758f6d4486890f153")
    verify(info, imports, requests.read_text().splitlines(), [])
    if a.sdk:
        image = w/(image.name + ".strict")
        subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
                        "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name",
                        GIF, "-compatibility_version", "7", "-current_version", "7.2", *args,
                        "-Z", "-syslibroot", a.sdk, a.sdk/SYSTEM.lstrip("/"), "-o", image], check=True)
        bound = verify_strict(image, GIF, {SYSTEM: 9}, NAMES)
        require("strict requests", sorted(n for n, _, _ in bound), sorted(n for n, _, _ in imports))
    info, _, binds = link(w, O2, consumer(a), [image], ("1", "1"))
    check_onyx(info, binds, set(flat.read_text().splitlines()))
    print("Host decoder passed. ARM64 Onyx2D binds all four GIF calls. Strict Onyx2D link failed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "archive", "onyx", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--sdk", type=lambda p: Path(p).resolve())
    run(parser.parse_args())
