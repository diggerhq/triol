#!/usr/bin/env python3
"""I07 v0. Compare guest import ordinals with pinned arm64-macos interfaces."""
import argparse
import csv
import json
from pathlib import Path
import runpy
import struct
import sys

import yaml

HERE = Path(__file__).resolve().parent
SYSTEM = "/usr/lib/libSystem.B.dylib"
PREFIX = "/usr/lib/system/"
PROBE = runpy.run_path(str(HERE.parent / "targets/tools/machoprobe.py"))["probe"]
FIELDS = ["guest", "symbol", "ordinal_dylib", "expected_provider", "status", "owner", "binding"]


def imports(path):
    data = path.read_bytes()
    image = PROBE(data)
    if (image["build"] or {}).get("platform") != "macos":
        raise ValueError(f"{path}: expected macOS")
    fixups = image.get("chained_fixups") or image.get("dyld_info")
    if fixups is None:
        raise ValueError(f"{path}: no supported dynamic import metadata")
    rows = set()
    pairs = [(i["name"], i["lib_ordinal"]) for i in fixups["imports"]]
    # Undefined nlists can include link-only demands absent from dyld binds.
    # The shared probe has already validated the thin header and command spans.
    offset = 32
    for _ in image["load_commands"]:
        cmd, size = struct.unpack_from("<II", data, offset)
        if cmd == 2:  # LC_SYMTAB
            if size < 24:
                raise ValueError("short LC_SYMTAB")
            start, count, strings, length = struct.unpack_from("<4I", data, offset + 8)
            if count > 1000000 or start + 16 * count > len(data) or strings + length > len(data):
                raise ValueError("invalid symbol table")
            for pos in range(start, start + 16 * count, 16):
                idx, kind, _, desc, value = struct.unpack_from("<IBBHQ", data, pos)
                if kind & 0xef != 1 or value:  # external undefined, no common or debug entries
                    continue
                end = data.find(b"\0", strings + idx, strings + length)
                if not idx or end <= strings + idx:
                    raise ValueError("invalid symbol name")
                ordinal = desc >> 8
                pairs.append((data[strings + idx:end].decode(), -2 if ordinal == 254 else ordinal))
        offset += size
    for name, ordinal in pairs:
        if ordinal == -2:
            target = "flat"
        elif 1 <= ordinal <= len(image["dylibs"]):
            target = image["dylibs"][ordinal - 1]["path"]
        else:
            raise ValueError(f"{path}: unsupported ordinal {ordinal}")
        rows.add((name, target))
    return sorted(rows)


def tbd(path):
    # LLVM's single-target v4 output from #342. Never flatten reexports.
    text = path.read_text().removeprefix("--- !tapi-tbd")
    doc = yaml.safe_load(text)
    if (doc["tbd-version"] != 4 or doc["targets"] != ["arm64-macos"]
            or "reexported-libraries" in doc):
        raise ValueError(f"{path}: expected direct arm64-macos v4 exports")
    symbols = set()
    for group in doc["exports"]:
        if (group["targets"] != ["arm64-macos"] or
                group.keys() - {"targets", "symbols", "weak-symbols", "thread-local-symbols"}):
            raise ValueError(f"{path}: unsupported export group")
        for key in ("symbols", "weak-symbols", "thread-local-symbols"):
            symbols.update(group.get(key, []))
    return doc["install-name"], symbols


def providers(directory, meta):
    index = {}
    for name, status in meta["providers"].items():
        install, symbols = tbd(directory / (Path(name).stem + ".tbd"))
        if install != name:
            raise ValueError(f"wrong dylib: expected {name}, got {install}")
        for sym in symbols:
            source = status
            if status == "PR #235" and sym not in meta["r02"]:
                source = "PR #388"
            index.setdefault(sym, {})[name] = source
    return index


def classify(guest, symbol, target, index, owners):
    matches = index.get(symbol, {})
    expected, ticket = owners.get(symbol, ("unknown", "unassigned"))
    if target not in (SYSTEM, "flat"):
        expected = target
    elif expected == "unknown":
        if SYSTEM in matches:
            expected, ticket = SYSTEM, "C04"
        elif len(matches) == 1:
            expected = next(iter(matches))
    status = matches.get(expected, "missing")
    if target == "flat":
        binding = "flat lookup"
    elif target == SYSTEM and expected != SYSTEM:
        binding = "no re-export"
    elif status != "missing":
        binding = "direct"
    else:
        binding = "unresolved"
    other = sorted(matches.keys() - {expected})
    if status == "missing" and other:
        binding += " (wrong dylib: " + ",".join(other) + ")"
    return [guest, symbol, target, expected, status, ticket, binding]


def report(inputs, directory, stream):
    meta = json.loads((directory / "facts.json").read_text())
    index = providers(directory, meta)
    writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
    writer.writerow(FIELDS)
    for guest, rows in sorted(inputs.items()):
        for symbol, target in sorted(rows):
            writer.writerow(classify(guest, symbol, target, index, meta["owners"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, default=HERE / "data")
    parser.add_argument("images", nargs="*", type=Path)
    args = parser.parse_args()
    if args.images:
        inputs = {p.name: imports(p) for p in args.images}
        if len(inputs) != len(args.images):
            parser.error("duplicate image basename")
    else:
        inputs = json.loads((args.data / "inputs.json").read_text())["imports"]
    report(inputs, args.data, sys.stdout)
