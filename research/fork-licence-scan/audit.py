"""Join I04's compiled inputs with I04-1's per-tree I01 scan results."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
CHOICE = HERE.parent / "userland-choice"
SCANS = HERE.parent / "userland-licence-scan"
sys.path.insert(0, str(SCANS))
import scan  # reuse I04-1's target split for libc and libsystem


def require(condition, name):
    if not condition:
        raise ValueError(name)


def generate(selection, reports):
    manifest = scan.forks()
    libraries = {k: v for k, v in selection.items() if v["base"].startswith("Darling fork ")}
    inputs = scan.load(CHOICE / "inputs/darling-source-licences.json")["files"]
    excluded = tuple(f["path"] + "/" for f in manifest["not_forks"])
    expected = {p for p in inputs if not p.startswith(("build/", *excluded))}
    seen = set()
    result = {}
    for fork in manifest["forks"]:
        if fork["kind"] == "tirol":
            continue
        name = fork["fork"]
        report = reports[name]
        for key in ("fork", "path", "revision", "dylibs", "kind", "url"):
            require(report[key] == fork[key], f"{name}: wrong {key}")
        require(report["v"] == 0 and report["tool"] == scan.TOOL, f"{name}: scan version")
        if name == "compiler-rt":
            for path, row in report["files"].items():
                stock = report["stock_differences"].get(path, row)
                for expr in (stock[0], row[0]):
                    require(not re.search(r"\bGPL-3\.0", expr), f"{name}/{path}: review {expr}")
        for lib in fork["dylibs"]:
            require(lib in libraries, f"{name}: unexpected target {lib}")
            entry = result.setdefault(lib, {"reports": [], "files": {}})
            entry["reports"].append(name + ".json")
            for rel in scan.library_files(report, lib):
                path = fork["path"] + "/" + rel
                require(path not in seen, f"duplicate input {path}")
                seen.add(path)
                expr = report["files"][rel][0]
                require(expr and " OR " not in expr, f"{path}: unsupported expression {expr}")
                entry["files"][path] = expr

    require(seen == expected, f"compiled paths differ: {sorted(seen ^ expected)[:5]}")
    require(result.keys() == libraries.keys(), f"missing targets {libraries.keys() - result.keys()}")
    for lib, entry in result.items():
        target = libraries[lib]
        pins = {r["path"] + "@" + r["revision"][:12] for r in reports.values()
                if lib in r["dylibs"]}
        require(target["base"].removeprefix("Darling fork ") in pins, f"{lib}: wrong base")
        counts = Counter(entry["files"].values())
        require(counts and dict(counts) == target["files_by_licence"], f"{lib}: file counts")
        # I04 excludes unresolved files from the conjunction and tracks them separately.
        terms = {term for expr in counts if expr != "NOASSERTION" for term in expr.split(" AND ")}
        label = target["licence"]
        require(set(label.split(" AND ")) == (terms or {"NOASSERTION"}),
                f"{lib}: {label} disagrees with {sorted(terms)}")
        entry["licence"] = label
    cf = next(row for row in result.values() if "corefoundation.json" in row["reports"])
    gpl = {p for p, expr in cf["files"].items() if expr == "GPL-3.0-or-later"}
    reference = set((CHOICE / "cf-gpl-files.txt").read_text().splitlines())
    require(gpl == reference, f"CoreFoundation GPL mismatch: {sorted(gpl ^ reference)}")
    return {"v": 0, "map": result}


def compare(actual, expected):
    require(actual["v"] == 0, "table version")
    left, right = actual["map"], expected["map"]
    require(left.keys() == right.keys(), f"targets differ: {left.keys() ^ right.keys()}")
    for lib, row in right.items():
        got = left[lib]
        for path in sorted(got["files"].keys() | row["files"].keys()):
            a, b = got["files"].get(path), row["files"].get(path)
            require(a == b, f"{lib}: {path}: got {a}, scan says {b}")
        require(got == row, f"{lib}: label or report mismatch")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--map", type=Path, default=CHOICE / "license-map.json")
    parser.add_argument("--table", type=Path, default=HERE / "table.json")
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    data = generate(scan.load(args.map)["map"], scan.reports())
    if args.write:
        args.table.write_text(json.dumps(data, indent=1, sort_keys=True) + "\n")
    compare(scan.load(args.table), data)
    counts = Counter(expr for row in data["map"].values() for expr in row["files"].values())
    print(f'I04-3: {len(data["map"])} targets, {sum(counts.values())} files, '
          f'{counts["NOASSERTION"]} unresolved, all labels agree')


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, ValueError) as error:
        sys.exit(f"FAIL: {error}")
