"""Grade a thin arm64 R01 dylib against N01-3. Original, Apache-2.0."""
import argparse
import csv
from collections import Counter
from pathlib import Path
import struct
import subprocess
import sys

TIERS = ("public", "abi", "spi-imported", "spi-other")
STATES = ("present", "absent", "wrong-kind")


def exports(path):
    with path.open("rb") as f:
        if f.read(16) != struct.pack("<4I", 0xfeedfacf, 0x100000c, 0, 6):
            raise ValueError("expected thin arm64 MH_DYLIB")

    def dump(*flags):
        return subprocess.check_output(["llvm-objdump", *flags, path], text=True).splitlines()

    sections = []
    for line in dump("-h"):
        fields = line.split()
        if fields and fields[0].isdigit():
            _, section, size, start, typ = fields
            base = int(start, 16)
            sections.append((base, base + int(size, 16), section, typ))

    # The trie determines visibility, including in a stripped dylib.
    lines = dump("--macho", "--exports-trie")
    found = {}
    for line in lines[lines.index("Exports trie:") + 1:]:
        if not line.strip():
            continue
        address, name, *flags = line.split()
        if not address.startswith("0x") or name in found:
            raise ValueError(f"unsupported export: {line}")
        if flags == ["[absolute]"]:
            kind = "data"
        else:
            addr = int(address, 16)
            matches = [(s, t) for lo, hi, s, t in sections if lo <= addr < hi]
            if flags or len(matches) != 1:
                raise ValueError(f"unsupported export: {line}")
            section, typ = matches[0]
            kind = "func" if typ == "TEXT" else "data"
            if section == "__objc_data" and name.startswith(("_OBJC_CLASS_$_", "_OBJC_METACLASS_$_")):
                kind = "class"
        found[name] = kind
    return found


def read(path):
    with path.open() as f:
        return list(csv.DictReader(f, delimiter="\t"))


def grade(surface, symbols, actual):
    defined = {r["symbol"] for r in symbols if r["state"] == "D"}
    imports = {r["symbol"] for r in symbols if r["state"] == "U"} - defined
    counts = {tier: Counter() for tier in TIERS}
    rows = ["symbol\ttier\texpected\tactual\tstatus"]
    failures = []
    seen = set()
    for r in surface:
        name, tier, want = r["symbol"], r["tier"], r["kind"]
        if not name or name in seen or want not in ("class", "func", "data"):
            raise ValueError(f"invalid row: {r}")
        seen.add(name)
        if tier == "spi":
            tier = "spi-imported" if name in imports else "spi-other"
        got = actual.get(name)
        status = "absent" if got is None else "present" if got == want else "wrong-kind"
        counts[tier][status] += 1
        rows.append("\t".join((name, tier, want, got or "-", status)))
        if tier in ("public", "abi") and status != "present":
            failures.append(f"{tier} {name} {status}")
    if not seen:
        raise ValueError("empty surface")
    return "\n".join(rows) + "\n", counts, failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dylib", type=Path)
    parser.add_argument("results", type=Path, help="N01-3 results directory")
    args = parser.parse_args()
    report, counts, failures = grade(read(args.results / "objc-surface.tsv"),
                                     read(args.results / "symbols.tsv"), exports(args.dylib))
    sys.stdout.write(report)
    for tier, count in counts.items():
        print(tier, *(f"{key}={count[key]}" for key in STATES), file=sys.stderr)
    print("FAIL" if failures else "PASS", *failures, sep="\n", file=sys.stderr)
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(main())
