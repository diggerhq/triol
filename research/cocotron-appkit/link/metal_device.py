"""Host-only ARM64 Metal bindings for Ghostty and the Indium QuartzCore probe."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import QUARTZ, exports
from link.check import digest, measure, output, probe
from link.onyx import diagnostic, require

METAL = "/System/Library/Frameworks/Metal.framework/Versions/A/Metal"
VULKAN = "2cd90f9d20df57eac214c148f3aed885372ddcfe"


def run(src, metal, vulkan, base, thin, work):
    darling = src/"darling"
    root = metal/"src/Metal"
    indium = metal/"deps/indium"
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    for parent, sub, repo in [(darling, "src/external/metal", metal),
                              (darling, "src/external/libcxx", darling/"src/external/libcxx"),
                              (metal, "deps/mslc", metal/"deps/mslc"),
                              (metal, "deps/indium", indium)]:
        require(sub, output("git", "-C", repo, "rev-parse", "HEAD"),
                output("git", "-C", parent, "rev-parse", "HEAD:" + sub))
    require("Vulkan-Headers", output("git", "-C", vulkan, "rev-parse", "HEAD"), [VULKAN])
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    require("ordinal 19", probe.macho.read(arm)["dylibs"][18]["name"], METAL)
    demand = {n for n, o, weak in probe.chained(arm) if o == 19 and not weak}
    require("Ghostty Metal", len(demand), 7)
    lib = base/"libindium.dylib"
    original = base/"QuartzCore"
    require("Indium", digest(lib), "f59bea6b6970c1d9020526b55cf866b5cd8b01e849e67611f130950a4150befa")
    require("QuartzCore", digest(original), "c4326b5180324f08dfb1e10cad6d8fba8d394cb12bf6684abaebc421e7699463")
    work.mkdir()
    profile = measure.load("profile.json")
    flags = measure.header_map(str(src), str(work), profile)
    args = ["-DDARLING", "-DDARLING_METAL_ENABLED=1", "-std=gnu++17",
            "-isystem", str(darling/"src/external/libcxx/include")]
    for path in (root, metal/"deps/mslc/include", metal/"include",
                 metal/"private-include", indium/"include", indium/"private-include",
                 vulkan/"include", darling/"src/startup/mldr/elfcalls"):
        args.append("-I" + str(path))
    for path, label in [(src, "src"), (metal, "metal"), (vulkan, "vulkan"), (work, "work")]:
        args.append(f"-ffile-prefix-map={path}=/tirol-{label}")

    def compile_unit(path):
        obj = work/(path.name + ".o")
        subprocess.run(measure.command(str(src), str(work), profile, None, "clang",
                                       str(path), str(obj), args + flags), check=True)
        return obj
    units = sorted(root.glob("*.mm"))
    require("Metal units", len(units), 79)
    with ThreadPoolExecutor(6) as pool:
        objects = list(pool.map(compile_unit, units))
    _, public, binds = diagnostic(work, METAL, objects, [lib], ("1", "1"))
    require("missing Ghostty imports", demand - public, set())
    require("Indium bindings", len({n for n, o, w in binds if o == 1 and not w}), 26)
    require("Metal residual", digest(work/"Metal.flat"),
            "52e1a857d12f037f225df2df48e084a6752fd81c6b5d309aaf4be632d105aadf")
    require("compiler dependency", b"/usr/lib/darling/libmslc.dylib" in (work/"Metal").read_bytes(), True)
    (work/"Metal.inputs").write_text(shlex.join(map(str, objects + [lib])) + "\n")

    inputs = list(map(Path, shlex.split((base/"QuartzCore.inputs").read_text())))
    require("Indium inputs", inputs[-2:], [lib, base/"libindium_kit.dylib"])
    _, quartz, calls = diagnostic(work, QUARTZ, inputs[:-6], inputs[-6:] + [work/"Metal"], ("1.2", "1.11"))
    require("QuartzCore exports", quartz, exports(original))
    expected = {"_MTLCreateSystemDefaultDevice", "_OBJC_CLASS_$_MTLResidencySetDescriptor"}
    require("Metal bindings", {n for n, o, w in calls if o == 7 and not w}, expected)
    prior = {n for n, o, _ in probe.chained(original.read_bytes()) if o == -2}
    require("remaining", {n for n, o, _ in calls if o == -2}, prior - expected)

    control = work/"omit"
    control.mkdir()
    reduced = [obj for obj in objects if obj.name != "MTLDevice.mm.o"]
    _, partial, _ = diagnostic(control, METAL, reduced, [lib], ("1", "1"))
    require("device omission", demand - partial, {"_MTLCopyAllDevices", "_MTLCreateSystemDefaultDevice"})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "metal", "vulkan", "base", "thin", "work"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
