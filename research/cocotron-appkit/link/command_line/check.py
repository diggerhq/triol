# SPDX-License-Identifier: Apache-2.0
"""Match the pinned Ghostty CommandLine imports to L15 and test C05 argument cells."""
import argparse
from pathlib import Path
import struct
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import digest, output, probe

CORE = "/usr/lib/swift/libswiftCore.dylib"
SYSTEM = "/usr/lib/libSystem.B.dylib"
PREFIX = "_$ss11CommandLineO"
ARGC = PREFIX + "4argcs5Int32VvgZ"
ARGV = PREFIX + "10unsafeArgvSpySpys4Int8VGSgGvgZ"
ARGS = PREFIX + "9argumentsSaySSGvgZ"
CRT_SHA = "7ae5f32e1ef928259f93e89dcde3e3441ea1851a704dfc216813402c30661967"
require = probe.require_equal


def inspect(arm, core):
    dep = probe.macho.read(arm)["dylibs"][23]
    require("Ghostty ordinal 24", (dep["name"], dep["kind"]), (CORE, "load"))
    needs = sorted(row for row in probe.chained(arm) if row[0].startswith(PREFIX))
    require("CommandLine imports", needs, sorted((s, 24, False) for s in (ARGC, ARGV, ARGS)))
    data = core.read_bytes()
    info = probe.macho.read(data)
    require("L15", (info["id"], info["subtype"], info["filetype"]), (CORE, "arm64", "dylib"))
    imports = [(name, info["dylibs"][ordinal-1]["name"], weak)
               for name, ordinal, weak in probe.chained(data)
               if name in ("__NSGetArgc", "__NSGetArgv") and ordinal > 0]
    require("argument cells", sorted(imports), [(n, SYSTEM, False)
                                               for n in ("__NSGetArgc", "__NSGetArgv")])
    exports = {row.split()[1]: int(row.split()[0], 16)
               for row in output("llvm-objdump", "--macho", "--exports-trie", core)
               if row.startswith("0x") and row.split()[1].startswith(PREFIX)}
    for name, _, _ in needs:
        print(name, hex(exports[name]))
    return exports


def embed(work, core, exports):
    # The two getters only need libSystem's argument accessors and once callback.
    # Preserve the dylib's virtual offsets, including zero-filled globals.
    data = core.read_bytes()
    offset = 32
    segments = []
    for _ in range(struct.unpack_from("<I", data, 16)[0]):
        cmd, size = struct.unpack_from("<II", data, offset)
        if cmd == 0x19:  # LC_SEGMENT_64
            name, va, length, pos, count = struct.unpack_from("<16sQQQQ", data, offset+8)
            if name.rstrip(b"\0") != b"__LINKEDIT":
                segments.append((va, length, pos, count))
        offset += size
    require("text origin", segments[0][0], 0)
    text_size = segments[0][1]
    image = bytearray()
    for va, length, pos, count in segments:
        if va != len(image) or length < count or pos+count > len(data):
            raise ValueError("unexpected L15 segments")
        image.extend(data[pos:pos+count])
        image.extend(bytes(length-count))
    (work/"image.bin").write_bytes(image)
    targets = {"__NSGetArgc": "_NSGetArgc", "__NSGetArgv": "_NSGetArgv",
               "_dispatch_once_f": "record_once"}
    sites = {}
    for row in output("llvm-objdump", "--macho", "--dyld-info", core):
        fields = row.split()
        if fields and fields[-1] in targets:
            require("GOT", (fields[1], fields[4], fields[5]), ("__got", "bind", "0x0"))
            sites[int(fields[2], 16)] = targets[fields[-1]]
    require("bindings", sorted(sites.values()), sorted(targets.values()))
    lines = ['.section .coretext,"ax",@progbits', 'image:',
             f'.incbin "image.bin", 0, {text_size}', '.section .coredata,"aw",@progbits']
    start = text_size
    for pos, target in sorted(sites.items()):
        if pos < start or pos+8 > len(image):
            raise ValueError("GOT outside data")
        lines += [f'.incbin "image.bin", {start}, {pos-start}', f'.quad {target}']
        start = pos + 8
    lines.append(f'.incbin "image.bin", {start}')
    for local, name in [("swift_argc", ARGC), ("swift_argv", ARGV)]:
        lines += [f".global {local}", f".set {local}, image + {exports[name]}"]
    (work/"image.s").write_text("\n".join(lines)+"\n")
    return text_size


def run(work, crt, text_size):
    require("Darling libc crt_externs.c", digest(crt), CRT_SHA)
    # crt_externs.c includes dyld.h but calls no APIs from it on arm64.
    (work/"mach-o").mkdir()
    (work/"mach-o/dyld.h").touch()
    # Separate RX and RW sections at their original distance.
    base = 0x1000000
    subprocess.run(["clang", "-target", "aarch64-linux-gnu", "-c", "image.s",
                    "-o", "image.o"], cwd=work, check=True)
    for name, flags, status in [("normal", [], 0), ("wrong", ["-DWRONG_CELL"], 71),
                                ("bad", ["-DUNTERMINATED"], 102),
                                ("short", ["-DSHORT_VECTOR"], 74),
                                ("replaced", ["-DREPLACED_VECTOR"], 77)]:
        subprocess.run(["clang", "-target", "aarch64-linux-gnu", "-nostdlib", "-static",
                        "-fuse-ld=lld", "-ffreestanding", "-O2", "-D__DYNAMIC__=1",
                        "-D__unused=__attribute__((unused))", "-I.", *flags,
                        f"-Wl,--section-start=.coretext={base:#x}",
                        f"-Wl,--section-start=.coredata={base+text_size:#x}",
                        HERE/"handoff.c", crt, "image.o", "-o", name], cwd=work, check=True)
        require(name, subprocess.run(["qemu-aarch64", "./"+name], cwd=work,
                                     timeout=10).returncode, status)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("core", type=Path)
    parser.add_argument("crt", type=Path)
    parser.add_argument("--thin", type=Path)
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir()
    if args.thin:
        require("Ghostty", digest(args.thin), probe.PIN["sha256"])
        arm = args.thin.read_bytes()
    else:
        arm = probe.pinned_main(work, False)[1]
    text_size = embed(work, args.core, inspect(arm, args.core))
    run(work, args.crt.resolve(), text_size)
    print("PASS", digest(args.core), "CommandLine exports and ARM64 argument handoff")
