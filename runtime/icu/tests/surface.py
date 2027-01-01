"""Compare R04 to the read-only N01-3-2 ICU surface at 062acbfd."""
import csv
import hashlib
import json
from pathlib import Path
import sys

DIGEST = "6f419f9d6a25444d02e6a4bb58974e548bb3de35f90969e9ecae9a2c6e017335"
VECTOR = Path(__file__).resolve().parents[1] / "vectors/exports.json"


def check(vector, surface=None):
    exports = set(json.loads(vector.read_text())["symbols"])
    required = {"_ubrk_safeClone"}
    if surface:
        data = surface.read_bytes()
        if hashlib.sha256(data).hexdigest() != DIGEST:
            sys.exit("wrong N01-3-2 libicucore.tsv digest")
        rows = list(csv.DictReader(data.decode().splitlines(), delimiter="\t"))
        required.update(row["symbol"] for row in rows if not row["tier"].startswith("extension-"))
        gaps = {row["symbol"] for row in rows} - required
        if gaps & exports:
            sys.exit(f"update documented extension gaps: {sorted(gaps & exports)}")
        print(f"{len(required & exports)}/{len(rows)} present, documented gaps: {sorted(gaps)}")
    if missing := required - exports:
        sys.exit(f"missing ICU exports: {sorted(missing)}")
    print("_ubrk_safeClone present")


if __name__ == "__main__":
    check(Path(sys.argv[2]) if len(sys.argv) > 2 else VECTOR,
          Path(sys.argv[1]) if len(sys.argv) > 1 else None)
