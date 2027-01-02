"""Produce an unsigned host comparison with the pinned Foundation load direction."""
import struct
import subprocess

from link.appkit import LAYOUT, digest, exports, output, probe, require
from link.strict import FD


def foundation_upward(data, *, first=True):
    """Only for the freshly linked, unsigned ARM64 layout experiment."""
    info = probe.macho.read(data)
    require("unsigned layout", (info["id"], info["subtype"], info["filetype"], info["signature"]),
            (LAYOUT, "arm64", "dylib", None))
    edges = [(i, d["kind"]) for i, d in enumerate(info["dylibs"]) if d["name"] == FD]
    require("Foundation load", [kind for _, kind in edges], ["load"])
    index = edges[0][0]
    if first:
        require("first dependency", index, 0)
    offset = 32
    for _ in range(struct.unpack_from("<I", data, 16)[0]):
        cmd, size = struct.unpack_from("<II", data, offset)
        if cmd == 0xc:  # LC_LOAD_DYLIB
            name = struct.unpack_from("<I", data, offset + 8)[0]
            if data[offset+name:offset+size].split(b"\0")[0] != FD.encode():
                offset += size
                continue
            result = data[:offset] + struct.pack("<I", 0x80000023) + data[offset+4:]
            info["dylibs"][index]["kind"] = "upward"
            require("only load direction changed", probe.macho.read(result), info)
            return result
        offset += size
    raise ValueError("missing Foundation command")


def compare(src, work, cmd, public, imports):
    cmake = src/"darling-cocotron/CoreAutoLayout/CMakeLists.txt"
    require("layout build recipe", digest(cmake),
            "180802b3215f345a1b3ebffe61efdab91b15db38b60d42c1cf122c8db3f8f3e7")
    # LLD 21 warns and ignores -upward_library. Build an independent
    # unsigned copy. Never change the signed strict baseline.
    normal = work/"CoreAutoLayout.unsigned"
    flags = list(cmd)
    flags[flags.index("-adhoc_codesign")] = "-no_adhoc_codesign"
    flags[-1] = normal
    subprocess.run(flags, check=True)
    upward = work/"CoreAutoLayout.upward"
    upward.write_bytes(foundation_upward(normal.read_bytes()))
    for image in (normal, upward):
        require("layout exports", exports(image), public)
        require("layout bindings", probe.chained(image.read_bytes()), imports)
        print(image.name, digest(image))


def check_pair(normal, upward):
    """Only the Foundation load command may differ between fresh ld64 links."""
    require("only Foundation direction changed", foundation_upward(normal, first=False) == upward, True)


def link_pair(ld64, sdk, units, paths, strict, public):
    """Use I02's cctools linker directly, with no post-link edits."""
    args = [ld64, "-arch", "arm64", "-platform_version", "macos", "11.0", "11.0",
            "-dylib", "-no_uuid", "-install_name", LAYOUT, "-compatibility_version", "1",
            "-current_version", "1", *units, "-syslibroot", sdk, "-Z"]
    normal = strict.with_suffix(".ld64")
    upward = strict.with_suffix(".ld64-upward")
    for image, flags in [(normal, []), (upward, ["-upward_library"])]:
        subprocess.run([*args, *flags, *paths, "-o", image], check=True)
    check_pair(normal.read_bytes(), upward.read_bytes())
    rows = sorted(output("llvm-nm", "-um", strict))
    require("strict undefined rows", len(rows), 73)
    for image in (normal, upward):
        require("ld64 exports", exports(image), public)
        require("ld64 undefined rows", sorted(output("llvm-nm", "-um", image)), rows)
        print(image.name, digest(image))
