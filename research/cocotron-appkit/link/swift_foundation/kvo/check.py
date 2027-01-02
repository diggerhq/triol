# SPDX-License-Identifier: Apache-2.0
"""Exercise a Swift token with GNUstep setters and inspect the Darwin ABI."""
import argparse
import csv
import os
from pathlib import Path
import shlex
import subprocess as sp
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from build import ID, SOURCE, exports, imports, probe
from link.combine import symbols
from link.swift_interface import prepare


def required(thin):
    baseline = imports(thin)
    slots = {469, 470, 478, 479, 480, 607}
    names = {n for i, (n, ordinal, weak) in enumerate(probe.chained(thin.read_bytes()))
             if i in slots and ordinal == 4 and not weak}
    with (HERE.parents[3] / "v2-demand/matrix.tsv").open() as f:
        matrix = {row["symbol"] for row in csv.DictReader(f, delimiter="\t")
                  if row["lib"] == ID and "ghostty" in row["app_ids"].split(",")
                  and "KeyValue" in row["symbol"] and row["symbol"].startswith("_$s")}
    probe.require_equal("KVO", len(names), 6)
    probe.require_equal("matrix", sorted(names), sorted(matrix))
    return baseline | names


def flags(env, opt):
    return shlex.split(os.getenv(env) or sp.check_output(["gnustep-config", opt], text=True))


def host(work):
    def run(*args):
        sp.run(args, cwd=work, check=True, timeout=90)

    objc = flags("GNUSTEP_OBJC_FLAGS", "--objc-flags")
    libs = flags("GNUSTEP_BASE_LIBS", "--base-libs")
    run("clang", *objc, "-fobjc-arc", "-fblocks", "-c", HERE / "Registration.m", HERE / "Fixture.m")
    run("clang", "-shared", "Registration.o", "Fixture.o", *libs, "-o", "libFixture.so")
    run("swiftc", "-O", "-parse-as-library", "-import-objc-header", HERE / "Fixture.h",
        "-I", HERE / "interop", "-Xcc", "-fblocks", HERE / "KVO.swift", HERE / "Client.swift",
        "-L", work, "-lFixture", "-lBlocksRuntime", "-Xlinker", "-rpath", "-Xlinker", work,
        "-Xlinker", "--export-dynamic", "-o", "client")
    run(work / "client")
    # Suppressing callbacks alone leaves a stale KVO registration.
    source = (HERE / "Registration.m").read_text()
    removal = "[object removeObserver:self forKeyPath:_key];"
    probe.require_equal("removal site", source.count(removal), 1)
    (work / "Missing.m").write_text(source.replace(removal, ""))
    run("clang", *objc, "-fobjc-arc", "-fblocks", "-I", HERE, "-c", "Missing.m")
    run("clang", "-shared", "Missing.o", "Fixture.o", *libs, "-o", "libFixture.so")
    mutant = sp.run([work / "client"], cwd=work, timeout=15)
    probe.require_equal("missing observer removal", mutant.returncode, 79)
    print("PASS detected skipped removeObserver")


def diagnostic(work, expected):
    target = "arm64-apple-macosx15.0"
    prepare(work, target)
    flags = ["swiftc", "-frontend", "-O", "-target", target, "-I", work,
             "-I", HERE / "interop", "-I", HERE / "diagnostic", "-parse-as-library",
             "-disable-implicit-concurrency-module-import",
             "-disable-implicit-string-processing-module-import", "-enable-library-evolution"]
    provider = [*flags, "-module-name", "Foundation", SOURCE, HERE / "KVO.swift"]
    for action, suffix in [("object", "o"), ("module", "swiftmodule"), ("ir", "ll")]:
        sp.run([*provider, "-emit-" + action, "-o", work / ("Foundation." + suffix)], check=True)
    sp.run([*flags, "-module-name", "Consumer", HERE / "Client.swift", "-emit-object",
            "-o", work / "Client.o"], check=True)
    sp.run(["clang", "-target", target, "-O2", "-fobjc-arc", "-fblocks", "-I", HERE / "diagnostic",
            "-c", HERE / "Registration.m", "-o", work / "Registration.o"], check=True)
    public, needs = symbols(work / "Foundation.o")
    bridge, _ = symbols(work / "Registration.o")
    _, consumer = symbols(work / "Client.o")
    probe.require_equal("definitions", sorted(expected - public), [])
    calls = {n for n in needs if n.startswith("_TirolKVO")}
    probe.require_equal("linked bridge calls", len(calls & bridge), 3)
    probe.require_equal("consumer KVO references", len(consumer & expected) >= 4, True)
    lines = (work / "Foundation.ll").read_text().splitlines()
    for marker, attrs in [
        ("PAAE7observe_", ["swiftcc ptr", "i64", "noalias swiftself"]),
        ("ObservedChangeV03newC0xSgvg", ["swiftcc void", "sret(", "swiftself"]),
        ("ObservationC10invalidateyyFTj", ["swiftcc void", "swiftself"]),
    ]:
        line, = (s for s in lines if s.startswith("define swiftcc") and marker in s)
        probe.require_equal(marker, all(a in line for a in attrs), True)
    print("PASS ARM64 consumer, bridge, six KVO imports and ten localization imports")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--thin", type=Path, required=True)
    parser.add_argument("--image", type=Path)
    args = parser.parse_args()
    expected = required(args.thin)
    if args.image:
        table = exports(args.image)
        probe.require_equal("SDK exports", sorted(n for n in expected if table.get(n) != "direct"), [])
        print("PASS direct KVO and localization exports")
    else:
        with tempfile.TemporaryDirectory() as tmp:
            host(Path(tmp))
            diagnostic(Path(tmp), expected)
