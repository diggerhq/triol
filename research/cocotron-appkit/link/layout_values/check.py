# SPDX-License-Identifier: Apache-2.0
"""Match Ghostty's chained imports and execute the linked SwiftUI leaf functions."""
import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import digest, output, probe

LIB = "/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI"
PREFIX = "_$s7SwiftUI"
FAMILIES = tuple(PREFIX + t for t in (
    "4EdgeO", "19HorizontalAlignmentV", "17VerticalAlignmentV", "9AlignmentV", "9UnitPointV"))
require = probe.require_equal


def verify(arm, path):
    dep = probe.macho.read(arm)["dylibs"][21]
    require("ordinal 22", (dep["name"], dep["kind"], dep["compat"]), (LIB, "load", "1.0.0"))
    imports = [(name, weak) for name, ordinal, weak in probe.chained(arm)
               if ordinal == 22 and name.startswith(FAMILIES)]
    strong = sorted(name for name, weak in imports if not weak)
    require("strong count", len(strong), 24)
    require("weak imports", sorted(name for name, weak in imports if weak),
            [PREFIX + "4EdgeOAAE6CornerO5StyleV" + suffix for suffix in (
                "10concentric7minimumA2GSg_tFZ", "14integerLiteralAGSi_tcfC", "Ma", "Mn")])
    info = probe.macho.read(path.read_bytes())
    require("standalone SwiftUI", (info["id"], info["subtype"], info["filetype"], info["dylibs"]),
            (LIB, "arm64", "dylib", []))
    exports = {row.split()[1]: int(row.split()[0], 16)
               for row in output("llvm-objdump", "--macho", "--exports-trie", path)
               if row.startswith("0x")}
    require("layout exports", sorted(exports), strong)
    return exports


def execute(work, exports):
    # Expose the actual Mach-O entry points to a freestanding ARM64 caller.
    for swap, status in [(False, 0), (True, 11)]:
        offsets = exports.copy()
        if swap:
            a = PREFIX + "4EdgeO3SetV3topAEvgZ"
            b = PREFIX + "4EdgeO3SetV6bottomAEvgZ"
            offsets[a], offsets[b] = offsets[b], offsets[a]
        lines = ['.text', '.balign 16384', 'image: .incbin "SwiftUI"', '.balign 4']
        for name, offset in offsets.items():
            lines.extend([f".global {name}", f".set {name}, image + {offset}"])
        (work/"image.s").write_text("\n".join(lines) + "\n")
        subprocess.run(["clang", "-target", "aarch64-linux-gnu", "-nostdlib", "-static",
                        "-fuse-ld=lld", "-ffreestanding", "-O2", HERE/"test.c", "image.s",
                        "-o", "test"], cwd=work, check=True)
        result = subprocess.run(["qemu-aarch64", "./test"], cwd=work, timeout=10)
        require("swapped edges" if swap else "values", result.returncode, status)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("--thin", type=Path)
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir()
    if args.thin:
        require("Ghostty", digest(args.thin), probe.PIN["sha256"])
        arm = args.thin.read_bytes()
    else:
        arm = probe.pinned_main(work, False)[1]
    subprocess.run(["clang", "-target", "arm64-apple-macos14", "-c", HERE/"Values.S",
                    "-o", "Values.o"], cwd=work, check=True)
    path = work/"SwiftUI"
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                    "-Z", "-dylib", "-install_name", LIB, "-compatibility_version", "1",
                    "-current_version", "1", "-no_uuid", "-adhoc_codesign", "Values.o",
                    "-o", path], cwd=work, check=True)
    execute(work, verify(arm, path))
    print("PASS", digest(path), "24 strong imports, ARM64 values, swapped-edge rejection")
