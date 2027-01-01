"""Derive arm64 test exports from N01-3 and E04, using pinned declarations."""
import csv
import json
import re
import sys
from collections import defaultdict
from pathlib import Path

LIBS = {"libicucore": "/usr/lib/libicucore.A.dylib", "libxpc": "/usr/lib/system/libxpc.dylib"}
UUID = {"_uuid_generate_random", "_uuid_generate_time", "_uuid_is_null"}


def rows(path):
    with path.open() as stream:
        yield from csv.DictReader(stream, delimiter="\t")


def unversion(name):
    # Only the pinned ICU major is an alias. Never truncate e.g. end64.
    return name.removesuffix("_78")


def declarations(root):
    index = {}
    pattern = re.compile(r"^U_(CAPI|DEPRECATED|INTERNAL|DRAFT|STABLE)\s+"
                         r"[\w *]+?\s*U_EXPORT2\s+(\w+)\s*\(", re.M)
    for tree, prefix in [("icu", ""), ("darling-icu", "extension-")]:
        base = root / tree
        for path in sorted(base.glob("source/*/unicode/*.h")):
            text = path.read_text()
            for match in pattern.finditer(text):
                macro, name = match.groups()
                tier = {"CAPI": "public", "STABLE": "public"}.get(macro, macro.lower())
                doc = text[text.rfind("/**", 0, match.start()):match.start()]
                if "@internal" in doc:
                    tier = "internal"
                elif "@draft" in doc:
                    tier = "draft"
                line = text.count("\n", 0, match.start(2)) + 1
                index.setdefault("_" + unversion(name),
                                 (prefix + tier, f"{path.relative_to(root)}:{line}"))

    for path in sorted((root / "libxpc/include/xpc").glob("*.h")):
        for line, text in enumerate(path.read_text().splitlines(), 1):
            func = re.match(r"^[\w *]+?\b(xpc_\w+)\s*\(.*\);", text)
            obj = re.match(r"XPC_EXPORT (?:XPC_TYPE\(|const struct \w+ )(_xpc_\w+)\)?;", text)
            if func or obj:
                name = (func or obj).group(1)
                index["_" + name] = ("public" if func else "public-data",
                                     f"{path.relative_to(root)}:{line}")
    # E04's date import is implemented but absent from Darling's public headers.
    for line, text in enumerate((root / "libxpc/src/date.m").read_text().splitlines(), 1):
        if text.startswith("xpc_object_t xpc_date_create_from_current(void) {"):
            index.setdefault("_xpc_date_create_from_current",
                             ("implementation-only", f"libxpc/src/date.m:{line}"))
    return index


def demand(res, matrix):
    names = defaultdict(set)
    apps = defaultdict(set)
    parts = defaultdict(set)
    hints = json.loads((res / "closure.json").read_text())["unresolved_by_hint"]
    if (hints["icu"], hints["xpc"]) != (204, 75):
        raise ValueError("unexpected N01-3 hints")
    for row in rows(res / "closure.tsv"):
        name = row["symbol"]
        if name in UUID:
            continue
        if row["basis"] == "icu" or "libicucore." in row["basis"]:
            name = unversion(name)
            names["libicucore"].add(name)
        elif re.match("_+xpc_", name):
            names["libxpc"].add(name)
        parts[name].update(row["parts"].split(","))
    for row in rows(matrix):
        name = row["symbol"]
        if row["lib"] == LIBS["libicucore"]:
            name = unversion(name)
            names["libicucore"].add(name)
        elif row["lib"] == LIBS["libxpc"] or re.match("_+xpc_", name):
            names["libxpc"].add(name)
        apps[name].update(row["app_ids"].split(","))
    return names, apps, parts


def render(lib, names, apps, parts, index):
    table = "symbol\ttier\tapps\tparts\tsource\n"
    stub = f"""--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: '{LIBS[lib]}'
exports:
  - targets: [ arm64-macos ]
    symbols:
"""
    for name in sorted(names):
        if name not in index:
            raise ValueError("uncited symbol " + name)
        tier, source = index[name]
        refs = ",".join(sorted(parts[name]))
        table += f"{name}\t{tier}\t{len(apps[name])}\t{refs}\t{source}\n"
        stub += f"      - '{name}'\n"
    return table, stub + "...\n"


def main(root, matrix, out):
    names, apps, parts = demand(root / "research/objc-link-surface/results", matrix)
    index = declarations(root)
    if unversion("_uregex_end64_78") != "_uregex_end64" or unversion("_u_str_77") != "_u_str_77":
        raise ValueError("bad ICU alias")
    for lib in LIBS:
        table, stub = render(lib, names[lib], apps, parts, index)
        (out / (lib + ".tsv")).write_text(table)
        (out / (lib + ".tbd")).write_text(stub)
        print(lib, len(names[lib]), "exports")
        try:
            render(lib, names[lib] | {"_invented_no_header"}, apps, parts, index)
        except ValueError as error:
            if str(error) != "uncited symbol _invented_no_header":
                raise
        else:
            raise ValueError("accepted invented export")


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))
