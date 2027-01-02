# SPDX-License-Identifier: Apache-2.0
"""Replay the pinned Ghostty macOS 26 corner style call sequence."""
import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2]))
from link.check import digest, output, probe

LIB = "/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI"
STYLE = "_$s7SwiftUI4EdgeOAAE6CornerO5StyleV"
NAMES = dict(meta="Ma", descriptor="Mn", literal="14integerLiteralAGSi_tcfC",
             concentric="10concentric7minimumA2GSg_tFZ")
require = probe.require_equal


def build(work, arm):
    dep = probe.macho.read(arm)["dylibs"][21]
    require("ordinal 22", (dep["name"], dep["kind"]), (LIB, "load"))
    needs = sorted((n, weak) for n, ordinal, weak in probe.chained(arm)
                   if ordinal == 22 and n.startswith(STYLE))
    require("weak style imports", needs, sorted((STYLE+s, True) for s in NAMES.values()))
    (work/"exports").write_text("".join(name+"\n" for name, _ in needs))
    swift = ["swiftc", "-frontend", "-parse-stdlib", "-parse-as-library",
             "-target", "arm64-apple-macosx14.0", "-O", "-enable-library-evolution"]
    # Preserve the cross-module extension context in the client's ABI names.
    base = swift + ["-module-name", "Base", "-module-abi-name", "SwiftUI", HERE/"Edge.swift"]
    subprocess.run(base + ["-emit-module", "-o", "Base.swiftmodule"], cwd=work, check=True)
    subprocess.run(base + ["-emit-object", "-o", "Edge.o"], cwd=work, check=True)
    subprocess.run(swift + ["-module-name", "Swift", "-emit-module", HERE/"Optional.swift",
                            "-o", "Swift.swiftmodule"], cwd=work, check=True)
    subprocess.run(swift + ["-I", ".", "-module-name", "SwiftUI", "-emit-object",
                            HERE/"Corner.swift", "-o", "Corner.o"], cwd=work, check=True)
    path = work/"SwiftUI"
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                    "-Z", "-ignore_auto_link", "-fixup_chains", "-no_uuid", "-adhoc_codesign",
                    "-dylib", "-install_name", LIB, "-compatibility_version", "1",
                    "-current_version", "1", "-exported_symbols_list", "exports",
                    "Edge.o", "Corner.o", "-o", path], cwd=work, check=True)
    info = probe.macho.read(path.read_bytes())
    require("image", (info["id"], info["subtype"], info["filetype"], info["dylibs"]),
            (LIB, "arm64", "dylib", []))
    exports = {row.split()[1]: int(row.split()[0], 16)
               for row in output("llvm-objdump", "--macho", "--exports-trie", path)
               if row.startswith("0x")}
    require("exports", sorted(exports), [n for n, _ in needs])
    return path, exports


def record(path, exports):
    # Keep linked instructions unchanged. Only rebase the metadata pointers.
    lines = [f".set {key}, {exports[STYLE+suffix]}" for key, suffix in NAMES.items()]
    start = 0
    for row in output("llvm-objdump", "--macho", "--dyld-info", path)[3:]:
        segment, section, addr, _, kind, value = row.split()
        pos, target = int(addr, 16), int(value, 16)
        require("fixup kind", (segment, section, kind), ("__DATA_CONST", "__const", "rebase"))
        if not (start <= pos and 16384 <= pos <= 32760 and 0 <= target < 32768):
            raise ValueError("unexpected image layout")
        lines += [f'.incbin "SwiftUI", {start}, {pos-start}', f".quad image + {target}"]
        start = pos + 8
    if not start:
        raise ValueError("missing metadata rebases")
    lines.append(f'.incbin "SwiftUI", {start}, {32768-start}')
    work = path.parent
    (work/"image.inc").write_text("\n".join(lines)+"\n")
    for name, flags, status in [("record", [], 0), ("broken", ["-DBROKEN"], 71)]:
        subprocess.run(["clang", "-target", "aarch64-linux-gnu", "-nostdlib", "-static",
                        "-fuse-ld=lld", "-I.", *flags, HERE/"record.S", "-o", name],
                       cwd=work, check=True)
        require(name, subprocess.run(["qemu-aarch64", "./"+name], cwd=work, timeout=10).returncode,
                status)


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
    path, exports = build(work, arm)
    record(path, exports)
    print("PASS", digest(path), "four weak imports, ARM64 metadata, values and negative control")
