# SPDX-License-Identifier: Apache-2.0
"""Test native Linux delivery and independently compile the Darwin caller."""
import argparse
import csv
import hashlib
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import combine
from combine import probe

ID = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"


def required(thin):
    data = thin.read_bytes()
    probe.require_equal("slice", hashlib.sha256(data).hexdigest(), probe.PIN["sha256"])
    probe.require_equal("ordinal", probe.macho.read(data)["dylibs"][3]["name"], ID)
    entries = probe.chained(data)
    names = {n for i, (n, ordinal, weak) in enumerate(entries)
             if i in (603, 604, 605, 606, 609, 610) and ordinal == 4 and not weak}
    with (HERE.parents[2] / "v2-demand/matrix.tsv").open() as f:
        matrix = {r["symbol"] for r in csv.DictReader(f, delimiter="\t")
                  if r["lib"] == ID and "ghostty" in r["app_ids"].split(",")
                  and r["symbol"].startswith(("_$sSo7NSTimerC", "_$sSo9NSRunLoopC"))}
    probe.require_equal("strong names", len(names), 6)
    probe.require_equal("matrix", sorted(matrix), sorted(names))
    return names


def run(*args, **kwargs):
    sp.run(args, check=True, timeout=240, **kwargs)


def host(work, headers, sources):
    local = work / "host"
    local.mkdir()
    run("clang++", "-std=c++17", "-fPIC", "-I", headers, "-c",
        headers.parent / "COpenCombineHelpers.cpp", "-o", "helpers.o", cwd=local)
    run("swiftc", "-I", headers, "-enable-library-evolution", "-emit-library", "-emit-module",
        "-whole-module-optimization", "-module-name", "Combine", *sources, "helpers.o",
        "-lstdc++", "-o", "libCombine.so", cwd=local)
    flags = ["swiftc", "-I", headers, "-I", local, "-L", local, "-lCombine"]
    library = [*flags, "-module-name", "Ticks", "-emit-library", "-emit-module", "-o", "libTicks.so"]
    source = HERE / "Timers.swift"
    run(*library, source, cwd=local)
    run(*flags, "-lTicks", HERE / "Client.swift", "-o", "client", cwd=local)
    env = dict(os.environ, LD_LIBRARY_PATH=str(local))
    run(local / "client", cwd=local, env=env)
    mutant = local / "Timers.swift"
    mutant.write_text(source.read_text().replace("timer.invalidate()", "_ = timer"))
    run(*library, mutant, cwd=local)
    bad = sp.run([local / "client"], cwd=local, env=env, capture_output=True, timeout=10)
    if not bad.returncode or b"disconnected timer fired" not in bad.stderr:
        raise ValueError("client failed to detect missing invalidation")
    print("PASS missing invalidation detected")


def shared_imports(work, headers, expected, notices, date, url, shared):
    # Supply the two extra SDK declarations needed by #862 in scratch only.
    objc = work / "diagnostic/objc"
    objc.mkdir(parents=True)
    root = (notices / "diagnostic/objc/NSObject.h").read_text()
    (objc / "NSObject.h").write_text("typedef _Bool BOOL;\n" + root.replace(
        "@end", "- (BOOL)isEqual:(id)other;\n@end"))
    if not (shared / "TirolSharedURL.h").is_file():
        raise ValueError("missing shared URL header")
    for first, second in [("TirolTimerInterop", "TirolURLInterop"),
                          ("TirolURLInterop", "TirolTimerInterop")]:
        local = work / first
        local.mkdir()
        includes = ["-I", objc.parent, "-I", HERE / "interop", "-I", shared, "-I", url]
        source = (f"@import {first};\n@import {second};\n"
                  'NSString *make(void) { return [[NSString alloc] initWithBytes:"" length:0 encoding:4]; }\n')
        run("clang", "-target", combine.TARGET, "-ffreestanding", "-x", "objective-c",
            "-fsyntax-only", "-fblocks", "-fobjc-arc", "-fmodules",
            f"-fmodules-cache-path={local}/clang", *includes, "-", input=source, text=True)
        imports = local / "Imports.swift"
        imports.write_text(f"import {first}\nimport {second}\n")
        flags = ["swiftc", "-frontend", "-O", "-target", combine.TARGET, "-I", local,
                 "-I", work, "-I", headers, "-I", date / "interop", "-I", notices / "interop",
                 *includes, "-Xcc", "-ffreestanding", "-disable-implicit-string-processing-module-import",
                 "-disable-availability-checking", "-enable-library-evolution", "-module-cache-path", local / "cache"]
        provider = [*flags, "-parse-as-library", "-module-name", "Foundation", imports,
                    HERE / "Timers.swift", notices / "Notifications.swift", date / "Date.swift"]
        run(*provider, "-emit-module", "-o", local / "Foundation.swiftmodule")
        run(*provider, "-emit-object", "-o", local / "Foundation.o")
        run(*flags, "-module-name", "Consumer", HERE / "Client.swift", "-emit-object", "-o", local / "client.o")
        public, _ = combine.symbols(local / "Foundation.o")
        _, client = combine.symbols(local / "client.o")
        probe.require_equal(first, sorted(expected - (public & client)), [])
        print(f"PASS {first} first, six shared ARM64 providers and imports")


def diagnostic(work, headers, sources, expected, base, date, shared):
    target = combine.TARGET
    root = combine.prepare(work, target)
    concurrency = work / "_Concurrency.swiftmodule"
    concurrency.mkdir()
    interface = root / "linux/_Concurrency.swiftmodule/x86_64-unknown-linux-gnu.swiftinterface"
    text = interface.read_text().replace("-target x86_64-unknown-linux-gnu", "-target " + target)
    (concurrency / "arm64-apple-macos.swiftinterface").write_text(
        re.sub(r"@backDeployed\([^)]*\)", "", text))
    flags = ["swiftc", "-frontend", "-O", "-target", target, "-I", work, "-I", headers,
             "-Xcc", "-ffreestanding", "-disable-implicit-string-processing-module-import",
             "-enable-library-evolution", "-module-cache-path", work / "cache"]
    run(*flags, "-parse-as-library", "-disable-availability-checking", "-disable-objc-interop",
        "-module-name", "Combine", *sources, "-emit-module", "-o", work / "Combine.swiftmodule")
    notices = base / "notifications"
    if shared:
        shared_imports(work, headers, expected, notices, date, *shared)
    for path in (notices / "diagnostic", notices / "interop", base / "locale",
                 date / "interop", HERE / "interop"):
        flags.extend(["-I", path])
    baseline = [*flags, "-parse-as-library", "-module-name", "Foundation",
                base / "Localization.swift", base / "locale/Locale.swift",
                notices / "Notifications.swift", date / "Date.swift"]
    run(*baseline, "-emit-object", "-o", work / "before.o")
    before, _ = combine.symbols(work / "before.o")
    probe.require_equal("omission", sorted(expected & before), [])
    provider = [*baseline, HERE / "Timers.swift"]
    run(*provider, "-emit-module", "-o", work / "Foundation.swiftmodule")
    run(*provider, "-emit-object", "-o", work / "Foundation.o")
    run(*provider, "-emit-ir", "-o", work / "Foundation.ll")
    run(*flags, "-module-name", "Consumer", HERE / "Client.swift", "-emit-object", "-o", work / "client.o")
    public, needs = combine.symbols(work / "Foundation.o")
    _, client = combine.symbols(work / "client.o")
    probe.require_equal("missing client references", sorted(expected - client), [])
    probe.require_equal("missing definitions", sorted((before | expected) - public), [])
    ir = (work / "Foundation.ll").read_text()
    signature, = (line for line in ir.splitlines() if line.startswith("define swiftcc") and "publish5every" in line)
    if not re.search(r'swiftcc (?:noalias )?ptr .*\(double %0, i64 %1, i8 %2, ptr %3, ptr %4, ptr .*%5, ptr .*swiftself', signature):
        raise ValueError(signature)
    for selector in ("timerWithTimeInterval:repeats:block:", "addTimer:forMode:", "setTolerance:", "invalidate"):
        if selector not in ir:
            raise ValueError(selector)
    native = {s[1:] for s in needs | client if s.startswith("_$s7Combine")}
    linux = set(sp.check_output(["llvm-nm", "-D", "-gjU", work / "host/libCombine.so"], text=True).splitlines())
    probe.require_equal("missing Combine dependencies", sorted(native - linux), [])
    print(f"PASS six ARM64 imports and providers, {len(before)} prior exports, {len(native)} Combine references")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--thin", type=Path, required=True)
    parser.add_argument("--image", type=Path)
    parser.add_argument("--base", type=Path, default=HERE.parent / "swift_foundation")
    parser.add_argument("--date", type=Path, default=HERE.parent / "swift_date")
    parser.add_argument("--shared", nargs=2, type=Path, metavar=("URL_DIR", "SHARED_DIR"))
    args = parser.parse_args()
    expected = required(args.thin)
    if args.image:
        rows = sp.check_output(["llvm-objdump", "--macho", "--exports-trie", args.image], text=True)
        direct = {r.split()[1] for r in rows.splitlines() if r.startswith("0x")}
        probe.require_equal("SDK exports", sorted(expected - direct), [])
        print("PASS direct timer exports")
    else:
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            sources = combine.extract_sources(work)
            headers = work / "COpenCombineHelpers/include"
            host(work, headers, sources)
            diagnostic(work, headers, sources, expected, args.base, args.date, args.shared)
