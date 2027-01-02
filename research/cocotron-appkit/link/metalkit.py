"""Compile enabled MTKView for the two pinned Ghostty MetalKit references."""
import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.corevideo import LD, check
from link.check import AK, digest, measure, output, probe
from link.strict import CF, FD, OBJC, SYSTEM
from link.graphics import CG
from link.appkit import QUARTZ, exports
from link.metal_device import METAL

KIT = "/System/Library/Frameworks/MetalKit.framework/Versions/A/MetalKit"
API = {"_OBJC_CLASS_$_MTKView", "_OBJC_METACLASS_$_MTKView"}
require = probe.require_equal


def build(src, work, ghostty, sdk):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", src/name, "rev-parse", "HEAD"), [pin["rev"]])
    require("Ghostty", digest(ghostty), probe.PIN["sha256"])
    arm = ghostty.read_bytes()
    require("ordinal 20", probe.macho.read(arm)["dylibs"][19]["name"], KIT)
    require("MetalKit demand", sorted((n, w) for n, i, w in probe.chained(arm) if i == 20),
            sorted((n, False) for n in API))
    darling = src/"darling"
    metal = darling/"src/external/metal"
    require("Metal", output("git", "-C", metal, "rev-parse", "HEAD"),
            output("git", "-C", darling, "rev-parse", "HEAD:src/external/metal"))
    source = metal/"src/MetalKit/MTKView.m"
    require("MTKView", digest(source),
            "4f575d8d5d2de799d6056607262bcf9c6c97be17ba9e566c125751c1fe577e01")
    work.mkdir()
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    headers = measure.header_map(str(src), str(work), profile)
    frameworks = darling/"Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/System/Library/Frameworks"
    flags = ["-DDARLING", "-DDARLING_METAL_ENABLED=1", "-I" + str(metal/"include"),
             "-I" + str(metal/"private-include"), "-F", str(frameworks/"CoreServices.framework/Frameworks"),
             f"-ffile-prefix-map={src}=/tirol-src", f"-ffile-prefix-map={work}=/tirol-work"]
    for path in (source, Path(__file__).with_name("metal_view.m")):
        subprocess.run(measure.command(str(src), str(work), profile, None, "clang",
                                       str(path), str(work/(path.stem + ".o")), flags + headers),
                       check=True)
    obj = work/"MTKView.o"
    client = work/"metal_view.o"
    require("class definitions", set(output("llvm-nm", "-gjU", obj)) & API, API)
    require("subclass imports", set(output("llvm-nm", "-uj", client)) & API, API)
    (work/"exports").write_text("".join(n + "\n" for n in sorted(API)))
    provider = LD + ["-dylib", "-install_name", KIT, "-compatibility_version", "1",
                     "-current_version", "113", "-dead_strip", "-exported_symbols_list",
                     work/"exports", obj]
    negative = subprocess.run(provider + ["-o", work/"without-providers"],
                              capture_output=True, text=True)
    missing = {line.split()[-1] for line in negative.stderr.splitlines() if "undefined symbol:" in line}
    required = {"_OBJC_CLASS_$_" + n for n in ("NSView", "CAMetalLayer", "MTLTextureDescriptor",
                                                "MTLRenderPassDescriptor", "MTLResidencySetDescriptor")}
    if not negative.returncode or not required <= missing:
        raise ValueError("unexpected provider-free link: " + negative.stderr)
    print("MTKView class and metaclass compiled,", len(missing), "external symbols before linking")
    if sdk is None:
        return
    deps = [AK, QUARTZ, METAL, CG, FD, CF, OBJC, SYSTEM]
    kit = work/"MetalKit"
    subprocess.run(provider + ["-syslibroot", sdk] + [sdk/n.lstrip("/") for n in deps] +
                   ["-o", kit], check=True)
    check(kit, deps)
    require("install name", probe.macho.read(kit.read_bytes())["id"], KIT)
    require("exports", exports(kit), API)
    exe = work/"client"
    subprocess.run(LD + ["-syslibroot", sdk, "-pagezero_size", "0x4000", client, kit,
                         sdk/FD[1:], sdk/CF[1:], sdk/OBJC[1:], sdk/SYSTEM[1:], "-o", exe], check=True)
    imports = check(exe, [KIT, FD, CF, OBJC, SYSTEM])
    require("client bindings", {n for n, i, _ in imports if i == 1}, API)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "work", "ghostty"):
        parser.add_argument(arg, type=lambda x: Path(x).resolve())
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--sdk", type=lambda x: Path(x).resolve())
    mode.add_argument("--compile-only", action="store_const", dest="sdk", const=None)
    build(**vars(parser.parse_args()))
