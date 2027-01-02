"""Run Linux string behavior or compare shared Foundation and overlay object symbols."""
import argparse
import csv
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
MATRIX = HERE.parents[2] / "v2-demand/matrix.tsv"
PREFIXES = ("_$sSS10FoundationE", "_$sSy10FoundationE", "_$sSn10FoundationSS5Index",
            "_$sSo8NSStringC10Foundation", "_$s10Foundation12CharacterSetV")


def definitions(nm, paths):
    found = set()
    for path in paths:
        rows = subprocess.check_output([nm, "-g", "--defined-only", path], text=True)
        for row in rows.splitlines():
            if row.strip():
                name = row.split()[-1]
                found.add("_" + name if name.startswith("$s") else name)
    return found


def check_objects(args):
    with MATRIX.open() as matrix:
        demand = [r for r in csv.DictReader(matrix, delimiter="\t")
                  if "ghostty" in r["app_ids"].split(",")]
    strings = {r["symbol"] for r in demand
               if r["lib"].endswith("/Foundation.framework/Versions/C/Foundation")
               and r["symbol"].startswith(PREFIXES)
               and "AttributedString" not in r["symbol"] and "LocalizationValue" not in r["symbol"]}
    uti = {r["symbol"] for r in demand if r["lib"].endswith("/libswiftUniformTypeIdentifiers.dylib")}
    if len(strings) != 26 or len(uti) != 18:
        raise SystemExit("unexpected inventory")
    if args.no_data:
        strings = {s for s in strings if "E4data8encoding" not in s}
    providers = [("Foundation", args.foundation, strings, uti)]
    if args.overlay:
        providers.append(("UniformTypeIdentifiers", [args.overlay], uti, strings))
    for name, paths, required, foreign in providers:
        names = definitions(args.nm, paths)
        if required - names or foreign & names:
            raise SystemExit(f"{name} missing {sorted(required - names)}, misplaced {sorted(foreign & names)}")
        print(f"PASS {name} {len(required)} required definitions")


def behavior():
    with tempfile.TemporaryDirectory() as directory:
        executable = Path(directory) / "strings"
        subprocess.run(["swiftc", "-D", "TIROL_STRING_HOST", "-module-name", "StringCheck",
                        "String.swift", "StringData.swift", "Host.swift", "main.swift",
                        "-o", executable], cwd=HERE, check=True)
        subprocess.run([executable], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--foundation", type=Path, nargs="+")
    parser.add_argument("--overlay", type=Path)
    parser.add_argument("--no-data", action="store_true")
    parser.add_argument("--nm", default="llvm-nm")
    args = parser.parse_args()
    if args.foundation:
        check_objects(args)
    elif args.overlay or args.no_data:
        parser.error("--foundation required for object checks")
    else:
        behavior()
