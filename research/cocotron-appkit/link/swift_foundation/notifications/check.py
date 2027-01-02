# SPDX-License-Identifier: Apache-2.0
"""Run real Linux notification subscriptions, then inspect a diagnostic ARM64 object."""
import argparse
import csv
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from build import ID, SOURCE, exports, imports, output, probe
from link import combine
from link.swift_interface import prepare

NOTICES = HERE / "Notifications.swift"


def required(thin):
    baseline = imports(thin)
    slots = set(range(419, 424)) | set(range(597, 601))
    data = thin.read_bytes()
    symbols = {n for i, (n, ordinal, weak) in enumerate(probe.chained(data))
               if i in slots and ordinal == 4 and not weak}
    with (HERE.parents[3] / "v2-demand/matrix.tsv").open() as f:
        matrix = {row["symbol"] for row in csv.DictReader(f, delimiter="\t")
                  if row["lib"] == ID and "ghostty" in row["app_ids"].split(",")
                  and row["symbol"].startswith("_$s") and "Notification" in row["symbol"]}
    probe.require_equal("strong notifications", len(symbols), 9)
    probe.require_equal("matrix", sorted(symbols), sorted(matrix))
    return baseline | symbols


def run(*args, **kwargs):
    sp.run(args, check=True, timeout=180, **kwargs)


def host(work, headers, sources):
    local = work / "host"
    local.mkdir()
    run("clang++", "-std=c++17", "-fPIC", "-I", headers, "-c",
        headers.parent / "COpenCombineHelpers.cpp", "-o", "helpers.o", cwd=local)
    run("swiftc", "-I", headers, "-enable-library-evolution", "-emit-library", "-emit-module",
        "-whole-module-optimization", "-module-name", "Combine", *sources, "helpers.o",
        "-lstdc++", "-o", "libCombine.so", cwd=local)
    flags = ["swiftc", "-I", headers, "-I", local, "-L", local, "-lCombine"]
    library = [*flags, "-parse-as-library", "-O", "-module-name", "Notices", "-emit-module",
               "-emit-library", "-o", "libNotices.so"]
    run(*library, NOTICES, cwd=local)
    run(*flags, "-lNotices", HERE / "Client.swift", "-o", "client", cwd=local)
    env = dict(os.environ, LD_LIBRARY_PATH=str(local))
    run(local / "client", cwd=local, env=env)
    # A cancelled subscription ignores new values, which by itself cannot
    # detect a leaked center callback. Check at the callback boundary too.
    source = NOTICES.read_text()
    marker = "self?.deliver(note as NSNotification)"
    probe.require_equal("host observer", source.count(marker), 1)
    watched = "import Glibc\n" + source.replace(marker, 'if self?.token == nil { exit(79) }\n            ' + marker)
    test = local / "Notifications.swift"
    test.write_text(watched)
    run(*library, test, cwd=local)
    run(local / "client", cwd=local, env=env)
    test.write_text(watched.replace("center.removeObserver(old)", "_ = old"))
    run(*library, test, cwd=local)
    bad = sp.run([local / "client"], cwd=local, env=env, capture_output=True, timeout=20)
    if bad.returncode != 79:
        raise ValueError("removal control did not detect a retained observer")
    print("PASS missing removeObserver detected")


def diagnostic(work, headers, sources, expected):
    target = combine.TARGET
    root = prepare(work, target)
    concurrency = work / "_Concurrency.swiftmodule"
    concurrency.mkdir()
    interface = root / "linux/_Concurrency.swiftmodule/x86_64-unknown-linux-gnu.swiftinterface"
    text = interface.read_text().replace("-target x86_64-unknown-linux-gnu", "-target " + target)
    (concurrency / "arm64-apple-macos.swiftinterface").write_text(
        re.sub(r"@backDeployed\([^)]*\)", "", text))
    flags = ["swiftc", "-frontend", "-O", "-target", target, "-I", work, "-I", headers,
             "-Xcc", "-ffreestanding", "-disable-implicit-string-processing-module-import",
             "-parse-as-library", "-enable-library-evolution"]
    run(*flags, "-disable-availability-checking", "-disable-objc-interop",
        "-module-name", "Combine", *sources, "-emit-module", "-o", work / "Combine.swiftmodule")
    locale = HERE.parent / "locale"
    provider = [*flags, "-I", HERE / "interop", "-I", HERE / "diagnostic", "-I", locale,
                "-module-name", "Foundation", SOURCE, NOTICES, locale / "Locale.swift"]
    obj, ir = work / "Foundation.o", work / "Foundation.ll"
    run(*provider, "-emit-object", "-o", obj)
    run(*provider, "-emit-ir", "-o", ir)
    public, needs = combine.symbols(obj)
    probe.require_equal("missing definitions", sorted(expected - public), [])
    lines = ir.read_text().splitlines()
    for marker, attrs in [
        ("NotificationV36_unconditionally", ["swiftcc void", "sret("]),
        ("NotificationV4name6object", ["swiftcc void", "sret(", "i64"]),
        ("NotificationV6objectypSgvg", ["swiftcc void", "sret(", "swiftself"]),
        ("NotificationV8userInfoSD", ["swiftcc i64", "swiftself"]),
        ("NSNotificationCenterC10FoundationE9publisher3for", ["swiftcc void", "sret(", "swiftself"]),
    ]:
        line, = (s for s in lines if s.startswith("define swiftcc") and marker in s)
        probe.require_equal(marker, all(a in line for a in attrs), True)
    native = {s for s in needs if "Combine" in s}
    linux = set(output("llvm-nm", "-D", "-gjU", work / "host/libCombine.so"))
    probe.require_equal("missing Combine dependencies", sorted(s for s in native if s[1:] not in linux), [])
    print(f"PASS 9 notifications, 10 resources, 4 Locale, {len(native)} Combine dependencies")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--thin", type=Path, required=True)
    parser.add_argument("--image", type=Path)
    args = parser.parse_args()
    expected = required(args.thin)
    if args.image:
        table = exports(args.image)
        probe.require_equal("SDK exports", sorted(n for n in expected if table.get(n) != "direct"), [])
        print("PASS direct notification and resource exports")
    else:
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            sources = combine.extract_sources(work)
            headers = work / "COpenCombineHelpers/include"
            host(work, headers, sources)
            diagnostic(work, headers, sources, expected | imports(args.thin, locale=True))
