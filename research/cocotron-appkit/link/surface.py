"""Link a CPU-only IOSurface experiment against the unchanged Ghostty import list."""
import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.onyx import CG, GRAPHICS, link, diagnostic, require, digest, measure, output, probe

INSTALL = "/System/Library/Frameworks/IOSurface.framework/Versions/A/IOSurface"
NAMES = set("""_IOSurfaceCreate _IOSurfaceCreateMachPort _IOSurfaceLookupFromMachPort
_IOSurfaceIncrementUseCount _IOSurfaceDecrementUseCount _IOSurfaceIsInUse _IOSurfaceGetWidth
_IOSurfaceGetHeight _IOSurfaceGetSeed _IOSurfaceGetTypeID _IOSurfaceGetPixelFormat
__IOSurfaceGPUDidWrite __IOSurfaceGPUDidWriteMemory __IOSurfaceGetDMABuf
__IOSurfaceIsShared __IOSurfaceSetGPUCallbacks
_IOSurfaceLock _IOSurfaceUnlock __IOSurfaceHasPendingGPUWrite _IOSurfaceSetPurgeable
_IOSurfaceSetValue _IOSurfaceCopyValue _IOSurfaceGetBytesPerRow _IOSurfaceGetBaseAddress
_kIOSurfaceWidth _kIOSurfaceHeight _kIOSurfaceBytesPerRow _kIOSurfaceBytesPerElement
_IOSurfaceAlignProperty _IOSurfaceGetAllocSize _IOSurfaceGetBaseAddressOfPlane
_IOSurfaceGetPlaneCount _IOSurfaceGetWidthOfPlane _IOSurfaceGetHeightOfPlane
_IOSurfaceGetBytesPerElementOfPlane _IOSurfaceGetBytesPerRowOfPlane _IOSurfaceGetUseCount _kIOSurfaceAllocSize
_kIOSurfacePlaneBytesPerElement _kIOSurfacePlaneBytesPerRow _kIOSurfacePlaneHeight
_kIOSurfacePlaneInfo _kIOSurfacePlaneOffset _kIOSurfacePlaneSize _kIOSurfacePlaneWidth
_kIOSurfacePixelFormat _kIOSurfaceColorSpace""".split())


def run(src, thin, work, graphics=None):
    require("Ghostty", digest(thin), probe.PIN["sha256"])
    data = thin.read_bytes()
    require("ordinal 18", probe.macho.read(data)["dylibs"][17]["name"], INSTALL)
    demand = {n for n, o, w in probe.chained(data) if o == 18 and not w}
    require("required names", len(demand), 10)
    dar = src/"darling"
    require("Darling", output("git", "-C", dar, "rev-parse", "HEAD"),
            [measure.load("pins.json")["darling"]["rev"]])
    root = dar/"src/frameworks/IOSurface"
    work.mkdir()
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    headers = measure.header_map(str(src), str(work), profile)
    flags = ["-DDARLING", "-I" + str(root/"include"), f"-ffile-prefix-map={src}=/src"]
    objects = []
    for path in (root/"src/api.m", root/"src/constants.m", Path(__file__).with_suffix(".m")):
        obj = work/(path.name + ".o")
        cmd = measure.command(str(src), str(work), profile, None, "clang",
                              str(path), str(obj), flags + headers)
        subprocess.run(cmd, check=True)
        objects.append(obj)
    api = work/"IOSurface.api"
    api.write_text("\n".join(sorted(NAMES)) + "\n")
    _, public, binds = diagnostic(work, INSTALL, objects,
                                  ["-dead_strip", "-exported_symbols_list", api], ("1", "1"))
    require("public API", public, NAMES)
    require("Ghostty gaps", demand - public, set())
    require("surface imports", digest(work/"IOSurface.flat"),
            "3d963685d3518906841370191e582450ee08a35556fd182620b4df5923c7ff64")
    require("strong imports", {(o, weak) for _, o, weak in binds}, {(-2, False)})

    if graphics:
        flat = graphics/"CoreGraphics.flat"
        require("graphics requests", digest(flat), GRAPHICS)
        needed = {n for n in flat.read_text().splitlines() if "IOSurface" in n}
        require("graphics demand", len(needed), 27)
        units = sorted(graphics.rglob("*.o"))
        require("graphics objects", len(units), 79)
        info, _, imports = link(work, CG, units, [work/"IOSurface"], ("64", "1070.22"))
        require("library order", [d["name"] for d in info["dylibs"]], [INSTALL])
        require("surface bindings", sorted(b for b in imports if "IOSurface" in b[0]),
                sorted((n, 1, False) for n in needed))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "thin", "work"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    parser.add_argument("--graphics", type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
