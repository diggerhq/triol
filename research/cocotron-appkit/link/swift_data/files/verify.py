# SPDX-License-Identifier: Apache-2.0
"""Check the existing single-module Data build and its two URL operations."""
import argparse
import csv
from pathlib import Path
import resource
import signal
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2]))
from link.swift_data import check
from link.swift_foundation.build import ID, SOURCE, digest, exports, output, probe

require = probe.require_equal
PREFIX = ("_$s10Foundation4DataV", "_$s10Foundation13__DataStorageC")


def demand(thin):
    require("thin", digest(thin), check.ARM)
    arm = thin.read_bytes()
    dep = probe.macho.read(arm)["dylibs"][3]
    require("ordinal 4", (dep["name"], dep["kind"]), (ID, "load"))
    names = {n for n, o, weak in probe.chained(arm)
             if o == 4 and not weak and n.startswith(PREFIX)}
    with (HERE.parents[3] / "v2-demand/matrix.tsv").open() as stream:
        recorded = {row["symbol"] for row in csv.DictReader(stream, delimiter="\t")
                    if row["lib"] == ID and row["symbol"].startswith(PREFIX)
                    and "ghostty" in row["app_ids"].split(",")}
    require("matrix", names, recorded)
    require("Data + storage", [sum(n.startswith(p) for n in names) for p in PREFIX], [14, 7])
    return names


def limit_file():
    # Force one short write followed by EFBIG, without a shared filesystem quota.
    resource.setrlimit(resource.RLIMIT_FSIZE, (4096, 4096))
    signal.signal(signal.SIGXFSZ, signal.SIG_IGN)


def host(repo, names, work):
    lib = work / "libDataTest.so"
    flags = [x for f in check.FEATURES for x in ("-enable-experimental-feature", f)]
    sources = [SOURCE, HERE.parent / "Platform.swift", *check.sources(repo, work),
               HERE / "tests/FileLocation.swift", HERE / "DataFiles.swift"]
    subprocess.run(["swiftc", "-I", HERE, "-module-name", "Foundation", "-parse-as-library",
                    "-enable-library-evolution", "-D", "NO_CSHIMS", "-D", "DATA_LEGACY_ABI",
                    *flags, "-emit-library", "-emit-module", "-emit-module-path",
                    work / "Foundation.swiftmodule", *sources, "-o", lib], check=True)
    bridges = {n for n in names if "So6NSDataC" in n}
    require("ObjC bridge count", len(bridges), 3)
    defined = {"_" + n for n in output("nm", "-Dj", "--defined-only", lib)}
    require("Linux gaps", names - defined, bridges)
    client = work / "client"
    swift = ["swiftc", "-I", work, "-I", HERE, HERE / "tests/Client.swift"]
    subprocess.run([*swift, lib, "-o", client], check=True)
    loaded = "\n".join(output("ldd", client))
    require("isolated library", str(lib) in loaded and "libFoundation" not in loaded, True)
    ir = work / "client.ll"
    subprocess.run([*swift, "-emit-ir", "-o", ir], check=True)
    lines = ir.read_text().splitlines()
    for op, shape in [("10contentsOf", "{ i64, i64 }"), ("5write", "void")]:
        name, = [n for n in names if n.startswith(PREFIX[0] + op)]
        decl, = [s for s in lines if s.startswith("declare swiftcc") and name[1:] in s]
        require(op, f"swiftcc {shape} " in decl and "(ptr noalias, i64," in decl
                and "swifterror" in decl and decl.count("i64") == 3, True)
    exercise(client, work)
    print("PASS 18/21 Linux names and independent Swift calling conventions")


def exercise(client, work, *, adapter=False):
    root = work / "files"
    root.mkdir()
    subprocess.run([client, root], check=True, timeout=30)
    if adapter:
        decoded = root / "café file 你好"
        require("decoded relative path", decoded.read_bytes(), bytes([42, 0, 7]))
        decoded.unlink()
    expected = bytes(i % 256 for i in range(8, 131099))
    require("external byte check", (root / "sample").read_bytes() == expected, True)
    subprocess.run([client, root, "short"], preexec_fn=limit_file, check=True, timeout=30)
    require("atomic failure", (root / "sample").read_bytes() == expected, True)
    require("no abandoned temporary", list(root.iterdir()), [root / "sample"])
    print("PASS atomic failure preserves original bytes and removes temporary")


def integrated(repo, url, work):
    # URL's Linux adapter imports system Foundation. Keep its competing
    # DataProtocol conformances out of the storage compilation.
    flags = [x for f in check.FEATURES for x in ("-enable-experimental-feature", f)]
    libs = []
    for module, args in [
        ("SwiftBytes", ["-enable-library-evolution", "-D", "NO_CSHIMS",
                        "-D", "DATA_LEGACY_ABI", *flags, HERE.parent / "Platform.swift",
                        *check.sources(repo, work)]),
        ("URLProbe", ["-D", "TIROL_URL_HOST", url / "URL.swift", url / "Host.swift"]),
    ]:
        libs.append(work / f"lib{module}.so")
        subprocess.run(["swiftc", "-module-name", module, "-emit-library", "-emit-module",
                        "-emit-module-path", work / f"{module}.swiftmodule", *args,
                        "-o", libs[-1]], check=True)
    imports = "import SwiftBytes\nimport URLProbe\n"
    files = work / "DataFiles.swift"
    main = work / "main.swift"
    files.write_text(imports + (HERE / files.name).read_text())
    main.write_text((HERE / "tests/Client.swift").read_text().replace("import Foundation", imports))
    client = work / "client"
    subprocess.run(["swiftc", "-D", "DATA_URL_ADAPTER", "-I", HERE, "-I", work, files, main, *libs, "-o", client], check=True)
    exercise(client, work, adapter=True)
    print("PASS URL host adapter with pinned Data")


def image(path, names):
    require("Foundation image", probe.macho.read(path.read_bytes())["id"], ID)
    api = exports(path)
    require("missing direct Data exports", sorted(n for n in names if api.get(n) != "direct"), [])
    print("PASS 14 Data + 7 storage imports defined directly in Foundation")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("thin", type=Path)
    parser.add_argument("--url", type=Path, help="optional #862 swift_url directory")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--repo", type=Path)
    mode.add_argument("--image", type=Path)
    args = parser.parse_args()
    names = demand(args.thin)
    if args.image:
        image(args.image, names)
    else:
        with tempfile.TemporaryDirectory() as tmp:
            host(args.repo, names, Path(tmp))
        if args.url:
            with tempfile.TemporaryDirectory() as tmp:
                integrated(args.repo, args.url, Path(tmp))
