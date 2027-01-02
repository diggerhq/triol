#!/usr/bin/env python3
"""R03-1 Linux host verifier. Never fall back from Darling to Swift."""
import argparse
import csv
import hashlib
from pathlib import Path
import os
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
PIN = "df9f05c082558e9276fcea33d299b2d5c9d71de4"
ROOT = "frameworks/CoreFoundation"
CONTROL = "numeric-file2-file10"


def run(*args):
    subprocess.run(args, cwd=HERE, check=True)


def output(*args):
    return subprocess.check_output(args, cwd=HERE, text=True)


def imports(tmp, cc):
    # Read only Git objects. Shallow Actions checkouts may lack the PR commit.
    if subprocess.run(["git", "cat-file", "-e", PIN], cwd=HERE).returncode:
        run("git", "fetch", "--no-tags", "--no-write-fetch-head", "--depth=1",
            "https://github.com/diggerhq/triol.git", PIN)
    for name in ("probe/cf_api.h", "tools/check_probe.py", "tools/tree_digest.py",
                 "upstream/fetch.sh", "upstream/darling.json"):
        dest = tmp / name
        dest.parent.mkdir(exist_ok=True)
        dest.write_text(output("git", "show", f"{PIN}:{ROOT}/{name}"))
    run(*cc, "-c", "suite.c", "-o", tmp / "suite.o")
    symbols = [line.split()[-1] for line in output("nm", "-u", tmp / "suite.o").splitlines()]
    # R03 expects Mach-O spelling. Only CF imports are relevant to this check.
    (tmp / "symbols").write_text("".join("_" + name + "\n" for name in symbols
                                        if name.startswith(("CF", "kCF"))))
    run("sh", tmp / "upstream/fetch.sh", tmp / "upstream/darling.json", tmp / "darling")
    run("python3", "-I", tmp / "tools/check_probe.py", "imports.json",
        tmp / "darling", tmp / "symbols")


def exercise(tmp, cc, library):
    print(library, hashlib.sha256(library.read_bytes()).hexdigest(), flush=True)
    link = [tmp / "suite.o", library, f"-Wl,-rpath,{library.parent}"]
    run(*cc, *link, "-o", tmp / "positive")
    run(*cc, "mutant.c", *link, "-Wl,--wrap=CFStringCompare", "-o", tmp / "mutant")
    run(tmp / "positive")
    with (HERE / "compare.tsv").open(encoding="utf-8") as stream:
        vectors = list(csv.reader(stream, delimiter="\t"))
    if len(vectors) != 7 or len({row[0] for row in vectors}) != 7:
        raise SystemExit("missing or duplicate comparison")
    for row in vectors:
        name, left, right, flags, expected = row
        if not flags.isdecimal() or expected not in ("-1", "0", "1"):
            raise SystemExit(f"bad comparison: {row}")
        run(tmp / "positive", *row)
    control, = [row for row in vectors if row[0] == CONTROL]
    result = subprocess.run([tmp / "mutant", *control], capture_output=True, text=True)
    if result.returncode != 1 or result.stderr != f"FAIL {CONTROL} expected -1 got 1\n":
        raise SystemExit(f"unexpected mutant result: {result}")
    print("REJECTED mutant:", result.stderr.strip())


def main():
    parser = argparse.ArgumentParser()
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--imports", action="store_true", help="source definitions only")
    modes.add_argument("--comparator", type=Path, help="Linux Swift libFoundation.so")
    modes.add_argument("--library", type=Path, help="Linux CF library under test")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        tmp = Path(directory)
        cc = [os.getenv("CC", "cc"), "-std=c11", "-Wall", "-Wextra", "-Werror",
              "-I", tmp / "probe"]
        imports(tmp, cc)
        if args.imports:
            print("Source check only. No runtime exercised.")
            return
        exercise(tmp, cc, (args.comparator or args.library).resolve(strict=True))
        print("PASS", "comparator only" if args.comparator else "supplied host library")


if __name__ == "__main__":
    main()
