"""Produce an unsigned host comparison with the pinned Foundation load direction."""
import struct
import subprocess

from link.appkit import LAYOUT, digest, exports, probe, require
from link.strict import FD


def foundation_upward(data):
    """Only for the freshly linked, unsigned ARM64 layout experiment."""
    info = probe.macho.read(data)
    require("unsigned layout", (info["id"], info["subtype"], info["filetype"], info["signature"]),
            (LAYOUT, "arm64", "dylib", None))
    edges = [(i, d["kind"]) for i, d in enumerate(info["dylibs"]) if d["name"] == FD]
    require("Foundation load", edges, [(0, "load")])
    offset = 32
    for _ in range(struct.unpack_from("<I", data, 16)[0]):
        cmd, size = struct.unpack_from("<II", data, offset)
        if cmd == 0xc:  # LC_LOAD_DYLIB
            name = struct.unpack_from("<I", data, offset + 8)[0]
            require("first normal load", data[offset+name:offset+size].split(b"\0")[0], FD.encode())
            result = data[:offset] + struct.pack("<I", 0x80000023) + data[offset+4:]
            info["dylibs"][0]["kind"] = "upward"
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
