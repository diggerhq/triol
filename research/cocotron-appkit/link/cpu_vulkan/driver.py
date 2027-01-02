"""Finish the pinned driver objects and measure a strict ARM64 link attempt."""
import argparse
import collections
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[1]))
from link.corevideo import LD, check
from link.check import digest, output, probe

INSTALL = "/usr/lib/libvulkan.1.dylib"
LIBS = ["/usr/lib/libc++.1.dylib", "/usr/lib/libc++abi.dylib", "/usr/lib/libSystem.B.dylib"]


def objects():
    # Query Ninja for direct dependencies only. Never execute its Darwin link,
    # which assumes a native SDK with -ldl and compiler driver defaults.
    query = subprocess.check_output(["ninja", "-t", "query", "libvulkan.1.dylib"], text=True)
    paths = list(dict.fromkeys(line.split()[-1] for line in query.splitlines()
                               if line.endswith((".o", ".a"))))
    if len(paths) != 45 or sum(p.endswith(".a") for p in paths) != 10:
        raise ValueError("unexpected direct inputs")
    return sorted(paths, key=lambda p: p.endswith(".a"))


def sections(paths, selected, dest):
    # LLVM prints one header per archive member. Only count members actually
    # extracted by ld64. Section bytes are pre-dead-strip, without linkedit.
    rows = collections.Counter()
    seen = collections.Counter()
    totals = collections.Counter()
    init = []
    unit = None
    dump = subprocess.check_output(["llvm-objdump", "-h", *paths], text=True)
    for line in dump.splitlines():
        if "file format " in line:
            name, fmt = line.rsplit(":", 1)
            unit = name if name in selected else None
            if unit:
                if fmt.strip() != "file format mach-o arm64":
                    raise ValueError(line)
                seen[unit] += 1
        elif unit:
            fields = line.split()
            if len(fields) >= 3 and fields[0].isdigit():
                size = int(fields[2], 16)
                rows[fields[1]] += size
                totals[unit.partition("(")[0]] += size
                if fields[1] in ("__mod_init_func", "__init_offsets"):
                    init.append(f"{unit} {fields[1]} {size}")
    if selected - seen:
        raise ValueError(selected - seen)
    # ld64 uses basenames in archive traces. If it selected only one
    # of two identically named members, report a conservative upper bound.
    if seen - selected:
        print("upper bound includes ambiguous archive members", seen - selected)
    (dest/"units.txt").write_text("".join(f"{k} {v}\n" for k, v in totals.most_common()))
    (dest/"constructors.txt").write_text("".join(s + "\n" for s in init))
    print(sum(seen.values()), "units,", sum(rows.values()), "section bytes,",
          rows["__mod_init_func"] // 8 + rows["__init_offsets"] // 4, "initializers,",
          rows["__thread_vars"] // 24, "TLV descriptors")
    (dest/"sections.txt").write_text("".join(f"{k} {v}\n" for k, v in sorted(rows.items())))


def run(root, sdk, jobs):
    os.chdir(root/"build")
    paths = objects()
    subprocess.run(["ninja", "-j", str(jobs), *paths], check=True)
    dest = root/("strict" if sdk else "omit")
    dest.mkdir()
    if sdk:
        for lib in LIBS:
            print(lib, digest(sdk/lib[1:]))
    print(sum(Path(p).stat().st_size for p in paths), "bytes of objects and archives")
    image = dest/"libvulkan.1.dylib"
    cmd = LD + ["-dylib", "-install_name", INSTALL, "-dead_strip", "-x", "-why_load",
                "-exported_symbols_list", root/"src/src/Vulkan/vk_swiftshader.exports",
                "-map", dest/"link.map", *paths]
    if sdk:
        cmd += ["-syslibroot", sdk, *(sdk/name[1:] for name in LIBS)]
    cmd += ["-o", image]
    (dest/"command.txt").write_text(shlex.join(map(str, cmd)) + "\n")
    result = subprocess.run(cmd, capture_output=True, text=True)
    (dest/"loads.txt").write_text(result.stdout)
    (dest/"errors.txt").write_text(result.stderr)
    selected = collections.Counter(p for p in paths if p.endswith(".o"))
    selected.update(line.split(" forced load of ", 1)[1] for line in result.stdout.splitlines()
                    if " forced load of " in line)
    if not any(".a(" in p for p in selected):
        raise ValueError("missing archive trace, check errors.txt")
    sections(paths, selected, dest)
    errors = [s for s in result.stderr.splitlines() if ": error: " in s]
    missing = sorted(set(re.findall(r"^ld64\.lld: error: undefined symbol: (.+)$",
                                    result.stderr, re.M)))
    (dest/"missing.txt").write_text("".join(s + "\n" for s in missing))
    print(len(missing), "unresolved names in", dest)
    if not sdk:
        if not result.returncode or not missing or len(missing) != len(errors):
            raise ValueError("expected only unresolved externals without providers")
        return
    result.check_returncode()
    data = image.read_bytes()
    info = probe.macho.read(data)
    entry = [line.split() for line in output("llvm-objdump", "--macho", "--exports-trie", image)
             if line.startswith("0x") and line.split()[1] == "_vkGetInstanceProcAddr"]
    if info["id"] != INSTALL or len(entry) != 1 or len(entry[0]) != 2:
        raise ValueError("missing Vulkan entry point or wrong identity")
    if (info.get("signature") or {}).get("kind") not in ("linker-signed", "adhoc"):
        raise ValueError("missing ad hoc signature")
    (dest/"imports.txt").write_text("".join(
        f"{ordinal} {int(weak)} {name}\n" for name, ordinal, weak in probe.chained(data)))
    print(len(data), "linked bytes")
    (dest/"linked").mkdir()
    sections([str(image)], collections.Counter([str(image)]), dest/"linked")
    check(image, LIBS)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=lambda p: Path(p).resolve())
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--sdk", type=lambda p: Path(p).resolve())
    mode.add_argument("--omit-providers", action="store_true")
    parser.add_argument("-j", type=int, default=4)
    args = parser.parse_args()
    if args.j < 1:
        parser.error("choose a positive job count")
    run(args.root, args.sdk, args.j)
