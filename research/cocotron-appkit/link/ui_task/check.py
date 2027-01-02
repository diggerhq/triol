# SPDX-License-Identifier: Apache-2.0
"""Verify task lifetimes and the six strong Ghostty task modifier imports."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK))
from combine import prepare, probe, symbols

SOURCE = HERE / "Tasks.swift"
REQUIRE = probe.require_equal
FLAGS = ["-swift-version", "6", "-parse-as-library", "-enable-library-evolution"]


def run(*args, **kwargs):
    sp.run(args, timeout=180, check=True, **kwargs)


def required(thin):
    data = thin.read_bytes()
    REQUIRE("Ghostty", hashlib.sha256(data).hexdigest(), probe.PIN["sha256"])
    REQUIRE("ordinal 22", probe.macho.read(data)["dylibs"][21]["name"],
            "/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI")
    names = {name for i, (name, ordinal, weak) in enumerate(probe.chained(data))
             if i in (1541, 1542, 1543, 1687, 1688, 1689) and ordinal == 22 and not weak}
    REQUIRE("strong count", len(names), 6)
    REQUIRE("group", sorted(names), sorted((HERE / "imports.txt").read_text().splitlines()))
    for path in LINK.glob("ui_*/imports.txt"):
        if path.parent != HERE:
            REQUIRE(str(path), sorted(names.intersection(path.read_text().splitlines())), [])
    return names


def graph(work):
    # Same View and ViewModifier dispatch as ui_modifier, without unrelated
    # platform leaves or geometry. The full build uses its normal graph.
    view = (LINK / "ui_view/View.swift").read_text().split("extension Text: View")[0]
    view = view.replace("fileprivate ", "internal ")
    (work / "View.swift").write_text("\n".join(line for line in view.splitlines()
                                               if "case text(" not in line and "case color(" not in line))
    modifier = (LINK / "ui_modifier/Modifier.swift").read_text().split("    public func frame(")[0]
    (work / "Modifier.swift").write_text(modifier.replace("import CoreGraphics", "") + "}\n")
    return [work / "View.swift", work / "Modifier.swift", LINK / "ui_environment/Environment.swift",
            LINK / "ui_values/Values.swift"]


def host(work, sources):
    library = ["swiftc", *FLAGS, "-module-name", "SwiftUI", *sources,
               "-emit-module", "-emit-library", "-o", work / "libSwiftUI.so"]
    run(*library, SOURCE)
    run("swiftc", "-swift-version", "6", "-parse-as-library", "-I", work, "-L", work,
        "-lSwiftUI", HERE / "Host.swift", "-o", work / "host")
    env = dict(os.environ, LD_LIBRARY_PATH=str(work))
    run(work / "host", cwd=work, env=env)
    mutant = work / "Tasks.swift"
    mutant.write_text(SOURCE.read_text().replace("previous?.task.cancel()", ""))
    run(*library, mutant)
    bad = sp.run([work / "host"], env=env, cwd=work, timeout=10, capture_output=True)
    if not bad.returncode or b"old task still active" not in bad.stderr:
        raise ValueError("client missed absent ID cancellation")
    print("PASS missing ID cancellation detected")


def layout(ir):
    for stem, fields, vector in [("13_TaskModifier", ["yyYaYbYAc", "ScP"], 2),
                                 ("18_TaskValueModifier", ["yyYaYbYAc", "ScP", "x"], 4)]:
        prefix = '@"$s7SwiftUI' + stem + 'V'
        descriptor, = (line for line in ir if line.startswith(prefix + 'Mn"'))
        reflection, = (line for line in ir if line.startswith(prefix + 'MF"'))
        REQUIRE(stem + " offset vector", f"i32 {len(fields)}, i32 {vector}," in descriptor, True)
        REQUIRE(stem + " fields", re.findall(r'ptr @"symbolic ([^"]+)"', reflection)[1:], fields)
        if vector == 4:
            REQUIRE("Equatable ID", "got.$sSQMp" in descriptor, True)
    print("PASS action, priority and ID field order, metadata offset vectors and Equatable constraint")


def arm(work, sources, names):
    target = "arm64-apple-macosx15.0"
    root = prepare(work, target)
    concurrency = work / "_Concurrency.swiftmodule"
    concurrency.mkdir()
    interface = root / "linux/_Concurrency.swiftmodule/x86_64-unknown-linux-gnu.swiftinterface"
    text = interface.read_text().replace("-target x86_64-unknown-linux-gnu", "-target " + target)
    (concurrency / "arm64-apple-macos.swiftinterface").write_text(
        re.sub(r"@backDeployed\([^)]*\)", "", text))
    flags = ["swiftc", "-frontend", *FLAGS, "-target", target, "-I", work, "-O",
             "-disable-availability-checking", "-disable-implicit-string-processing-module-import"]
    base = [*flags, "-module-name", "SwiftUI", *sources]
    run(*base, "-emit-object", "-o", work / "before.o")
    before, _ = symbols(work / "before.o")
    REQUIRE("omission", sorted(before & names), [])
    for action, suffix in [("module", "swiftmodule"), ("object", "o"), ("ir", "ll")]:
        run(*base, SOURCE, "-emit-" + action, "-o", work / ("SwiftUI." + suffix))
    run(*flags, "-module-name", "Separate", HERE / "TaskDemand.swift", "-emit-object", "-o", work / "client.o")
    public, _ = symbols(work / "SwiftUI.o")
    _, client = symbols(work / "client.o")
    REQUIRE("missing providers", sorted(names - public), [])
    REQUIRE("separate consumer", sorted(s for s in client if s.startswith("_$s7SwiftUI")), sorted(names))
    layout((work / "SwiftUI.ll").read_text().splitlines())
    print("PASS six pinned ARM64 imports, providers and omission control")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("thin", type=Path)
    args = parser.parse_args()
    names = required(args.thin)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        sources = graph(root)
        native = root / "host"
        native.mkdir()
        host(native, sources)
        arm(root, sources, names)
