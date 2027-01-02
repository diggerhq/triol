"""Finish the pinned driver objects and measure a strict ARM64 link attempt."""
import argparse
import collections
import hashlib
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[1]))
from link.corevideo import LD
from link.check import digest, output, probe

INSTALL = "/usr/lib/libvulkan.1.dylib"
LIBS = ["/usr/lib/libc++.1.dylib", "/usr/lib/libc++abi.dylib", "/usr/lib/libSystem.B.dylib"]


def check_sites(data, imports):
    # probe.chained exposes only names, ordinals and weak bits. Match the
    # runtime/plan decoder's no-table-addend format and inspect inline binds.
    b = probe.macho.Buf(data)
    pos = 32
    segments = []
    blobs = []
    for _ in range(b.u32(16)):
        cmd = b.u32(pos)
        if cmd == probe.macho.LC_SEGMENT_64:
            segments.append((b.u64(pos + 24), b.u64(pos + 40), b.u64(pos + 48)))
        elif cmd == probe.macho.LC_DYLD_CHAINED_FIXUPS:
            blobs.append(b.raw(b.u32(pos + 8), b.u32(pos + 12)))
        pos += b.u32(pos + 4)
    blob, = blobs
    fix = probe.macho.Buf(blob)
    probe.require_equal("no table addends", fix.u32(20), 1)
    starts = fix.u32(4)
    probe.require_equal("segment count", fix.u32(starts), len(segments))
    seen = set()
    for index, (vm, fileoff, size) in enumerate(segments):
        offset = fix.u32(starts + 4 + index * 4)
        if not offset:
            continue
        seg = starts + offset
        page_size, fmt = fix.u16(seg + 4), fix.u16(seg + 6)
        if fmt not in (2, 6) or page_size != 16384:
            raise ValueError(f"unsupported chain format {fmt}, page size {page_size}")
        probe.require_equal("segment offset", fix.u64(seg + 8), vm - segments[0][0])
        pages = fix.u16(seg + 20)
        if fix.u32(seg) < 22 + 2 * pages:
            raise ValueError("short page starts")
        for page in range(pages):
            start = fix.u16(seg + 22 + page * 2)
            if start == 0xffff:
                continue
            limit = min(page_size, size - page * page_size)
            while True:
                if start % 4 or start + 8 > limit:
                    raise ValueError("invalid or multi-start chain")
                word = b.u64(fileoff + page * page_size + start)
                if word >> 63:
                    row = word & 0xffffff
                    if row >= len(imports) or (word >> 24) & 0x7ffffff:
                        raise ValueError(f"bad bind index, addend or reserved bits at row {row}")
                    seen.add(row)
                step = (word >> 51) & 0xfff
                if not step:
                    break
                start += step * 4
    probe.require_equal("referenced import rows", len(seen), len(imports))


def signed_dylib(path, install):
    data = path.read_bytes()
    if probe.macho.Buf(data).u32(0) != probe.macho.MH_MAGIC_64:
        raise ValueError(f"expected thin image: {path}")
    info = probe.macho.read(data)
    probe.require_equal(str(path), (info["id"], info["filetype"], info["subtype"]),
                        (install, "dylib", "arm64"))
    if (info.get("signature") or {}).get("kind") not in ("linker-signed", "adhoc"):
        raise ValueError(f"missing ad hoc signature: {path}")
    print(install, digest(path))
    return data, info


def direct(path):
    rows = {}
    for line in output("llvm-objdump", "--macho", "--exports-trie", path):
        if line.startswith("0x"):
            address, name, *flags = line.split()
            if name in rows:
                raise ValueError(f"duplicate export {name} in {path}")
            rows[name] = (int(address, 16), flags)
    return rows


def audit(image, sdk):
    data, info = signed_dylib(image, INSTALL)
    probe.require_equal("dependencies", [(d["name"], d["kind"]) for d in info["dylibs"]],
                        [(lib, "load") for lib in LIBS])
    local = direct(image)
    if "_vkGetInstanceProcAddr" not in local or local["_vkGetInstanceProcAddr"][1]:
        raise ValueError("missing direct Vulkan entry point")
    imports = probe.chained(data)
    probe.require_equal("import count", len(imports), 369)
    probe.require_equal("unique import names", len({n for n, _, _ in imports}), 369)
    providers = {}
    for lib in LIBS:
        path = sdk/lib[1:]
        if not path.resolve().is_relative_to(sdk):
            raise ValueError(f"provider outside SDK: {path}")
        signed_dylib(path, lib)
        providers[lib] = direct(path)
    rows = sorted(f"{o} {int(w)} {n}\n" for n, o, w in imports)
    manifest = hashlib.sha256("".join(rows).encode()).hexdigest()
    print("sorted imports SHA-256", manifest)
    print("ordinal counts", dict(collections.Counter(o for _, o, _ in imports)))
    special = []
    for name, ordinal, weak in sorted(imports):
        if ordinal == -3:
            owners = [(lib, exports[name]) for lib, exports in providers.items() if name in exports]
            print(ordinal, int(weak), name, owners, "local", local.get(name))
            special.append((name, owners))
        if weak or name in ("dyld_stub_binder", "_dyld_stub_binder") or ordinal not in (-3, 1, 2, 3):
            raise ValueError(f"unexpected bind {ordinal} {weak} {name}")
    check_sites(data, imports)
    print("all import rows referenced, zero table and inline addends")
    probe.require_equal("weak lookup count", len(special), 9)
    for name, owners in special:
        if name in local or len(owners) != 1 or owners[0][0] != LIBS[1]:
            raise ValueError(f"unexpected allocator owner: {name}")
        address, flags = owners[0][1]
        if not address or flags != ["[weak_def]"]:
            raise ValueError(f"expected direct weak definition: {name}")
    baseline = here/"sdk-imports.sha256"
    if not baseline.is_file():
        raise ValueError("SDK import evidence pending review")
    probe.require_equal("sorted SDK imports SHA-256", manifest, baseline.read_text().strip())
    print("verified", len(imports), "imports including nine libc++abi weak lookups")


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
    (dest/"imports.txt").write_text("".join(
        f"{ordinal} {int(weak)} {name}\n" for name, ordinal, weak in probe.chained(data)))
    print(len(data), "linked bytes")
    (dest/"linked").mkdir()
    sections([str(image)], collections.Counter([str(image)]), dest/"linked")
    audit(image, sdk)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", help="build root or retained driver dylib for SDK audit", type=lambda p: Path(p).resolve())
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--sdk", type=lambda p: Path(p).resolve())
    mode.add_argument("--omit-providers", action="store_true")
    parser.add_argument("-j", type=int, default=4)
    args = parser.parse_args()
    if args.j < 1:
        parser.error("choose a positive job count")
    if args.root.is_file() and args.sdk:
        audit(args.root, args.sdk)
    else:
        run(args.root, args.sdk, args.j)
