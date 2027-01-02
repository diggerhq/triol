"""Host-only ARM64 Indium providers for the Metal-enabled QuartzCore probe."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
from pathlib import Path
import re
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import QUARTZ, exports
from link.check import digest, measure, output, probe
from link.onyx import diagnostic, require


def record_id(root, work):
    # Match the pinned translator-id.cmake input format for this scratch profile.
    data = "LLVM 21.1.8\nflags arm64-apple-macos11 DARLING c++17 O0\n"
    for file in ("src/indium/translation-record.cpp", "private-include/indium/translation-record.private.hpp"):
        path = root/file
        data += f"{path.name} {digest(path)}\n"
    key = hashlib.sha256(data.encode()).hexdigest()
    (work/"record-id.hpp").write_text(f'#pragma once\n#define INDIUM_RECORD_ID "{key}"\n')


def build(src, root, vk, work):
    dar = src/"darling"
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    require("libcxx", output("git", "-C", dar/"src/external/libcxx", "rev-parse", "HEAD"),
            output("git", "-C", dar, "rev-parse", "HEAD:src/external/libcxx"))
    require("Indium", output("git", "-C", root, "rev-parse", "HEAD"),
            ["27ca5c6ce766a32d1ec32c130eda2654a2be89e5"])
    require("Vulkan-Headers", output("git", "-C", vk, "rev-parse", "HEAD"),
            ["2cd90f9d20df57eac214c148f3aed885372ddcfe"])
    block = (root/"CMakeLists.txt").read_text().split("set(indium_sources", 1)[1].split(")", 1)[0]
    units = re.findall(r"^\s*(src/indium/[-\w]+\.cpp)$", block, re.M)
    require("Indium units", (len(units), len(set(units))), (49, 49))
    record_id(root, work)
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = ["-DDARLING", "-std=c++17", "-isystem", str(dar/"src/external/libcxx/include")]
    flags += ["-I" + str(p) for p in (root/"include", root/"private-include", vk/"include",
                                      dar/"src/startup/mldr/elfcalls", work)]
    flags += [f"-ffile-prefix-map={p}=/tirol-{label}" for p, label in
              [(root, "indium"), (src, "src"), (vk, "vk"), (work, "work")]]
    flags += measure.header_map(str(src), str(work), profile)
    (work/"objc4-include").mkdir()
    (work/"objc4-include/objc").symlink_to(src/"objc4/runtime")

    def compile_one(rel):
        path = root/rel
        obj = work/(path.name + ".o")
        subprocess.run(measure.command(str(src), str(work), profile, None,
                                       "clang", str(path), str(obj), flags), check=True)
        return obj

    with ThreadPoolExecutor(8) as pool:
        return sorted(pool.map(compile_one, units)), compile_one("src/indium-kit/layer.cpp")


def run(src, indium, vulkan, base, work):
    original = base/"QuartzCore"
    require("Metal layer", digest(original),
            "3e86c795a53af29cb1411946f667b0313d1d1a16bf5f357274aa109b87ac95a9")
    inputs = list(map(Path, shlex.split((base/"QuartzCore.inputs").read_text())))
    require("input count", len(inputs), 61)
    work.mkdir()
    objects, layer = build(src, indium, vulkan, work)

    def link(name, units, deps, residual):
        install = QUARTZ if name == "QuartzCore" else "/usr/lib/darling/" + name
        version = ("1.2", "1.11") if install == QUARTZ else ("1", "1")
        _, public, binds = diagnostic(work, install, units, deps, version)
        require(name, digest(work/(name + ".flat")), residual)
        (work/(name + ".inputs")).write_text(shlex.join(map(str, units + deps)) + "\n")
        return public, binds

    lib = work/"libindium.dylib"
    kit = work/"libindium_kit.dylib"
    symbols, imports = link(lib.name, objects, [],
                            "ebff97c977bcb06823e475d0fc570c8032ef8b61f9aa8e76bc2ddfe8c03a2d90")
    require("host loader", ("__elfcalls", -2, False) in imports, True)
    require("Vulkan soname", b"libvulkan.so.1" in lib.read_bytes(), True)
    require("shader translator", sum("Iridium" in n and o == -2 for n, o, _ in imports), 52)
    surfaces, calls = link(kit.name, [layer], [lib],
                           "6e7057cff867f31e2d999991b669233e65fdf9cfc0d378d7eaa7c2a23afb28d6")
    require("kit to Indium", len({n for n, o, _ in calls if o == 1} & symbols), 74)
    public, binds = link("QuartzCore", inputs[:-4], inputs[-4:] + [lib, kit],
                         "6eac89c8ffe079c9e3e57a9cc1760c0cbd98885aae1bc8429ab6bd8c8d24d6b7")
    require("QuartzCore exports", public, exports(original))
    prior = {n for n, o, _ in probe.chained(original.read_bytes()) if o == -2}
    for ordinal, provider, count in [(5, symbols, 69), (6, surfaces, 5)]:
        expected = prior & provider
        require("provider count", len(expected), count)
        require("direct bindings", {n for n, o, weak in binds if o == ordinal and not weak}, expected)
        prior -= expected
    require("remaining imports", {n for n, o, _ in binds if o == -2}, prior)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "indium", "vulkan", "base", "work"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
