# SPDX-License-Identifier: Apache-2.0
"""Ghostty libswiftos import check and isolated Logger tests."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import resource
import signal
import struct
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "integration/ghostty"))
import probe

LIB = "/usr/lib/swift/libswiftos.dylib"
require = probe.require_equal


def output(*args):
    return subprocess.check_output(args, text=True)


def run(*args):
    subprocess.run(args, check=True)


def imports(arm):
    require("slice", hashlib.sha256(arm).hexdigest(), probe.PIN["sha256"])
    dep = probe.macho.read(arm)["dylibs"][43]
    require("ordinal 44", (dep["name"], dep["kind"], dep["compat"]), (LIB, "load", "1.0.0"))
    names = (HERE / "imports.txt").read_text().splitlines()
    rows = sorted((n, weak) for n, ordinal, weak in probe.chained(arm) if ordinal == 44)
    require("swiftos imports", rows, [(n, False) for n in names])
    return set(names)


def host(work):
    # L10 uses C handles. Only the host build uses that representation.
    objects = []
    for unit in ("runtime", "decode"):
        obj = work / (unit + ".o")
        run("clang", "-ffreestanding", "-fPIC", "-c", ROOT / f"runtime/oslog/{unit}.c", "-o", obj)
        objects.append(obj)
    run("swiftc", "-O", "-import-objc-header", HERE / "Bridge.h", "-emit-module",
        "-emit-library", "-module-name", "os", HERE / "Logger.swift", *objects,
        "-o", work / "libos.so")
    client = work / "client"
    run("swiftc", "-I", work, "-L", work, "-los", "-Xlinker", "-rpath", "-Xlinker",
        work, HERE / "Client.swift", "-o", client)
    for args, status in [([], 0), (["repeat"], 0), (["unsupported"], -signal.SIGILL)]:
        result = subprocess.run([client, *args], cwd=work, capture_output=True)
        require("literal status", result.returncode, status)
        records = [s for s in result.stderr.splitlines() if s.startswith(b"v=0|")]
        count = 101 if args == ["repeat"] else 1
        require("L10 output", records, [b"v=0|info|dev.tirol|startup|none|startup complete"] * count)
    print("PASS Linux Logger to L10 and rejection of format arguments")


def build_object(work):
    # Type-check against the open-source toolchain's interface, without an SDK.
    # Drop only unsupported availability and x86 Float80 implementation details.
    paths = json.loads(output("swiftc", "-print-target-info"))["paths"]
    root = Path(paths["runtimeResourcePath"])
    interface = root / "linux/Swift.swiftmodule/x86_64-unknown-linux-gnu.swiftinterface"
    target = "arm64-apple-macosx14.0"
    text = interface.read_text().replace("-target x86_64-unknown-linux-gnu", "-target " + target)
    text = re.sub(r"(?m)^@backDeployed\(.*\)\n", "", text)
    for signature, helper in [
        ("formRemainder(dividingBy other: Swift::Float80)", "_stdlib_remainderl"),
        ("formSquareRoot()", "_stdlib_squareRootl"),
    ]:
        declaration = "public mutating func " + signature
        pattern = (r"(?m)^  @[^\n]+" + re.escape(declaration) +
                   r" \{\s+self = " + helper + r"\([^\n]*\)\s+\}")
        text, count = re.subn(pattern, "  " + declaration, text)
        probe.require_equal(helper, count, 1)
    module = work / "Swift.swiftmodule"
    module.mkdir()
    (module / "arm64-apple-macos.swiftinterface").write_text(text)
    obj = work / "os.o"
    run("swiftc", "-frontend", "-O", "-target", target, "-I", work,
        "-disable-implicit-concurrency-module-import", "-disable-implicit-string-processing-module-import",
        "-emit-object", "-parse-as-library", "-enable-library-evolution", "-module-name", "os",
        "-import-objc-header", HERE / "Bridge.h", HERE / "Logger.swift", "-o", obj)
    return obj


def build(work):
    obj = build_object(work)
    dylib = work / "libswiftos.dylib"
    link = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
            "-dylib", "-install_name", LIB, "-compatibility_version", "1", "-current_version", "1",
            "-no_fixup_chains", "-ignore_auto_link", obj, "-o", dylib]
    strict = subprocess.run(link, capture_output=True, text=True)
    if not strict.returncode or "undefined symbol: _os_log_create" not in strict.stderr:
        raise ValueError("strict link did not fail on missing os_log_create")
    run(*link, "-undefined", "dynamic_lookup")
    return dylib


def verify_exports(dylib, required):
    data = dylib.read_bytes()
    info = probe.macho.read(data)
    require("image", (info["id"], info["subtype"], info["filetype"]), (LIB, "arm64", "dylib"))
    buf = probe.macho.Buf(data)
    pos = 32
    versions = []
    for _ in range(buf.u32(16)):
        if buf.u32(pos) == probe.macho.LC_ID_DYLIB:
            versions.append((buf.u32(pos + 16), buf.u32(pos + 20)))
        pos += buf.u32(pos + 4)
    require("current and compatibility versions", versions, [(0x10000, 0x10000)])
    exports = {row.split()[1]: int(row.split()[0], 16)
               for row in output("llvm-objdump", "--macho", "--exports-trie", dylib).splitlines()
               if row.startswith("0x")}
    require("missing swiftos exports", sorted(required - exports.keys()), [])
    print(f"PASS {len(required)} strong imports matched ARM64 exports")
    return exports


def arm64(dylib, required):
    work = dylib.parent
    data = dylib.read_bytes()
    exports = verify_exports(dylib, required)
    offsets = {"ACCESSOR": exports["_$s2os6LoggerVMa"], "METADATA": exports["_$s2os6LoggerVN"],
               "DESCRIPTOR": exports["_$s2os6LoggerVMn"]}
    for level in ("info", "debug", "error", "fault"):
        key = "ERROR_LEVEL" if level == "error" else level.upper()
        offsets[key] = exports[f"_$sSo13os_log_type_ta0A0E{len(level)}{level}ABvgZ"]

    # ld64 emits a zero-based dylib. Slide internal pointers for the ELF
    # harness, leaving code and unresolved lazy imports untouched.
    base = 0x400000
    image = bytearray(data)
    for row in output("llvm-objdump", "--macho", "--rebase", dylib).splitlines():
        if row.startswith("__DATA_CONST"):
            _, section, address, kind = row.split()
            require("rebase", (section, kind), ("__const", "pointer"))
            at = int(address, 16)
            pointer, = struct.unpack_from("<Q", data, at)
            struct.pack_into("<Q", image, at, base + pointer)
    vwt, = struct.unpack_from("<Q", data, offsets["METADATA"] - 8)
    for status in (0, 71, 72):
        variant = image.copy()
        targets = offsets.copy()
        if status == 71:
            struct.pack_into("<Q", variant, vwt + 64, 0)
        if status == 72:
            targets["FAULT"] = offsets["ERROR_LEVEL"]
        (work / "slid.bin").write_bytes(variant)
        flags = [f"-D{k}={v}" for k, v in targets.items()]
        subprocess.run(["clang", "-target", "aarch64-linux-gnu", "-nostdlib", "-static",
                        "-fuse-ld=lld", f"-Wl,-Ttext={base:#x}", *flags, HERE / "probe.S",
                        "-o", "arm-test"], cwd=work, check=True)
        result = subprocess.run(["qemu-aarch64", work / "arm-test"])
        require("ARM64 status", result.returncode, status)
    print("PASS ARM64 metadata, levels, zero-size and wrong-fault controls")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--thin", type=Path)
    source.add_argument("--download", action="store_true")
    args = parser.parse_args()
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        arm = args.thin.read_bytes() if args.thin else probe.pinned_main(work, args.download)[1]
        required = imports(arm)
        host(work)
        arm64(build(work), required)
