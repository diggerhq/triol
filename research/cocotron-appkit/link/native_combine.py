# SPDX-License-Identifier: Apache-2.0
"""Host-only strict Combine link using L15's installed Darwin modules."""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import combine
from combine import probe

TARGET = "arm64-apple-macosx27.0"
LOADS = [
    "/usr/lib/swift/libswiftCore.dylib",
    "/usr/lib/libobjc.A.dylib",
    "/usr/lib/libc++.1.dylib",
    "/usr/lib/libc++abi.dylib",
    "/usr/lib/libSystem.B.dylib",
    "/usr/lib/swift/libswift_Concurrency.dylib",
]


def build(cache, runtime, arm, work):
    probe.require_equal("slice", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    sdk = runtime / "sysroot"
    res = runtime / "res"
    tools = cache / "tc/usr/bin"
    env = os.environ.copy()
    env["LD_LIBRARY_PATH"] = str(cache / "hostlibs")
    for module in ("Swift", "_Concurrency"):
        name = f"{module}.swiftmodule/arm64-apple-macos.swiftmodule"
        installed = runtime / "install/lib/swift" / name
        if not installed.samefile(res / "macosx" / name):
            raise ValueError(f"unexpected module source for {module}")
    work.mkdir()
    sources = combine.extract_sources(work)
    headers = work / "COpenCombineHelpers/include"
    cpp = work / "helpers.o"
    swift = work / "Combine.o"
    subprocess.run([tools / "clang++", "-target", TARGET, "-std=c++17", "-O2",
                    "-isysroot", sdk, "-I", headers, "-c", headers.parent / "COpenCombineHelpers.cpp",
                    "-o", cpp], check=True, env=env)
    subprocess.run([tools / "swiftc", "-frontend", "-O", "-target", TARGET, "-sdk", sdk,
                    "-resource-dir", res, "-Xcc", f"-fmodule-map-file={res}/shims/module.modulemap",
                    "-disable-readonly-static-objects", "-module-cache-path", work / "cache",
                    "-I", headers, "-disable-implicit-string-processing-module-import",
                    "-emit-object", "-parse-as-library", "-enable-library-evolution",
                    "-module-name", "Combine", *sources, "-o", swift], check=True, env=env)
    report = combine.check(arm, combine.symbols(swift), combine.symbols(cpp))
    libs = [provider(runtime, name) for name in LOADS]
    link = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
            "-syslibroot", sdk, "-Z", "-ignore_auto_link", "-dylib", "-install_name", combine.LIB,
            "-compatibility_version", "1", "-current_version", "1", "-no_uuid", "-fixup_chains",
            "-adhoc_codesign", "-undefined", "error", swift, cpp]
    negative = work / "negative"
    result = subprocess.run([*link, *libs[:-1], "-o", negative], capture_output=True, text=True)
    if not result.returncode or negative.exists() or "undefined symbol: _swift_task_alloc" not in result.stderr:
        raise ValueError(f"unexpected link without concurrency {result.stderr}")
    image = work / "Combine"
    subprocess.run([*link, *libs, "-o", image], check=True)
    return report


def provider(runtime, name):
    if name in (LOADS[0], LOADS[-1]):
        return runtime / "install/lib/swift" / Path(name).name
    return runtime / "sysroot" / name.lstrip("/")


def exports(path, *, aliases=False):
    rows = subprocess.check_output(["llvm-objdump", "--macho", "--exports-trie", path], text=True)
    prefixes = ("0x", "[re-export]") if aliases else ("0x",)
    return {row.split()[1]: row for row in rows.splitlines() if row.startswith(prefixes)}


def available(runtime, name, seen):
    if name in seen:
        return set()
    seen.add(name)
    path = provider(runtime, name)
    info = probe.macho.read(path.read_bytes())
    probe.require_equal("provider ID", info["id"], name)
    names = set(exports(path, aliases=True))
    for dep in info["dylibs"]:
        if dep["kind"] == "reexport":
            names.update(available(runtime, dep["name"], seen))
    return names


def audit(runtime, arm, image):
    data = image.read_bytes()
    info = probe.macho.read(data)
    probe.require_equal("install name", info["id"], combine.LIB)
    probe.require_equal("fixups", info["fixups"], "chained")
    probe.require_equal("signature", info["signature"]["kind"], "linker-signed")
    probe.require_equal("providers", [(d["name"], d["kind"]) for d in info["dylibs"]],
                        [(name, "load") for name in LOADS])
    direct = exports(image)
    required = {s for s, ordinal, weak in probe.chained(arm) if ordinal == 11 and not weak}
    probe.require_equal("missing direct exports", sorted(required - direct.keys()), [])
    imports = probe.chained(data)
    counts = Counter(o for _, o, _ in imports)
    probe.require_equal("provider counts", dict(counts), {1: 423, 2: 2, 3: 4, 4: 5, 5: 9, 6: 26, -3: 2})
    for ordinal, name in enumerate(LOADS, 1):
        names = {s for s, o, _ in imports if o == ordinal}
        probe.require_equal(name, sorted(names - available(runtime, name, set())), [])
    # Darwin weak lookup (-3) is distinct from flat lookup (-2).
    special = sorted(item for item in imports if item[1] <= 0)
    probe.require_equal("special lookups", special, [("__ZdlPvm", -3, False), ("__Znwm", -3, False)])
    abi = exports(provider(runtime, "/usr/lib/libc++abi.dylib"))
    for symbol, _, _ in special:
        probe.require_equal(symbol, "[weak_def]" in abi[symbol], True)
    return {"sha256": hashlib.sha256(data).hexdigest(), "direct_exports": len(direct),
            "required_exports": len(required), "imports_by_ordinal": dict(counts),
            "providers": LOADS, "weak_lookup": special}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "runtime", "thin", "work"):
        parser.add_argument(key, type=Path)
    args = parser.parse_args()
    arm = args.thin.read_bytes()
    runtime = args.runtime.resolve()
    work = args.work.resolve()
    objects = build(args.cache.resolve(), runtime, arm, work)
    print(json.dumps({"objects": objects, "image": audit(runtime, arm, work / "Combine")}, indent=2))
