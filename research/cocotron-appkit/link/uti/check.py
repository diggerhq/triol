# SPDX-License-Identifier: Apache-2.0
"""Build a native UTType overlay and an independent signed Swift consumer."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[3] / "integration/ghostty"))
import probe

LIB = "/usr/lib/swift/libswiftUniformTypeIdentifiers.dylib"
CORE = "/usr/lib/swift/libswiftCore.dylib"
UT = "/System/Library/Frameworks/UniformTypeIdentifiers.framework/Versions/A/UniformTypeIdentifiers"
FD = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
OBJC = "/usr/lib/libobjc.A.dylib"
SYSTEM = "/usr/lib/libSystem.B.dylib"
URL = "_$s10Foundation17URLResourceValuesV22UniformTypeIdentifiersE07contentE0AD6UTTypeVSgvg"


def checked_image(path):
    data = path.read_bytes()
    info = probe.macho.read(data)
    if not info["signature"]:
        raise ValueError(f"missing signature metadata on {path}")
    if any(ordinal == -2 for _, ordinal, _ in probe.chained(data)):
        raise ValueError(f"flat lookup in {path}")
    return info


def check_methods(ut, foundation):
    def methods(path):
        return subprocess.check_output(["llvm-nm", path], text=True)

    types = methods(ut)
    strings = methods(foundation)
    factories = ["typeWithIdentifier:", "typeWithFilenameExtension:conformingToType:",
                 "typeWithMIMEType:conformingToType:", "exportedTypeWithIdentifier:conformingToType:"]
    getters = ["identifier", "preferredMIMEType", "conformsToType:"]
    conversions = ["initWithBytes:length:encoding:", "UTF8String", "lengthOfBytesUsingEncoding:"]
    for prefix, names in (("+", factories), ("-", getters)):
        for name in names:
            if f"{prefix}[UTType {name}]" not in types:
                raise ValueError(f"missing UTType method {name}")
    for name in conversions:
        if not any("-[NSString(" in line and line.endswith(f" {name}]") for line in strings.splitlines()):
            raise ValueError(f"missing NSString method {name}")
    return sorted(factories + getters + conversions)


def run(cache, runtime, root, thin, work):
    arm = thin.read_bytes()
    probe.require_equal("slice", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    dep = probe.macho.read(arm)["dylibs"][39]
    probe.require_equal("ordinal 40", (dep["name"], dep["kind"]), (LIB, "load"))
    required = {s for s, o, weak in probe.chained(arm) if o == 40 and not weak}
    probe.require_equal("strong imports", len(required), 18)
    work.mkdir()
    ut, objc, foundation, system = [root / k[1:] for k in (UT, OBJC, FD, SYSTEM)]
    core = runtime / "install/lib/swift/libswiftCore.dylib"
    for path, name in zip([ut, objc, foundation, core, system], [UT, OBJC, FD, CORE, SYSTEM]):
        probe.require_equal("install name", checked_image(path)["id"], name)
    selectors = check_methods(ut, foundation)
    res = runtime / "res"
    swift = [cache / "tc/usr/bin/swiftc", "-frontend", "-target", "arm64-apple-macosx27.0",
             "-sdk", runtime / "sysroot", "-resource-dir", res, "-Xcc",
             f"-fmodule-map-file={res}/shims/module.modulemap", "-disable-readonly-static-objects",
             "-module-cache-path", work / "cache", "-I", HERE,
             "-disable-implicit-string-processing-module-import", "-parse-as-library",
             "-enable-library-evolution", "-O"]
    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))
    module = "UniformTypeIdentifiers"
    obj = work / "UTType.o"
    for action, output in [("-emit-object", obj), ("-emit-module", work / (module + ".swiftmodule"))]:
        subprocess.run([*swift, "-module-name", module, action, HERE / "UTType.swift", "-o", output],
                       env=env, check=True)
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", root, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error"]
    link = [*ld, "-dylib", "-install_name", LIB, "-compatibility_version", "1",
            "-current_version", "1", obj]
    negative = work / "negative"
    result = subprocess.run([*link, objc, foundation, core, system, "-o", negative],
                            text=True, capture_output=True)
    if not result.returncode or negative.exists() or "_OBJC_CLASS_$_UTType" not in result.stderr:
        raise ValueError(f"unexpected result without UTType {result.stderr}")
    image = work / Path(LIB).name
    subprocess.run([*link, ut, objc, foundation, core, system, "-o", image], check=True)
    info = checked_image(image)
    probe.require_equal("overlay", (info["id"], info["fixups"]), (LIB, "chained"))
    probe.require_equal("selectors", sorted(info["selectors"]), selectors)
    probe.require_equal("loads", [dep["name"] for dep in info["dylibs"]], [UT, OBJC, FD, CORE, SYSTEM])
    binds = probe.chained(image.read_bytes())
    probe.require_equal("class references", sorted((s, o) for s, o, _ in binds if s.startswith("_OBJC_")),
                        [("_OBJC_CLASS_$_NSString", 3), ("_OBJC_CLASS_$_UTType", 1)])
    trie = subprocess.check_output(["llvm-objdump", "--macho", "--exports-trie", image], text=True)
    direct = {line.split()[1] for line in trie.splitlines() if line.startswith("0x")}
    probe.require_equal("missing exports", sorted(required - direct), [URL])

    client = work / "probe"
    subprocess.run([*swift, "-I", work, "-module-name", "UTClient", "-emit-object",
                    HERE / "Probe.swift", "-o", work / "probe.o"], env=env, check=True)
    subprocess.run([*ld, "-pagezero_size", "0x4000", work / "probe.o", image, core, objc,
                    system, "-o", client], check=True)
    probe.require_equal("client provider", checked_image(client)["dylibs"][0]["name"], LIB)
    uses = {s for s, o, weak in probe.chained(client.read_bytes()) if o == 1 and not weak}
    probe.require_equal("client coverage", sorted(uses), sorted(required - {URL}))
    print(json.dumps({"covered": len(uses), "missing": [URL], "selectors": selectors,
                      "sha256": hashlib.sha256(image.read_bytes()).hexdigest()}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "root", "thin", "work"):
        parser.add_argument(key, type=lambda path: Path(path).resolve())
    run(**vars(parser.parse_args()))
