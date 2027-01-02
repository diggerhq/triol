# SPDX-License-Identifier: Apache-2.0
"""Host Date behavior and object-only ARM64 ABI checks against pinned Ghostty."""
import argparse
import csv
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path[:0] = [str(HERE.parent), str(ROOT / "integration/ghostty")]
from swift_interface import prepare
import probe

ID = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
PREFIX = "_$s10Foundation4DateV"
SOURCE = HERE / "Date.swift"


def output(*args):
    return subprocess.check_output(args, text=True).splitlines()


def required(thin):
    data = thin.read_bytes()
    probe.require_equal("Ghostty", hashlib.sha256(data).hexdigest(), probe.PIN["sha256"])
    probe.require_equal("ordinal 4", probe.macho.read(data)["dylibs"][3]["name"], ID)
    rows = [(i, name, lib, weak) for i, (name, lib, weak) in enumerate(probe.chained(data))
            if name.startswith(PREFIX)]
    with (ROOT / "research/v2-demand/matrix.tsv").open() as f:
        names = {row["symbol"] for row in csv.DictReader(f, delimiter="\t")
                 if row["lib"] == ID and row["symbol"].startswith(PREFIX)
                 and "ghostty" in row["app_ids"].split(",")}
    probe.require_equal("date demand", len(names), 18)
    probe.require_equal("date slots", rows, [(528+i, n, 4, False) for i, n in enumerate(sorted(names))])
    return names


def host(work):
    lib = work / "libTestDates.so"
    # Rename only the Linux module so the client can compare the real Foundation.
    subprocess.run(["swiftc", "-O", "-parse-as-library", "-enable-library-evolution",
                    "-module-name", "TestDates", "-emit-module", "-emit-module-path",
                    work / "TestDates.swiftmodule", "-emit-library", SOURCE, "-o", lib], check=True)
    client = work / "client"
    args = ["swiftc", "-I", work, HERE / "Client.swift", "-o", client]
    negative = subprocess.run(args, text=True, capture_output=True)
    if not negative.returncode or client.exists() or "$s9TestDates4DateV" not in negative.stderr:
        raise ValueError("unexpected missing-provider control: " + negative.stderr)
    subprocess.run([*args, lib], check=True)
    for zone in ("UTC", "America/Los_Angeles"):
        subprocess.run([client], env=dict(os.environ, TZ=zone), check=True)


def diagnostic(work, names):
    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    swift = ["swiftc", "-frontend", "-O", "-target", target, "-I", work,
             "-I", HERE / "interop", "-I", HERE / "diagnostic",
             "-disable-implicit-concurrency-module-import",
             "-disable-implicit-string-processing-module-import",
             "-parse-as-library"]
    provider = [*swift, "-enable-library-evolution", "-module-name", "Foundation", SOURCE]
    obj, ir = work / "Date.o", work / "Date.ll"
    for action, dest in [("-emit-object", obj), ("-emit-ir", ir),
                         ("-emit-module", work / "Foundation.swiftmodule")]:
        subprocess.run([*provider, action, "-o", dest], check=True)
    public = {line.split()[-1] for line in output("llvm-nm", "-gmU", obj)
              if "private external" not in line}
    probe.require_equal("missing definitions", sorted(names - public), [])
    client = work / "Consumer.o"
    subprocess.run([*swift, "-module-name", "Consumer", HERE / "Consumer.swift",
                    "-emit-object", "-o", client], check=True)
    used = {s for s in output("llvm-nm", "-gu", client) if s.startswith(PREFIX)}
    probe.require_equal("independent arm64 client", sorted(used), sorted(names))
    deps = set(output("llvm-nm", "-gu", obj))
    needed = {"_CFAbsoluteTimeGetCurrent", "_OBJC_CLASS_$_NSDate", "_OBJC_CLASS_$_NSDateFormatter"}
    probe.require_equal("clock and Objective-C dependencies", sorted(needed - deps), [])
    definitions = ir.read_text().splitlines()
    checks = {
        "ACycfC": ["swiftcc void", "sret("],
        "18addingTimeInterval": ["swiftcc void", "sret(", "double", "swiftself"],
        "1loiy": ["swiftcc i1", "ptr noalias", ", ptr"],
        "1goiy": ["swiftcc i1", "ptr noalias", ", ptr"],
        "17timeIntervalSince": ["swiftcc double", "swiftself"],
        "19_bridgeToObjectiveC": ["swiftcc ptr", "swiftself"],
        "36_unconditionallyBridge": ["swiftcc void", "sret("],
        "11FormatStyleV0bD0V11abbreviated": ["swiftcc void", "sret("],
        "11FormatStyleV04TimeD0V7omitted": ["swiftcc void", "sret("],
        "9formatted": ["swiftcc { i64, ptr }", "swiftself"],
    }
    for stem, attrs in checks.items():
        name, = (n for n in names if n.startswith(PREFIX + stem))
        line, = (s for s in definitions if s.startswith("define ") and f'@"{name[1:]}"(' in s)
        if not all(attr in line for attr in attrs):
            raise ValueError(line)
    print("18 ARM64 definitions and client imports, ten calling convention checks and clock/ObjC dependencies passed")


def linked(image, names):
    probe.require_equal("Foundation", probe.macho.read(image.read_bytes())["id"], ID)
    exports = {line.split()[1] for line in output("llvm-objdump", "--macho", "--exports-trie", image)
               if line.startswith("0x")}
    probe.require_equal("missing Date exports", sorted(names - exports), [])
    print("18 direct Date exports in shared Foundation")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("thin", type=Path)
    parser.add_argument("--linked", type=Path)
    args = parser.parse_args()
    names = required(args.thin)
    if args.linked:
        linked(args.linked, names)
    else:
        with tempfile.TemporaryDirectory() as tmp:
            host(Path(tmp))
            diagnostic(Path(tmp), names)
