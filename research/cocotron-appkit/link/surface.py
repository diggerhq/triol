"""Link a CPU-only IOSurface experiment against the unchanged Ghostty import list."""
import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.onyx import diagnostic, require, digest, measure, output, probe

INSTALL = "/System/Library/Frameworks/IOSurface.framework/Versions/A/IOSurface"
NAMES = set("""_IOSurfaceCreate _IOSurfaceCreateMachPort _IOSurfaceLookupFromMachPort
_IOSurfaceIncrementUseCount _IOSurfaceDecrementUseCount _IOSurfaceIsInUse _IOSurfaceGetWidth
_IOSurfaceGetHeight _IOSurfaceGetSeed _IOSurfaceGetTypeID _IOSurfaceGetPixelFormat
_IOSurfaceLock _IOSurfaceUnlock __IOSurfaceHasPendingGPUWrite _IOSurfaceSetPurgeable
_IOSurfaceSetValue _IOSurfaceCopyValue _IOSurfaceGetBytesPerRow _IOSurfaceGetBaseAddress
_kIOSurfaceWidth _kIOSurfaceHeight _kIOSurfaceBytesPerRow _kIOSurfaceBytesPerElement
_kIOSurfacePixelFormat _kIOSurfaceColorSpace""".split())


def run(src, thin, work):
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
            "acf0a9391ca3d9da7e6bca3adfebbb3485f38d694acdfc3ca44fbe5fa4fd5888")
    require("strong imports", {(o, weak) for _, o, weak in binds}, {(-2, False)})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "thin", "work"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
