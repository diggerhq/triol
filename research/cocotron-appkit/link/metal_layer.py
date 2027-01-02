"""Measure the Metal-enabled QuartzCore dependency cost against unchanged Ghostty."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import QUARTZ, exports, sources
from link.check import digest, measure, output, probe
from link.onyx import diagnostic, require

LAYER = "_OBJC_CLASS_$_CAMetalLayer"
VULKAN = "2cd90f9d20df57eac214c148f3aed885372ddcfe"


def run(src, metal, vulkan, base, thin, work):
    darling = src/"darling"
    root = src/"darling-cocotron/QuartzCore"
    indium = metal/"deps/indium"
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    for parent, sub, repo in [(darling, "src/external/metal", metal),
                              (darling, "src/external/libcxx", darling/"src/external/libcxx"),
                              (metal, "deps/indium", indium)]:
        require(sub, output("git", "-C", repo, "rev-parse", "HEAD"),
                output("git", "-C", parent, "rev-parse", "HEAD:" + sub))
    require("Vulkan-Headers", output("git", "-C", vulkan, "rev-parse", "HEAD"), [VULKAN])
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    require("ordinal 21", probe.macho.read(arm)["dylibs"][20]["name"], QUARTZ)
    demand = {n for n, o, weak in probe.chained(arm) if o == 21 and not weak}
    require("required QuartzCore names", len(demand), 8)
    original = base/"QuartzCore"
    require("ImageIO baseline", digest(original),
            "1f5628405fc94a5f6e0bdc39de6459bd6f129e9d684f4ed033dd25a9c0f6ebce")
    before = exports(original)
    require("missing before", demand - before, {LAYER})
    prior = {n for n, o, _ in probe.chained(original.read_bytes()) if o == -2}
    inputs = list(map(Path, shlex.split((base/"QuartzCore.inputs").read_text())))
    require("baseline units", inputs[:-4], sorted(base/"obj/QuartzCore"/(p.name+".o")
                                                 for p in sources(root)))
    require("providers", [p.name for p in inputs[-4:]],
            ["CoreGraphics", "CoreText", "Onyx2D", "ImageIO"])

    work.mkdir()
    profile = measure.load("profile.json")
    flags = measure.header_map(str(src), str(work), profile)
    (work/"objc4-include").mkdir()
    (work/"objc4-include/objc").symlink_to(src/"objc4/runtime")
    args = ["-DDARLING", "-DDARLING_METAL_ENABLED=1", "-std=gnu++17",
            "-isystem", str(darling/"src/external/libcxx/include")]
    for path in (root, root/"include", root/"private-include", metal/"include",
                 metal/"private-include", indium/"include", indium/"private-include",
                 vulkan/"include", darling/"src/startup/mldr/elfcalls"):
        args.append("-I" + str(path))
    for path, label in [(src, "src"), (metal, "metal"), (vulkan, "vulkan"), (work, "work")]:
        args.append(f"-ffile-prefix-map={path}=/tirol-{label}")

    def compile_unit(path):
        p = profile
        if path.suffix == ".cpp":
            p = dict(profile, appkit=dict(profile["appkit"], prefix=[]))
        obj = work/(path.name + ".o")
        subprocess.run(measure.command(str(src), str(work), p, None, "clang",
                                       str(path), str(obj), args + flags), check=True)
        return obj

    units = sorted(root.glob("CAMetal*.mm")) + [root/"CAMetalPresentationScheduler.cpp"]
    require("Metal unit count", len(units), 7)
    with ThreadPoolExecutor(4) as pool:
        objects = inputs[:-4] + sorted(pool.map(compile_unit, units))
    _, public, binds = diagnostic(work, QUARTZ, objects, inputs[-4:], ("1.2", "1.11"))
    require("lost exports", before - public, set())
    require("missing after", demand - public, set())
    remaining = {n for n, o, _ in binds if o == -2}
    require("resolved locally", prior - remaining, {LAYER})
    require("Indium imports", sum("Indium" in n for n in remaining), 74)
    require("Metal device", "_MTLCreateSystemDefaultDevice" in remaining, True)
    require("host EGL dependency", b"/usr/lib/native/libEGL.dylib" in (work/"QuartzCore").read_bytes(), True)
    require("residual", digest(work/"QuartzCore.flat"),
            "332a8491c5875a16f07fffad5897fb9e2527fbb0f34fe049ca5400659943525c")
    (work/"QuartzCore.inputs").write_text(shlex.join(map(str, objects + inputs[-4:])) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "metal", "vulkan", "base", "thin", "work"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
