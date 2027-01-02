"""Compare compiler definitions with the repository's Ghostty symbol inventory."""
import argparse
import csv
from pathlib import Path
import subprocess

here = Path(__file__).resolve().parent
matrix = here.parents[2] / "v2-demand/matrix.tsv"
overlay = "_$s10Foundation17URLResourceValuesV22UniformTypeIdentifiersE07contentE0AD6UTTypeVSgvg"
with matrix.open() as f:
    demand = {r["symbol"] for r in csv.DictReader(f, delimiter="\t")
              if "ghostty" in r["app_ids"].split(",") and
              r["lib"].endswith("/Foundation.framework/Versions/C/Foundation") and
              r["symbol"].startswith(("_$s10Foundation3URLV", "_$s10Foundation13URLComponentsV",
                                      "_$s10Foundation17URLResourceValuesV"))}
if len(demand) != 41:
    raise SystemExit("expected 41 URL imports")


def defined(path):
    rows = subprocess.check_output([args.nm, "-g", "--defined-only", path], text=True)
    return {"_" + s if s.startswith("$s") else s
            for row in rows.splitlines() if row.strip() for s in [row.split()[-1]]}


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("foundation", type=Path)
parser.add_argument("--overlay", type=Path)
parser.add_argument("--nm", default="llvm-nm")
args = parser.parse_args()
symbols = defined(args.foundation)
if demand - symbols:
    raise SystemExit("missing " + str(sorted(demand - symbols)))
if overlay in symbols:
    raise SystemExit("contentType belongs to UniformTypeIdentifiers")
print("PASS 41 Foundation URL definitions")
if args.overlay:
    other = defined(args.overlay)
    if overlay not in other or other & demand:
        raise SystemExit("incorrect UniformTypeIdentifiers ownership")
    print("PASS separate UniformTypeIdentifiers contentType definition")
