"""Build standalone CPU presentation and IOSurface clients against retained images."""
import argparse
from pathlib import Path
import subprocess
import sys

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[1]))
from link.corevideo import LD, check
from link.check import digest, measure, output, probe
from link.strict import CF, FD, OBJC, SYSTEM
from link.graphics import CG
from link.appkit import QUARTZ
from link.metal_device import METAL
from link.surface import INSTALL as SURFACE

require = probe.require_equal


def build(src, work, sdk, enumerate_devices=False, dependencies=False):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    darling = src/"darling"
    metal = darling/"src/external/metal"
    require("Metal", output("git", "-C", metal, "rev-parse", "HEAD"),
            output("git", "-C", darling, "rev-parse", "HEAD:src/external/metal"))
    if sdk:
        for path, expected in [(METAL, "29d060c0"), (QUARTZ, "4ee7fb27"), (SURFACE, "71ad90cb")]:
            require(path, digest(sdk/path[1:])[:8], expected)
    work.mkdir()
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    headers = measure.header_map(str(src), str(work), profile)
    flags = ["-DDARLING", "-DDARLING_METAL_ENABLED=1", "-I" + str(metal/"include"),
             "-I" + str(darling/"src/frameworks/IOSurface/include")]
    metal_bindings = ["_MTLCreateSystemDefaultDevice", "_OBJC_CLASS_$_CAMetalLayer",
                      "_CGDataProviderCopyData"]
    clients = [
        ("surface", [SURFACE], ["_IOSurfaceCreate"]),
        ("metal", [METAL, QUARTZ, CG], metal_bindings),
    ]
    if enumerate_devices:
        clients.append(("metal-enumerate", [METAL, QUARTZ, CG], metal_bindings))
    if dependencies:
        clients.append(("metal-dependencies", [METAL, QUARTZ, CG], metal_bindings))
    loader = {"_dlopen", "_dlsym", "_dlerror", "_dlclose"}
    for name, deps, bindings in clients:
        enumeration = name == "metal-enumerate"
        diagnostic = name == "metal-dependencies"
        source = "surface.m" if name == "surface" else "metal.m"
        options = ["-DTIROL_ENUMERATE_METAL"] if enumeration else []
        if diagnostic:
            options.append("-DTIROL_METAL_DEPENDENCIES")
        obj = work/(name + ".o")
        subprocess.run(measure.command(str(src), str(work), profile, None, "clang",
                                       str(here/source), str(obj), flags + options + headers), check=True)
        undefined = set(output("llvm-nm", "-uj", obj))
        require(name, set(bindings) - undefined, set())
        require(name, "_MTLCopyAllDevices" in undefined, enumeration)
        require(name, undefined & loader, loader if diagnostic else set())
        if diagnostic:
            control = set(output("llvm-nm", "-uj", work/"metal.o"))
            require("lost Metal control imports", control - undefined, set())
        print(obj, digest(obj))
        if sdk:
            exe = work/name
            deps += [FD, CF, OBJC, SYSTEM]
            inputs = [sdk/path[1:] for path in deps]
            for path in inputs:
                print(path, digest(path))
            subprocess.run(LD + ["-syslibroot", sdk, "-pagezero_size", "0x4000", obj,
                                 *inputs, "-o", exe], check=True)
            imports = check(exe, deps)
            require(name, [(i, weak) for n, i, weak in imports if n == "_MTLCopyAllDevices"],
                    [(1, False)] if enumeration else [])
            if diagnostic:
                require(name, {n for n, i, weak in imports if deps[i-1] == SYSTEM and not weak}
                        & loader, loader)
            for ordinal, symbol in enumerate(bindings, 1):
                require(symbol, (symbol, ordinal, False) in imports, True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--enumerate-devices", action="store_true",
                        help="also build metal-enumerate alongside the original control")
    parser.add_argument("--dependencies", action="store_true",
                        help="also build metal-dependencies for an independent loader check")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--sdk", type=lambda p: Path(p).resolve())
    mode.add_argument("--compile-only", action="store_const", dest="sdk", const=None)
    build(**vars(parser.parse_args()))
