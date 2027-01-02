# SPDX-License-Identifier: Apache-2.0
"""Compile the in-memory Data subset for Darwin. Never install or stage it."""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parents[3] / "integration/ghostty")]
import check
import probe

CORE = "/usr/lib/swift/libswiftCore.dylib"
OBJC = "/usr/lib/libobjc.A.dylib"
SYSTEM = "/usr/lib/libSystem.B.dylib"
FOUNDATION = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
# Deliberately separate from both Foundation and the installed Swift libraries.
ID = "@rpath/DataSubset.dylib"


def build(repo, cache, runtime, guest, thin, out):
    arm = thin.read_bytes()
    probe.require_equal("slice", hashlib.sha256(arm).hexdigest(), check.ARM)
    probe.require_equal("ordinal 4", probe.macho.read(arm)["dylibs"][3]["name"], FOUNDATION)
    required = {s for s, o, weak in probe.chained(arm)
                if o == 4 and not weak and s.startswith("_$s10Foundation4DataV")}
    probe.require_equal("required names", len(required), 14)
    out.mkdir()
    sources = [HERE / "Platform.swift", *check.sources(repo, out)]
    res = runtime / "res"
    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))
    swift = [cache / "tc/usr/bin/swiftc", "-frontend", "-target", "arm64-apple-macosx27.0",
             "-sdk", runtime / "sysroot", "-resource-dir", res, "-Xcc",
             f"-fmodule-map-file={res}/shims/module.modulemap", "-disable-readonly-static-objects",
             "-module-cache-path", out / "cache", "-I", HERE / "darwin",
             "-disable-implicit-string-processing-module-import", "-O"]
    flags = [arg for f in check.FEATURES for arg in ("-enable-experimental-feature", f)]
    library = [*swift, "-parse-as-library", "-enable-library-evolution", "-module-name", "Foundation",
               "-D", "NO_TYPED_MALLOC", "-D", "DATA_LEGACY_ABI", "-D", "NO_CSHIMS", *flags]
    obj = out / "Data.o"
    for action, path in [("-emit-object", obj), ("-emit-module", out / "Foundation.swiftmodule")]:
        subprocess.run([*library, action, *sources, "-o", path], env=env, check=True)
    core = runtime / "install/lib/swift/libswiftCore.dylib"
    objc, system = (guest / name[1:] for name in (OBJC, SYSTEM))
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "27", "27",
          "-syslibroot", guest, "-Z", "-ignore_auto_link", "-no_uuid", "-fixup_chains",
          "-adhoc_codesign", "-undefined", "error"]
    link = [*ld, "-dylib", "-install_name", ID, obj, core, objc]
    negative = out / "negative"
    result = subprocess.run([*link, "-o", negative], text=True, capture_output=True)
    if not result.returncode or negative.exists() or "_vm_deallocate" not in result.stderr:
        raise ValueError(f"unexpected link without libSystem {result.stderr}")
    image = out / "DataSubset.dylib"
    subprocess.run([*link, system, "-o", image], check=True)
    data = image.read_bytes()
    info = probe.macho.read(data)
    probe.require_equal("subset", (info["id"], info["fixups"]), (ID, "chained"))
    probe.require_equal("providers", [d["name"] for d in info["dylibs"]], [CORE, OBJC, SYSTEM])
    binds = probe.chained(data)
    counts = Counter(o for _, o, _ in binds)
    probe.require_equal("unexpected ordinals", sorted(counts), [1, 2, 3])
    libc = {s for s, o, weak in binds if o == 3 and not weak}
    expected = {"_vm_deallocate", "_mach_task_self_", "_munmap", "_malloc_size", "_getpagesize"}
    probe.require_equal("missing libc binds", sorted(expected - libc), [])
    rows = subprocess.check_output(["llvm-objdump", "--macho", "--exports-trie", image], text=True)
    names = {line.split()[1] for line in rows.splitlines() if line.startswith("0x")}
    missing = required - names
    probe.require_equal("missing Data names", len(missing), 5)
    probe.require_equal("NSData bridges", sum("So6NSDataC" in s for s in missing), 3)
    probe.require_equal("URL operations", sum("3URLV" in s for s in missing), 2)
    # Compile the same client as the Linux control against the emitted Darwin module.
    client = out / "client.o"
    subprocess.run([*swift, "-module-name", "DataClient", "-I", out, "-emit-object",
                    HERE / "Client.swift", "-o", client], env=env, check=True)
    binary = out / "client"
    subprocess.run([*ld, client, image, core, objc, system, "-o", binary], check=True)
    uses = probe.chained(binary.read_bytes())
    probe.require_equal("client provider", probe.macho.read(binary.read_bytes())["dylibs"][0]["name"], ID)
    if not any(o == 1 and s.startswith("_$s10Foundation4DataV") for s, o, _ in uses):
        raise ValueError("client does not bind Data")
    print(json.dumps({"direct_exports": len(names), "covered": len(required & names),
                      "missing": sorted(missing), "imports_by_ordinal": dict(counts),
                      "sha256": hashlib.sha256(data).hexdigest()}, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("repo", "cache", "runtime", "guest", "thin", "out"):
        parser.add_argument(key, type=lambda path: Path(path).resolve())
    build(**vars(parser.parse_args()))
