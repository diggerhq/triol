# SPDX-License-Identifier: Apache-2.0
"""Check ARM64 object definitions only. Never link or stage these objects."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path[:0] = [str(HERE), str(ROOT / "integration/ghostty")]
import probe
from swift_interface import prepare

TREE = "8004c7354c761a9ad7537804ff1ddbd7e747a565"
LIB = "/System/Library/Frameworks/Combine.framework/Versions/A/Combine"
TARGET = "arm64-apple-macosx15.0"


def symbols(obj):
    def names(flag):
        return subprocess.check_output(["llvm-nm", flag, obj], text=True).splitlines()

    probe.require_equal("ARM64 Mach-O object", obj.read_bytes()[:16],
                        bytes.fromhex("cffaedfe 0c000001 00000000 01000000"))
    public = {row.split()[-1] for row in names("-gmU") if "private external" not in row}
    return public, set(names("-uj"))


def extract_sources(work):
    # Extract only the immutable Sources subtree from the local U13 git objects.
    archive = subprocess.check_output(["git", "-C", ROOT, "archive", TREE])
    subprocess.run(["tar", "-x", "-C", work], input=archive, check=True)
    sources = sorted((work / "OpenCombine").rglob("*.swift"))
    for path in sources:
        path.write_text(re.sub(r"\bOpenCombine\.", "Combine.", path.read_text()))
    return sources


def build(work, darling):
    pin = json.loads((HERE.parent / "pins.json").read_text())["darling"]["rev"]
    rev = subprocess.check_output(["git", "-C", darling, "rev-parse", "HEAD"], text=True)
    probe.require_equal("Darling commit", rev.strip(), pin)
    sources = extract_sources(work)
    root = prepare(work, TARGET)
    module = work / "_Concurrency.swiftmodule"
    module.mkdir()
    interface = root / "linux/_Concurrency.swiftmodule/x86_64-unknown-linux-gnu.swiftinterface"
    text = interface.read_text().replace("-target x86_64-unknown-linux-gnu", "-target " + TARGET)
    (module / "arm64-apple-macos.swiftinterface").write_text(
        re.sub(r"@backDeployed\([^)]*\)", "", text))
    helpers = work / "COpenCombineHelpers"
    headers = helpers / "include"
    swift = work / "Combine.o"
    cpp = work / "helpers.o"
    sdk = darling / "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    subprocess.run(["clang++", "-nostdinc++", "-isystem", darling / "src/external/libcxx/include",
                    "-target", TARGET, "-std=c++17", "-O2", "-isysroot", sdk, "-I", headers,
                    "-c", helpers / "COpenCombineHelpers.cpp", "-o", cpp], check=True)
    subprocess.run(["swiftc", "-frontend", "-disable-availability-checking",
                    "-disable-readonly-static-objects", "-module-cache-path", work / "cache",
                    "-O", "-target", TARGET, "-I", work, "-I", headers, "-Xcc", "-ffreestanding",
                    "-disable-objc-interop", "-disable-implicit-string-processing-module-import",
                    "-emit-object", "-parse-as-library", "-enable-library-evolution",
                    "-module-name", "Combine", *sources, "-o", swift], check=True)
    return symbols(swift), symbols(cpp)


def check(arm, swift, cpp):
    probe.require_equal("slice", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    dep = probe.macho.read(arm)["dylibs"][10]
    probe.require_equal("ordinal 11", (dep["name"], dep["kind"]), (LIB, "load"))
    required = {s for s, ordinal, weak in probe.chained(arm) if ordinal == 11 and not weak}
    public, imports = swift
    helpers, extra = cpp
    probe.require_equal("strong imports", len(required), 92)
    probe.require_equal("missing definitions", sorted(required - public), [])
    needs = {s for s in imports if s.startswith("_opencombine_")}
    probe.require_equal("missing without helpers", len(needs), 10)
    probe.require_equal("missing with helpers", sorted(needs - helpers), [])
    return {"strong_definitions": len(required), "helper_definitions": len(needs),
            "unresolved": sorted((imports | extra) - public - helpers)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--thin", type=Path)
    parser.add_argument("--darling", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        arm = args.thin.read_bytes() if args.thin else probe.pinned_main(work, False)[1]
        swift, cpp = build(work, args.darling.resolve())
        result = check(arm, swift, cpp)
        try:
            check(arm, swift, (set(), set()))
        except ValueError as exc:
            if not str(exc).startswith("missing with helpers changed"):
                raise
        else:
            raise ValueError("accepted absent C++ helpers")
        print(json.dumps(result, indent=2))
