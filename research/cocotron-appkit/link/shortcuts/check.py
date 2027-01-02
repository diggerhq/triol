# SPDX-License-Identifier: Apache-2.0
"""Build an isolated SwiftUI shortcut diagnostic for the pinned Ghostty main."""
import argparse
import hashlib
from pathlib import Path
import struct
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import digest, output, probe

require = probe.require_equal
LIB = "/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI"
CORE = "/usr/lib/swift/libswiftCore.dylib"
KEY = "_$s7SwiftUI13KeyEquivalentV"
MOD = "_$s7SwiftUI14EventModifiersV"
SHORT = "_$s7SwiftUI16KeyboardShortcutV"
BIND = {"_swift_bridgeObjectRetain": "retain", "_swift_bridgeObjectRelease": "release",
        "_$sBi64_WV": "intWitness"}
KEYS = dict(tab=9, space=32, delete=127, escape=27,
            upArrow=0xf700, downArrow=0xf701, leftArrow=0xf702, rightArrow=0xf703,
            deleteForward=0xf728, home=0xf729, end=0xf72b, pageUp=0xf72c, pageDown=0xf72d)
KEYS["return"] = 13


def build(arm, work):
    require("Ghostty", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    dep = probe.macho.read(arm)["dylibs"][21]
    require("ordinal 22", (dep["name"], dep["kind"]), (LIB, "load"))
    needs = sorted(n for n, ordinal, weak in probe.chained(arm)
                   if ordinal == 22 and not weak and n.startswith((KEY, MOD, SHORT)))
    require("required imports", len(needs), 32)
    (work/"exports").write_text("\n".join(needs) + "\n")
    target = "arm64-apple-macosx14.0"
    subprocess.run(["swiftc", "-frontend", "-parse-stdlib", "-parse-as-library",
                    "-module-name", "SwiftUI", "-target", target, "-O",
                    "-enable-library-evolution", "-emit-object", HERE/"Shortcuts.swift",
                    "-o", "Shortcuts.o"], cwd=work, check=True)
    subprocess.run(["clang", "-target", target, "-c", HERE/"Constants.S",
                    "-o", "Constants.o"], cwd=work, check=True)
    path = work/"SwiftUI"
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                    "-Z", "-ignore_auto_link", "-fixup_chains", "-no_uuid", "-adhoc_codesign",
                    "-dylib", "-install_name", LIB, "-compatibility_version", dep["compat"],
                    "-current_version", dep["compat"], "-exported_symbols_list", "exports",
                    "Shortcuts.o", "Constants.o", HERE/"Core.tbd", "-o", path], cwd=work, check=True)
    data = path.read_bytes()
    info = probe.macho.read(data)
    require("image", (info["id"], info["subtype"], info["filetype"]), (LIB, "arm64", "dylib"))
    require("dependency", [(d["name"], d["kind"]) for d in info["dylibs"]], [(CORE, "load")])
    require("bindings", sorted(probe.chained(data)), sorted((n, 1, False) for n in BIND))
    exports = {row.split()[1]: int(row.split()[0], 16)
               for row in output("llvm-objdump", "--macho", "--exports-trie", path)
               if row.startswith("0x")}
    require("exact exports", sorted(exports), needs)
    print(path.name, digest(path), "32 required shortcut imports matched", flush=True)
    return data, exports


def embed(data):
    # Fixed two-page test layout. Resolve only the linker's single PTR_64 chain.
    headers = [line.strip() for line in output("llvm-objdump", "--macho", "--chained-fixups", "SwiftUI")]
    for fact in ("pointer_format = 2 (DYLD_CHAINED_PTR_64)", "segment_offset = 0x4000",
                 "page_count = 1", "page_start[0] = 0"):
        require(fact, headers.count(fact), 1)
    imports = probe.chained(data)
    pos, start = 16384, 0
    lines = []
    while True:
        word, = struct.unpack_from("<Q", data, pos)
        target = word & ((1 << 51) - 1)
        if word >> 63:
            value = BIND[imports[target][0]]
        else:
            if target >= 32768:
                raise ValueError("unexpected rebase")
            value = f"image + {target}"
        lines.extend([f'.incbin "SwiftUI", {start}, {pos-start}', f'.quad {value}'])
        start = pos + 8
        delta = (word >> 51) & 4095
        if not delta:
            break
        pos += delta * 4
    lines.append(f'.incbin "SwiftUI", {start}, {32768-start}')
    Path("image.inc").write_text("\n".join(lines) + "\n")


def record(work, data, exports):
    import os
    os.chdir(work)
    embed(data)
    calls = dict(keyMeta=KEY+"Ma", keyDesc=KEY+"Mn", shortcutMeta=SHORT+"Ma",
                 shortcutDesc=SHORT+"Mn", modDesc=MOD+"Mn", raw=MOD+"8rawValueACSi_tcfC",
                 makeKey=KEY+"yACSJcfC", character=KEY+"9characterSJvg",
                 makeShortcut=SHORT+"_9modifiersAcA13KeyEquivalentV_AA14EventModifiersVtcfC",
                 getKey=SHORT+"3keyAA13KeyEquivalentVvg", getMods=SHORT+"9modifiersAA14EventModifiersVvg")
    tests = []
    for bit, name in enumerate(["capsLock", "shift", "control", "option", "command"], 16):
        calls[name] = MOD + f"{len(name)}{name}ACvgZ"
        tests.append(f"checkMod {name}, {1 << bit}")
    for name, code in {**KEYS, "defaultAction": 13, "cancelAction": 27}.items():
        action = name not in KEYS
        calls[name] = (SHORT if action else KEY) + f"{len(name)}{name}ACvgZ"
        encoded = chr(code).encode()
        tests.append(f"checkKey {name}, {int.from_bytes(encoded, 'little')}, "
                     f"{0xe100 if code < 128 else 0xa300}, {int(action)}")
    require("test coverage", sorted(calls.values()), sorted(exports))
    Path("calls.inc").write_text("\n".join(f".set {k}, {exports[v]}" for k, v in calls.items())+"\n")
    Path("tests.inc").write_text("\n".join(tests)+"\n")
    for name, flags, expected in [("record", [], 0), ("broken", ["-DBROKEN"], 71)]:
        subprocess.run(["clang", "-target", "aarch64-linux-gnu", "-nostdlib", "-static",
                        "-fuse-ld=lld", "-I.", *flags, HERE/"record.S", "-o", name], check=True)
        require(name, subprocess.run(["qemu-aarch64", "./"+name], timeout=10).returncode, expected)
    print("PASS ARM64 values, metadata, ownership and negative control")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("--thin", type=Path)
    parser.add_argument("--arm64", action="store_true")
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir()
    arm = args.thin.read_bytes() if args.thin else probe.pinned_main(work, False)[1]
    data, exports = build(arm, work)
    if args.arm64:
        record(work, data, exports)
