# SPDX-License-Identifier: Apache-2.0
"""Compare Linux clients, ARM64 ABI and optionally the SDK owner's link."""
import argparse
import csv
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from build import ID, SOURCE, exports, imports, output, probe
from link.swift_interface import prepare


def required(thin):
    # #857 checks the digest, ordinal and baseline resource slots.
    original = imports(thin)
    names = {name for i, (name, ordinal, weak) in enumerate(probe.chained(thin.read_bytes()))
             if ordinal == 4 and not weak and (i == 409 or 622 <= i <= 638)}
    with (HERE.parents[3] / "v2-demand/matrix.tsv").open() as f:
        matrix = {r["symbol"] for r in csv.DictReader(f, delimiter="\t")
                  if r["lib"] == ID and "ghostty" in r["app_ids"].split(",")
                  and r["symbol"].startswith("_$s") and "Duration" in r["symbol"]}
    probe.require_equal("Duration count", len(names), 18)
    probe.require_equal("Duration matrix", sorted(names), sorted(matrix))
    return names, original


def run(*args):
    subprocess.run(args, check=True, timeout=120)


def check(thin, work, image):
    names, original = required(thin)
    sources = [SOURCE, HERE / "DurationUnits.swift"]
    common = ["-enable-library-evolution", "-module-name", "Foundation", "-parse-as-library"]
    client, reference = work / "client", work / "reference"
    run("swiftc", "-D", "REFERENCE", HERE / "Client.swift", "-o", reference)
    lib = work / "libDurationTest.so"
    run("swiftc", "-O", *common, "-emit-library", "-emit-module", "-emit-module-path",
        work / "Foundation.swiftmodule", *sources, "-o", lib)
    for src in [SOURCE.parent / "Client.swift", HERE / "Client.swift"]:
        run("swiftc", "-I", work, lib, src, "-o", client)
        if src.parent == HERE:
            probe.require_equal("en_US abbreviated", output(client), output(reference))
        else:
            run(client)
    print("PASS resource client and en_US Duration comparison")

    target = "arm64-apple-macosx14.0"
    root = prepare(work, target)
    swift = ["swiftc", "-frontend", "-O", "-target", target, "-I", work,
             "-disable-objc-interop", "-disable-implicit-concurrency-module-import",
             "-disable-implicit-string-processing-module-import", *common]
    obj, ir = work / "Foundation.o", work / "Foundation.ll"
    for action, dest in [("-emit-object", obj), ("-emit-ir", ir)]:
        run(*swift, action, *sources, "-o", dest)
    public = {r.split()[-1] for r in output("llvm-nm", "-gmU", obj) if "private external" not in r}
    probe.require_equal("missing ARM64 definitions", sorted((names | original) - public), [])
    definitions = ir.read_text().splitlines()
    for name in names:
        if not name.endswith(("vgZ", "tFZ", "RtzlF")):
            continue
        line, = (r for r in definitions if r.startswith("define ") and f'@"{name[1:]}"(' in r)
        probe.require_equal(name, "swiftcc void" in line and "sret(" in line, True)
        params = re.findall(r"(?:^|, )(ptr|i64|i8) ", line.split('"(')[1])
        if name.endswith("RtzlF"):
            probe.require_equal("style, Duration, metadata, witness", params,
                                ["ptr", "ptr", "i64", "i64", "ptr", "ptr"])
        elif name.endswith("tFZ"):
            probe.require_equal("units and optional Int flags", params,
                                ["ptr", "ptr", "ptr", "i64", "i8", "ptr", "i64", "i8", "ptr"])
    undefined = set(output("llvm-nm", "-guj", obj))
    core = set(output("llvm-nm", "-D", "-gjU", root / "linux/libswiftCore.so"))
    other = sorted(n for n in undefined if n[1:] not in core)
    probe.require_equal("non-core dependencies", other, ["_malloc_size", "_memmove"])
    print("PASS 18 Duration and 10 resource definitions, ARM64 signatures and dependency check")
    if image:
        providers = exports(image)
        missing = sorted(n for n in names | original if providers.get(n) != "direct")
        probe.require_equal("missing direct SDK exports", missing, [])
        print("PASS 28 direct Foundation exports")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--thin", type=Path, required=True)
    parser.add_argument("--image", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        check(args.thin, Path(tmp), args.image)
