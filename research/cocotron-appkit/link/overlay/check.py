# SPDX-License-Identifier: Apache-2.0
"""Check the two strong Swift AppKit imports in the pinned Ghostty release."""
import argparse
import hashlib
from pathlib import Path
import struct
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import AK, UI, digest, output, probe
from link.appkit import LAYOUT, COLLECTION

LIB = "/usr/lib/swift/libswiftAppKit.dylib"
LAUNCH = "_$s6AppKit17NSApplicationMainys5Int32VAD_SpySpys4Int8VGSgGtF"
BELL = "_$sSo7NSSoundC6AppKitE4beepyyFZ"
require = probe.require_equal


def build(kit, work):
    # ld64 follows re-exports when it reads either diagnostic AppKit build.
    for install in (UI, LAYOUT, COLLECTION):
        source = kit/Path(install).name
        if source.is_file():
            target = work/"sdk"/install.lstrip("/")
            target.parent.mkdir(parents=True, exist_ok=True)
            target.symlink_to(source)
    subprocess.run(["swiftc", "-frontend", "-parse-stdlib", "-parse-as-library",
                    "-module-name", "AppKit", "-target", "arm64-apple-macosx14.0",
                    "-O", "-enable-experimental-feature", "Extern", "-emit-object",
                    HERE/"Overlay.swift", "-o", "Overlay.o"], cwd=work, check=True)
    link = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
            "-Z", "-syslibroot", "sdk", "-ignore_auto_link", "-fixup_chains", "-no_uuid",
            "-adhoc_codesign", "-dylib", "-install_name", LIB,
            "-compatibility_version", "1", "-current_version", "1", "Overlay.o"]
    missing = subprocess.run(link + ["-o", "missing.dylib"], cwd=work,
                             stderr=subprocess.PIPE, text=True)
    if missing.returncode == 0 or not all("undefined symbol: " + n in missing.stderr
                                          for n in ("_NSApplicationMain", "_NSBeep")):
        raise ValueError("AppKit omission did not fail on both imports")
    path = work/Path(LIB).name
    subprocess.run(link + [kit/"AppKit", "-o", path], cwd=work, check=True)
    return path


def verify(arm, path):
    require("Ghostty", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    dep = probe.macho.read(arm)["dylibs"][45]
    require("ordinal 46", (dep["name"], dep["kind"], dep["compat"]), (LIB, "load", "1.0.0"))
    needs = sorted((n, w) for n, ordinal, w in probe.chained(arm) if ordinal == 46)
    require("Swift AppKit imports", needs, sorted([(LAUNCH, False), (BELL, False)]))
    data = path.read_bytes()
    info = probe.macho.read(data)
    require("overlay", (info["id"], info["subtype"], info["filetype"]), (LIB, "arm64", "dylib"))
    require("dependency", [(d["name"], d["kind"]) for d in info["dylibs"]], [(AK, "load")])
    require("bindings", probe.chained(data), [("_NSApplicationMain", 1, False), ("_NSBeep", 1, False)])
    exports = {row.split()[1]: int(row.split()[0], 16)
               for row in output("llvm-objdump", "--macho", "--exports-trie", path)
               if row.startswith("0x")}
    require("exact exports", sorted(exports), [n for n, _ in needs])
    return exports


def record(path, exports):
    # The recording harness assumes the linker placed the GOT at page 1,
    # with chained pointer indexes 0 then 1. Fail closed on layout changes.
    require("GOT", struct.unpack_from("<QQ", path.read_bytes(), 16384),
            (0x8010000000000000, 0x8000000000000001))
    for name, flags, expected in [("record", [], 0), ("swap", ["-DSWAP"], 71)]:
        subprocess.run(["clang", "-target", "aarch64-linux-gnu", "-nostdlib", "-static",
                        "-fuse-ld=lld", f"-DLAUNCH={exports[LAUNCH]}", f"-DBELL={exports[BELL]}",
                        *flags, HERE/"record.S", "-o", name], cwd=path.parent, check=True)
        result = subprocess.run(["qemu-aarch64", "./" + name], cwd=path.parent, timeout=10)
        require(name, result.returncode, expected)
    print("PASS ARM64 recording calls and swapped-target rejection")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kit", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--thin", type=Path)
    parser.add_argument("--arm64", action="store_true")
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir()
    arm = args.thin.read_bytes() if args.thin else probe.pinned_main(work, False)[1]
    path = build(args.kit.resolve(), work)
    exports = verify(arm, path)
    print(path.name, digest(path), "two strong AppKit bindings, exact Ghostty exports")
    if args.arm64:
        record(path, exports)
