# SPDX-License-Identifier: Apache-2.0
"""Check Ghostty's three Swift Measurement symbols and two Objective-C classes."""
import argparse
import csv
import hashlib
import json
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
SLOTS = (413, 414, 601, 2683, 2684)
UNIT = HERE / "Measurement.swift"
RULES = "6b9a2062ecffb1a03688783424f36353391a0a900c70773d9e631998c721c26e"


def output(*args):
    return subprocess.check_output(args, text=True).splitlines()


def imports(thin):
    data = thin.read_bytes()
    probe.require_equal("Ghostty", hashlib.sha256(data).hexdigest(), probe.PIN["sha256"])
    probe.require_equal("ordinal 4", probe.macho.read(data)["dylibs"][3]["name"], ID)
    entries = probe.chained(data)
    names = []
    for slot in SLOTS:
        name, ordinal, weak = entries[slot]
        probe.require_equal(str(slot), (ordinal, weak), (4, False))
        names.append(name)
    with (ROOT / "research/v2-demand/matrix.tsv").open() as f:
        matrix = {r["symbol"] for r in csv.DictReader(f, delimiter="\t") if r["lib"] == ID
                  and "ghostty" in r["app_ids"].split(",")
                  and ("Measurement" in r["symbol"] or "NSUnitDuration" in r["symbol"])}
    probe.require_equal("Measurement matrix", sorted(names), sorted(matrix))
    return names


def host(work):
    work.mkdir()
    lib = work / "libMeasureProbe.so"
    subprocess.run(["swiftc", "-O", "-parse-as-library", "-enable-library-evolution",
                    "-module-name", "MeasureProbe", "-D", "TIROL_MEASUREMENT_HOST",
                    "-emit-module", "-emit-module-path", work / "MeasureProbe.swiftmodule",
                    "-emit-library", UNIT, HERE / "Host.swift", "-o", lib], check=True)
    client = work / "client"
    command = ["swiftc", "-I", work, HERE / "Client.swift", "-o", client]
    negative = subprocess.run(command, capture_output=True, text=True)
    if not negative.returncode or client.exists() or "11MeasurementV" not in negative.stderr:
        raise ValueError("unexpected omission: " + negative.stderr)
    subprocess.run([*command, lib], check=True)
    subprocess.run([client], check=True)


def rules(work, darling, icu):
    header = darling / "src/NSMeasurementFormatterRules.h"
    probe.require_equal("Darling rules", hashlib.sha256(header.read_bytes()).hexdigest(), RULES)
    paths = json.loads(subprocess.check_output(["swiftc", "-print-target-info"]))["paths"]
    swift = Path(paths["runtimeResourcePath"])
    (work / "unicode").symlink_to(swift / "_foundation_unicode")
    exe = work / "rules"
    subprocess.run(["clang", "-I", work, "-I", header.parent, "-I", swift, HERE / "Rules.c",
                    "-L", icu, f"-Wl,-rpath,{icu}", "-licui18n", "-licuuc", "-o", exe], check=True)
    subprocess.run([exe], check=True)


def diagnostic(work, args, names):
    init, descriptor, method = names[:3]
    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    locale = args.foundation / "locale"
    swift = ["swiftc", "-frontend", "-O", "-target", target, "-I", work,
             "-module-cache-path", work / "cache", "-I", HERE / "diagnostic",
             "-I", HERE / "interop", "-I", locale, "-disable-implicit-concurrency-module-import",
             "-disable-implicit-string-processing-module-import", "-parse-as-library"]
    sources = [args.foundation / "Localization.swift", locale / "Locale.swift", args.duration]
    if args.date:
        swift.extend(["-I", args.date / "interop"])
        sources.append(args.date / "Date.swift")
    provider = [*swift, "-module-name", "Foundation", "-enable-library-evolution", *sources]

    def defined(obj):
        return {row.split()[-1] for row in output("llvm-nm", "-gmU", obj)
                if "private external" not in row}

    old, new, ir = work / "base.o", work / "new.o", work / "new.ll"
    subprocess.run([*provider, "-emit-object", "-o", old], check=True)
    for action, dest in [("-emit-object", new), ("-emit-ir", ir),
                         ("-emit-module", work / "Foundation.swiftmodule")]:
        subprocess.run([*provider, UNIT, action, "-o", dest], check=True)
    base, full = defined(old), defined(new)
    probe.require_equal("overlap", sorted(base.intersection(names)), [])
    probe.require_equal("preserved definitions", sorted(base - full), [])
    probe.require_equal("new group", sorted(full.intersection(names)), sorted([init, descriptor, method]))
    undefined = set(output("llvm-nm", "-gu", new))
    probe.require_equal("box", "_OBJC_CLASS_$_NSMeasurement" in undefined, True)
    lines = ir.read_text().splitlines()
    for symbol, attrs in [(init, ["swiftcc void", "sret(", "double", "%UnitType"]),
                          (method, ["swiftcc { i64, ptr }", "%U,", "ptr swiftself"])]:
        line, = (s for s in lines if s.startswith("define ") and f'@"{symbol[1:]}"(' in s)
        if not all(attr in line for attr in attrs):
            raise ValueError(line)
    consumer = work / "consumer.o"
    subprocess.run([*swift, "-module-name", "Consumer", "-D", "MEASUREMENT_GUEST_TEST", HERE / "Consumer.swift",
                    "-emit-object", "-o", consumer], check=True)
    probe.require_equal("client imports", sorted(set(names).difference(
        output("llvm-nm", "-gu", consumer))), [])
    for path, selectors in [(consumer, ["milliseconds", "setUnitOptions:", "setLocale:"]),
                            (new, ["initWithDoubleValue:unit:", "stringFromMeasurement:"])]:
        data = path.read_bytes()
        for selector in selectors:
            probe.require_equal(selector, selector.encode() + b"\0" in data, True)
    print("ARM64 client and provider, selectors, omission and Duration preservation passed")


def linked(image, names):
    probe.require_equal("Foundation ID", probe.macho.read(image.read_bytes())["id"], ID)
    direct = {line.split()[1] for line in output("llvm-objdump", "--macho", "--exports-trie", image)
              if line.startswith("0x")}
    probe.require_equal("missing Measurement exports", sorted(set(names) - direct), [])
    print("five direct Foundation exports passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("thin", type=Path)
    parser.add_argument("--linked", type=Path)
    parser.add_argument("--foundation", type=Path, default=HERE.parent / "swift_foundation")
    parser.add_argument("--duration", type=Path)
    parser.add_argument("--date", type=Path)
    parser.add_argument("--darling", type=Path)
    parser.add_argument("--icu", type=Path)
    args = parser.parse_args()
    names = imports(args.thin)
    if args.linked:
        linked(args.linked, names)
    else:
        if not args.darling or not args.icu:
            parser.error("supply --darling DARLING_FOUNDATION --icu ICU_LIB")
        args.duration = args.duration or args.foundation / "duration/DurationUnits.swift"
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            host(work / "host")
            rules(work, args.darling, args.icu)
            diagnostic(work, args, names)
