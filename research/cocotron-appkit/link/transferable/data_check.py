# SPDX-License-Identifier: Apache-2.0
"""Test stored async conversions on Linux and strict Darwin links in scratch."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from check import LIB, NAME, probe

FD = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
UT = "/usr/lib/swift/libswiftUniformTypeIdentifiers.dylib"


def reject(command, *messages, env=None):
    result = subprocess.run(command, text=True, capture_output=True, env=env)
    if not result.returncode or not all(s in result.stderr for s in messages):
        raise ValueError(f"unexpected negative control {result.stderr}")


def run(cache, runtime, root, data, headers, uti, thin, work):
    arm = thin.read_bytes()
    probe.require_equal("slice", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    dep = probe.macho.read(arm)["dylibs"][15]
    probe.require_equal("ordinal 16", (dep["name"], dep["kind"]), (LIB, "load"))
    required = {s for s, o, weak in probe.chained(arm) if o == 16 and not weak}
    probe.require_equal("strong imports", len(required), 10)
    work.mkdir()
    client = HERE / "CodecClient.swift"
    codec = HERE / "DataCodec.swift"
    subprocess.run(["swiftc", "-swift-version", "6", "-parse-as-library", codec, client,
                    "-o", work / "host"], check=True)
    subprocess.run([work / "host"], check=True, timeout=30)

    res = runtime / "res"
    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))
    swift = [cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6",
             "-target", "arm64-apple-macosx27.0", "-sdk", runtime / "sysroot",
             "-resource-dir", res, "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap",
             "-disable-readonly-static-objects", "-module-cache-path", work / "cache",
             "-I", data, "-I", uti, "-I", HERE.parent / "uti", "-I", headers,
             "-disable-implicit-string-processing-module-import", "-parse-as-library", "-O"]
    framework = [*swift, "-enable-library-evolution", "-module-name", NAME,
                 HERE / "Protocols.swift", codec, HERE / "DataRepresentation.swift"]
    lib = runtime / "install/lib/swift"
    deps = [uti / Path(UT).name, lib / "libswiftCore.dylib", lib / "libswift_Concurrency.dylib",
            root / "usr/lib/libobjc.A.dylib", root / "usr/lib/libSystem.B.dylib"]
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", root, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error"]
    subset = data / "DataSubset.dylib"
    obj = work / "framework.o"
    subprocess.run([*framework, "-emit-object", "-o", obj], check=True, env=env)
    link = [*ld, "-dylib", "-install_name", LIB, "-compatibility_version", "1",
            "-current_version", "1", obj]
    image = work / NAME
    subprocess.run([*link, subset, *deps, "-o", image], check=True)
    reject([*link, root / FD[1:], *deps, "-o", work / "without-data"], "_$s10Foundation4DataVMn")
    reject([*link, subset, *deps[1:], "-o", work / "without-uti"], "_$s22UniformTypeIdentifiers6UTTypeVMn")
    blob = image.read_bytes()
    info = probe.macho.read(blob)
    probe.require_equal("framework", (info["id"], info["fixups"]), (LIB, "chained"))
    probe.require_equal("data and type", [d["name"] for d in info["dylibs"][:2]],
                        ["@rpath/DataSubset.dylib", UT])
    if any(o <= 0 for _, o, _ in probe.chained(blob)):
        raise ValueError("unexpected special lookup")
    rows = subprocess.check_output(["llvm-objdump", "--macho", "--exports-trie", image], text=True)
    direct = {row.split()[1] for row in rows.splitlines() if row.startswith("0x")}
    missing = required - direct
    probe.require_equal("missing", len(missing), 2)
    if not all(s.startswith("_$sSo14NSItemProviderC") for s in missing):
        raise ValueError(f"unexpected missing names {missing}")

    # Test internal conversion methods without counting testing-only exports.
    test = work / "test"
    test.mkdir()
    subprocess.run([*framework, "-enable-testing", "-emit-module", "-o", test / (NAME + ".swiftmodule")],
                   check=True, env=env)
    subprocess.run([*framework, "-enable-testing", "-emit-object", "-o", test / "test.o"],
                   check=True, env=env)
    subprocess.run([*link[:-1], test / "test.o", subset, *deps, "-o", test / NAME], check=True)
    consumer = [*swift, "-module-name", "CodecClient", "-I", test, client]
    reject([*consumer, "-typecheck", "-D", "WRONG_ITEM"], "Unrelated", "Message", "buildBlock", env=env)
    reject([*consumer, "-typecheck", "-D", "NOT_TRANSFERABLE"], "Plain", "Transferable", env=env)
    subprocess.run([*consumer, "-emit-object", "-o", test / "client.o"], env=env, check=True)
    subprocess.run([*ld, test / "client.o", test / NAME, subset, *deps, "-o", test / "client"], check=True)
    print(json.dumps({"covered": sorted(required & direct), "missing": sorted(missing)}, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "root", "data", "headers", "uti", "thin", "work"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    run(**vars(parser.parse_args()))
