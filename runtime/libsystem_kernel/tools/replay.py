#!/usr/bin/env python3
"""Check pinned I02-1 reports, then remove unlink and replay libsystem_c."""
import csv
import hashlib
import json
from pathlib import Path
import sys
import tempfile

sys.dont_write_bytecode = True
here = Path(__file__).resolve().parents[1]
pinned, out = (Path(p).resolve() for p in sys.argv[1:])
source = (pinned / "gaps.json").read_bytes()
if hashlib.sha256(source).hexdigest() != "62eb665d77e9c0e8cf7f9fb6eff99a484e2b5343844dafe07aeb263397af23a2":
    raise ValueError("need I02-1 at f68c3c84")
sys.path.insert(0, str(pinned))
import relink

relink.pins(out)
before = json.loads(source)
after = json.loads((out / "gaps.json").read_text())
with (here / "owners.tsv").open() as f:
    rows = list(csv.DictReader(f, delimiter="\t"))
assigned = {r["symbol"] for r in rows if r["owner"] == "libsystem_kernel"}
names = {m["symbol"] for r in before["rows"] for m in r["missing"]}
if len(rows) != 123 or {r["symbol"] for r in rows} != names:
    raise ValueError("owners.tsv differs from pinned inventory")
for a, b in zip(before["rows"], after["rows"], strict=True):
    expected = {m["symbol"] for m in a["missing"]} - assigned
    actual = {m["symbol"] for m in b["missing"]}
    if a["name"] != b["name"] or actual != expected:
        raise ValueError(f"{a['name']} unexpected differences {actual ^ expected}")
    print(b["name"], b["link"], len(a["missing"]), "->", len(actual))
failed = sum(r["link"] == "failed" for r in after["rows"])
if failed >= 10:
    raise ValueError("no reduction in failed relinks")
print(f"PASS {len(assigned)} resolved, 10 -> {failed} failed links")

build = out / "build"
target = relink.image("libsystem_c")["image"]
driver = relink.edges(build, [target])[target]
with tempfile.TemporaryDirectory(dir=out) as tmp:
    dest = Path(tmp)
    mutant = relink.L04["build"](str(dest / "without"), "drop_unlink")
    if relink.link(build, driver, "libsystem_c", dest, mutant):
        raise ValueError("mutant linked")
    missing = relink.unresolved(dest / "libsystem_c.log")
    baseline = next(r for r in after["rows"] if r["name"] == "libsystem_c")
    if missing != {"_unlink"} | {m["symbol"] for m in baseline["missing"]}:
        raise ValueError(f"unexpected mutant diagnostics {missing}")
    print("PASS libsystem_c drop_unlink restores exactly _unlink")
