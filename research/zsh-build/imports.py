#!/usr/bin/env python3
"""Regenerate the undefined-symbol inventory for thin two-level Darwin CLIs."""
import argparse
import hashlib
import json
from pathlib import Path
import struct

import yaml

SYSTEM = "/usr/lib/libSystem.B.dylib"
KERNEL = "/usr/lib/system/libsystem_kernel.dylib"
TARGET = "arm64-macos"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def cstring(data, offset):
    return data[offset:data.index(b"\0", offset)].decode("utf8")


def undefined(data):
    magic, cpu, subtype, kind, count, size, flags, _ = struct.unpack_from("<8I", data)
    require((magic, cpu, subtype, kind) == (0xfeedfacf, 0x100000c, 0, 2)
            and flags & 0x80, "expected thin two-level arm64 executable")
    deps = []
    platform = symtab = None
    pos = 32
    for _ in range(count):
        cmd, length = struct.unpack_from("<II", data, pos)
        require(length >= 8 and pos + length <= 32 + size <= len(data), "bad command")
        block = data[pos:pos + length]
        pos += length
        if cmd in (0xc, 0x80000018, 0x8000001f, 0x80000023, 0x20):
            name = cstring(block, struct.unpack_from("<I", block, 8)[0])
            require(name in (SYSTEM, KERNEL), f"unexpected dependency {name}")
            deps.append(name)
        elif cmd == 0x32:  # LC_BUILD_VERSION
            platform, = struct.unpack_from("<I", block, 8)
        elif cmd == 2:  # LC_SYMTAB
            symtab = struct.unpack_from("<4I", block, 8)
    require(pos == 32 + size and platform == 1 and SYSTEM in deps and symtab,
            "expected macOS, libSystem and symbol table")
    offset, nsyms, strings, strlen = symtab
    require(strings + strlen <= len(data) and offset + nsyms * 16 <= len(data),
            "truncated symbol table")
    pool = data[strings:strings + strlen]
    for i in range(nsyms):
        idx, typ, _, desc, _ = struct.unpack_from("<IBBHQ", data, offset + 16 * i)
        if typ & 0xe0 or typ & 0x0e not in (0, 0xc):  # skip debug and defined
            continue
        ordinal = desc >> 8
        require(0 < ordinal <= len(deps), "unsupported library ordinal")
        yield cstring(pool, idx), deps[ordinal - 1]


def exports(paths):
    direct, links = {}, {}
    for path in paths:
        for doc in yaml.safe_load_all(path.read_text().replace("--- !tapi-tbd\n", "---\n")):
            require(doc["tbd-version"] == 4 and TARGET in doc["targets"], "expected arm64 macOS TBD v4")
            lib = doc["install-name"]
            require(lib not in direct, f"duplicate {lib}")
            direct[lib], links[lib] = set(), set()
            for key in ("exports", "reexports", "reexported-libraries"):
                for group in doc.get(key, []):
                    if TARGET not in group["targets"]:
                        continue
                    require(set(group) <= {"targets", "symbols", "weak-symbols",
                                           "thread-local-symbols", "libraries"},
                            f"unsupported export group in {lib}")
                    links[lib].update(group.get("libraries", []))
                    for field in ("symbols", "weak-symbols", "thread-local-symbols"):
                        direct[lib].update(group.get(field, []))
    require({SYSTEM, KERNEL} <= direct.keys(), "need both Tirol TBDs")
    for lib, children in links.items():
        require(children <= direct.keys(), f"incomplete reexports of {lib}")
    # Resolve transitive reexports without counting an unrelated dylib's exports.
    visible = {lib: {lib} for lib in direct}
    for _ in direct:
        for lib, children in links.items():
            for child in children:
                visible[lib].update(visible[child])
    return {lib: set().union(*(direct[k] for k in scope)) for lib, scope in visible.items()}


def report(images, tbds):
    available = exports(tbds)
    users, hashes = {}, {}
    for image in images:
        require(image.name not in hashes, "duplicate image name")
        data = image.read_bytes()
        hashes[image.name] = hashlib.sha256(data).hexdigest()
        imports = list(undefined(data))
        require(imports, "empty import table")
        for pair in imports:
            users.setdefault(pair, set()).add(image.name)
    rows = [{"symbol": sym, "provider": lib, "exported": sym in available[lib],
             "images": sorted(names)} for (sym, lib), names in users.items()]
    rows.sort(key=lambda r: (r["exported"], -len(r["images"]), r["provider"], r["symbol"]))
    return json.dumps({"v": 0, "sha256": hashes, "imports": rows}, sort_keys=True, indent=2) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--tbd", type=Path, action="append", required=True)
    parser.add_argument("--verify", type=Path)
    parser.add_argument("images", nargs="+", type=Path)
    args = parser.parse_args()
    table = report(args.images, args.tbd)
    if args.verify:
        if args.verify.read_bytes() != table.encode():
            raise SystemExit("import table differs from regenerated inventory")
    else:
        print(table, end="")
