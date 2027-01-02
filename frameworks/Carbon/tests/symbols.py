"""Check tests/symbols.tsv against E04's ranking for X04 (Carbon rows).

Usage: symbols.py <research/v2-demand/ranked/X04.tsv> <tests/symbols.tsv>
Every Carbon symbol E04 ranks must be listed exactly once, with the same
app count; a trap name is the symbol without its underscore, lower-cased,
and must fit the T0 UNSUPPORTED grammar [0-9a-z_]{1,32}."""
import csv
import re
import sys

CARBON = "/System/Library/Frameworks/Carbon.framework/Versions/A/Carbon"


def main(ranked, listed):
    want = {}
    with open(ranked, newline="") as f:
        for r in csv.DictReader(f, delimiter="\t"):
            if r["lib"] == CARBON:
                want[r["symbol"]] = r["apps"]
    have = {}
    errors = []
    with open(listed, newline="") as f:
        for r in csv.DictReader(f, delimiter="\t"):
            s = r["symbol"]
            if s in have:
                errors.append(f"duplicate {s}")
            have[s] = r
            if r["status"] == "trap":
                name = s.lstrip("_").lower()
                if r["trap"] != name or not re.fullmatch(r"[0-9a-z_]{1,32}", name):
                    errors.append(f"bad trap name for {s}: {r['trap']}")
            elif r["status"] != "implemented" or r["trap"] != "-":
                errors.append(f"bad status for {s}")
    for s, apps in want.items():
        if s not in have:
            errors.append(f"ranked but not listed: {s}")
        elif have[s]["apps"] != apps:
            errors.append(f"app count drift for {s}: {have[s]['apps']} != {apps}")
    for s in have:
        if s not in want:
            errors.append(f"listed but not ranked: {s}")
    if not want:
        errors.append("no Carbon rows in the ranking")
    for e in errors:
        print("FAIL", e)
    if errors:
        return 1
    n = sum(1 for r in have.values() if r["status"] == "trap")
    print(f"symbols: {len(want)} ranked, {len(want) - n} implemented, {n} trap")
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:3]))
