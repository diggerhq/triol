"""Select Cocotron's native font paths for in-process ARM64 providers."""
import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.engines import FT
from link.fontconfig import FC
from link.gif import GIF
from link.jpeg import ELF, JPEG, WEAK
from link.onyx import O2, ONYX, digest, link, measure, output, probe, require, verify
from link.png import PNG, Z, consumer_objects
from link.profiles import COLOR
from link.strict import CF, FD, OBJC, SYSTEM, verify as strict_verify
from link.tiff import TIFF, UNIT as TIFF_UNIT

UNIT = "O2Font_freetype.m"
SOURCE = "3d8fa446aeaf1c2aecc6c509b0f9274b5b35c191910349ae717c06b8fbe78119"
COUNTS = {JPEG: 17, PNG: 39, Z: 5, GIF: 4, TIFF: 16, FT: 46, FC: 35,
          COLOR: 4, FD: 43, CF: 49, OBJC: 19, SYSTEM: 66}


def check_unit(original, native):
    removed = {WEAK, "_strncmp"}
    require("original font path calls", removed - original, set())
    require("native font calls", native, original - removed)


def compile_font(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling-cocotron/Onyx2D"
    source = root/UNIT
    require("pinned path selection", digest(source), SOURCE)
    # Only this guard selects host path translation. Keep the independent
    # DARLING font registration and lookup code enabled in the same unit.
    lines = source.read_bytes().splitlines(keepends=True)
    require("path guard", lines[239], b"#ifdef DARLING\n")
    lines[239] = b"#if 0\n"
    scratch = a.work/UNIT
    scratch.write_bytes(b"".join(lines))
    profile = measure.load("profile.json")
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src",
             f"-ffile-prefix-map={a.work}=/tirol-src/darling-cocotron/Onyx2D", "-DDARLING"]
    flags += ["-I" + str(p) for p in (root, root/"include", root.parent,
                                     root.parent/"CoreText", a.ft_include, a.fc_include)]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    obj = a.work/(UNIT + ".o")
    subprocess.run(measure.command(str(a.src), str(a.work), profile, None, "clang",
                                   str(scratch), str(obj), flags), check=True)
    check_unit(set(output("llvm-nm", "-ugj", a.onyx/obj.name)), set(output("llvm-nm", "-ugj", obj)))
    return obj


def check_provider(binds):
    if not binds or any(o <= 0 or weak for _, o, weak in binds):
        raise ValueError("expected a strict provider with strong chained imports")


def strict(a, obj, demand, public):
    sdk, jpeg, gif, tiff, *providers = a.strict
    objects = consumer_objects(a.onyx, jpeg, gif)
    replacements = {obj.name: obj, TIFF_UNIT + ".o": tiff/(TIFF_UNIT + ".o")}
    require("replacement slots", set(replacements) - {p.name for p in objects}, set())
    objects = [replacements.get(p.name, p) for p in objects]
    paths = []
    for name in COUNTS:
        if name in (Z, FD, CF, OBJC, SYSTEM):
            paths.append(sdk/name.lstrip("/"))
        else:
            path = providers.pop(0)
            data = path.read_bytes()
            require("provider", probe.macho.read(data)["id"], name)
            check_provider(probe.chained(data))
            paths.append(path)
    image = a.work/"Onyx2D.strict"
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
                    "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name",
                    O2, "-compatibility_version", "1", "-current_version", "1",
                    *objects, "-Z", "-syslibroot", sdk, *paths, "-o", image], check=True)
    binds = strict_verify(image, O2, COUNTS, public)
    require("all native imports", sorted(n for n, _, _ in binds), sorted(demand - {ELF}))
    actual = {line.split()[1] for line in output("llvm-objdump", "--macho", "--exports-trie", image)
              if line.startswith("0x")}
    require("native exports", actual, public)


def run(a):
    flat = a.onyx/"Onyx2D.flat"
    require("pinned Onyx2D imports", digest(flat), ONYX)
    demand = set(flat.read_text().splitlines()) - {WEAK}
    a.work.mkdir()
    obj = compile_font(a)
    objects = [obj if p.name == obj.name else p for p in sorted(a.onyx.glob("*.o"))]
    require("object selection", (len(objects), objects.count(obj)), (101, 1))
    info, public, binds = link(a.work, O2, objects, [], ("1", "1"))
    verify(info, binds, demand, [])
    if a.strict:
        strict(a, obj, demand, public)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "onyx", "ft_include", "fc_include", "work"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    parser.add_argument("--strict", nargs=11, type=lambda p: Path(p).resolve(),
                        metavar=("SDK", "JPEG_DIR", "GIF_DIR", "TIFF_DIR", "JPEG", "PNG",
                                 "GIF", "TIFF", "FT", "FC", "COLOR"))
    run(parser.parse_args())
