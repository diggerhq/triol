# SPDX-License-Identifier: Apache-2.0
"""Test callback scheduling and strictly link a native NSItemProvider client."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from check import LIB, NAME, probe

FD = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
UT = "/usr/lib/swift/libswiftUniformTypeIdentifiers.dylib"
REGISTER = "registerDataRepresentationForTypeIdentifier:visibility:loadHandler:"
LOAD = "loadDataRepresentationForTypeIdentifier:completionHandler:"


def run(cache, runtime, guest, foundation, module, darwin, bridge, uti, thin, work):
    arm = thin.read_bytes()
    probe.require_equal("slice", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    probe.require_equal("ordinal 16", probe.macho.read(arm)["dylibs"][15]["name"], LIB)
    required = {s for s, o, weak in probe.chained(arm) if o == 16 and not weak}
    probe.require_equal("strong imports", len(required), 10)
    work.mkdir()
    callbacks = HERE / "Callbacks.swift"
    subprocess.run(["swiftc", "-swift-version", "6", "-parse-as-library", callbacks,
                    HERE / "CallbackTest.swift", "-o", work / "host"], check=True)
    subprocess.run([work / "host"], check=True, timeout=30)

    fd = probe.macho.read(foundation.read_bytes())
    probe.require_equal("Foundation ID", fd["id"], FD)
    if not fd["signature"]:
        raise ValueError("missing Foundation signature metadata")
    methods = subprocess.check_output(["llvm-nm", foundation], text=True)
    for name in [REGISTER, LOAD]:
        if f"-[NSItemProvider {name}]" not in methods:
            raise ValueError(f"missing provider method {name}")

    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))
    res = runtime / "res"
    swift = [cache / "tc/usr/bin/swiftc", "-frontend", "-swift-version", "6",
             "-target", "arm64-apple-macosx27.0", "-sdk", runtime / "sysroot",
             "-resource-dir", res, "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap",
             "-module-cache-path", work / "cache", "-disable-readonly-static-objects",
             "-disable-implicit-string-processing-module-import", "-parse-as-library", "-O",
             "-I", module, "-I", darwin, "-I", bridge, "-I", uti, "-I", HERE,
             "-I", HERE.parents[1] / "uti"]
    sources = [HERE.parent / name for name in ("Protocols.swift", "DataCodec.swift", "DataRepresentation.swift")]
    sources += [callbacks, HERE / "Provider.swift"]
    obj = work / "provider.o"
    for action, output in [("-emit-object", obj), ("-emit-module", work / (NAME + ".swiftmodule"))]:
        subprocess.run([*swift, "-enable-library-evolution", "-module-name", NAME,
                        action, *sources, "-o", output], env=env, check=True)

    lib = runtime / "install/lib/swift"
    deps = [uti / Path(UT).name, lib / "libswiftCore.dylib", lib / "libswift_Concurrency.dylib",
            guest / "usr/lib/libobjc.A.dylib", guest / "usr/lib/libSystem.B.dylib"]
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", guest, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error"]
    link = [*ld, "-dylib", "-install_name", LIB, "-compatibility_version", "1", "-current_version", "1", obj]
    negative = work / "negative"
    result = subprocess.run([*link, guest / FD[1:], *deps, "-o", negative], capture_output=True, text=True)
    if not result.returncode or negative.exists() or "19_bridgeToObjectiveCSo6NSDataCyF" not in result.stderr:
        raise ValueError(f"expected missing Data bridge with stock Foundation {result.stderr}")
    image = work / NAME
    subprocess.run([*link, foundation, *deps, "-o", image], check=True)
    blob = image.read_bytes()
    info = probe.macho.read(blob)
    probe.require_equal("framework", (info["id"], info["fixups"]), (LIB, "chained"))
    probe.require_equal("Foundation provider", info["dylibs"][0]["name"], FD)
    if any(o <= 0 for _, o, _ in probe.chained(blob)):
        raise ValueError("unexpected special lookup")
    if not {REGISTER, LOAD, "discreteProgressWithTotalUnitCount:", "setCompletedUnitCount:"} <= set(info["selectors"]):
        raise ValueError("missing provider or progress selector")
    rows = subprocess.check_output(["llvm-objdump", "--macho", "--exports-trie", image], text=True)
    direct = {row.split()[1] for row in rows.splitlines() if row.startswith("0x")}
    probe.require_equal("missing direct names", sorted(required - direct), [])

    client = work / "client"
    subprocess.run([*swift, "-I", work, "-module-name", "ProviderClient", "-emit-object",
                    HERE / "Client.swift", "-o", work / "client.o"], check=True, env=env)
    subprocess.run([*ld, "-pagezero_size", "0x4000", work / "client.o", image, foundation,
                    *deps, "-o", client], check=True)
    data = client.read_bytes()
    probe.require_equal("client provider", probe.macho.read(data)["dylibs"][0]["name"], LIB)
    calls = {s for s, o, weak in probe.chained(data) if o == 1 and not weak}
    provider = {s for s in required if s.startswith("_$sSo14NSItemProviderC")}
    probe.require_equal("provider calls", len(provider & calls), 2)
    print(json.dumps({"covered": sorted(required), "provider_calls": sorted(provider),
                      "sha256": hashlib.sha256(blob).hexdigest()}, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "guest", "foundation", "module", "darwin", "bridge", "uti", "thin", "work"):
        parser.add_argument(key, type=lambda path: Path(path).resolve())
    run(**vars(parser.parse_args()))
