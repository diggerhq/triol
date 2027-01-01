"""Compare real C03 and one deliberately weakened build against the same manifest."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

from generate import generate


def snapshot(directory):
    return {p.relative_to(directory): p.read_bytes() for p in directory.rglob("*") if p.is_file()}


def check(tmp, revision):
    root = tmp / "first"
    generate(root, revision)
    generate(tmp / "second", revision)
    if snapshot(root) != snapshot(tmp / "second"):
        sys.exit("fixture trees differ")
    raw = (root / "manifest.json").read_bytes()
    print("reproducible manifest sha256", hashlib.sha256(raw).hexdigest(), flush=True)
    cases = json.loads(raw)["cases"]
    recipes = "\n".join(f"{k} {v['plan_from']} {v['edit']}" for k, v in cases.items())
    linker = tmp / "runtime/linker"

    def run(label):
        results = tmp / label
        subprocess.run(
            ["cargo", "test", "--offline", "--locked", "--test", "uuid"],
            cwd=linker, check=True,
            env=dict(os.environ, UUID_CASES=str(root), UUID_RESULTS=str(results),
                     UUID_RECIPES=recipes, CARGO_TARGET_DIR=str(tmp / "target")),
        )
        actual = dict(line.split() for line in results.read_text().splitlines())
        if actual.keys() != cases.keys():
            sys.exit("incomplete verdicts")
        mismatches = {}
        for name, case in cases.items():
            if actual[name] != case["expected"]:
                mismatches[name] = (case["expected"], actual[name])
            if label == "original" or name in mismatches:
                print(label, name, actual[name], flush=True)
        return mismatches

    errors = run("original")
    if errors:
        sys.exit(f"validator discrepancies: {errors}")
    path = linker / "src/lib.rs"
    source = path.read_text()
    guard = "if seen_uuid || size != 24 {"
    if source.count(guard) != 1:
        sys.exit("duplicate guard changed")
    path.write_text(source.replace(guard, "if (seen_uuid && false) || size != 24 {"))
    errors = run("mutant")
    if errors != {"duplicate_uuid": ("image_mismatch", "accept")}:
        sys.exit(f"unexpected mutation results: {errors}")
    print("caught duplicate_uuid: expected image_mismatch, observed accept")


check(Path(sys.argv[1]).resolve(), sys.argv[2])
