# SPDX-License-Identifier: Apache-2.0
"""Run the selection host client and verify independent ARM64 demand."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK))
from combine import symbols, probe, prepare

VIEW = (LINK / "ui_view/View.swift").read_text().replace("fileprivate ", "internal ")
BASE = [LINK / "ui_environment/Environment.swift", LINK / "ui_values/Values.swift"]


def run(*args, **kwargs):
    sp.run(args, check=True, **kwargs)


def host(work, color):
    probe.require_equal("Color", hashlib.sha256(color.read_bytes()).hexdigest(),
                        "05bdf886647df773aa546be419f8add7341e3e172a45957aa30e6c54989c7ce7")
    (work / "View.swift").write_text(VIEW)
    shutil.copy(LINK / "ui_text/Text.swift", work)
    for patch in (LINK / "ui_attributed/text.patch", HERE / "view.patch"):
        run("patch", "-F0", "-p1", "-i", patch, cwd=work)
    # Use Linux Foundation's CGFloat for the isolated font build.
    (work / "Graphics.swift").write_text("@_exported import struct Foundation.CGFloat\n")
    run("swiftc", "-module-name", "CoreGraphics", "-emit-module", "Graphics.swift", cwd=work)
    flags = ["swiftc", "-swift-version", "6", "-I", work]
    library = [*flags, "-module-name", "SwiftUI", "-emit-library", "-emit-module",
               "-enable-library-evolution", *BASE, "View.swift", "Text.swift", color,
               LINK / "ui_localized/Key.swift", LINK / "ui_font/Font.swift",
               LINK / "ui_structure/Structure.swift", LINK / "ui_attributed/Attributed.swift",
               HERE / "Selection.swift", "-o", "libSwiftUI.so"]
    run(*library, HERE / "Session.swift", cwd=work)
    run(*flags, "-parse-as-library", "-L", work, "-lSwiftUI", HERE / "Host.swift", "-o", "host", cwd=work)
    env = dict(os.environ, LD_LIBRARY_PATH=str(work))
    run(work / "host", cwd=work, env=env)
    source = (HERE / "Session.swift").read_text()
    (work / "Session.swift").write_text(source.replace("environment[SelectableKey.self], ", ""))
    run(*library, "Session.swift", cwd=work)
    control = sp.run([work / "host"], cwd=work, env=env, capture_output=True)
    if not control.returncode or b"Precondition failed" not in control.stderr:
        raise ValueError("client missed selection leaking into disabled text")
    print("PASS disabled guard omission detected")


def arm(work, thin):
    data = thin.read_bytes()
    probe.require_equal("slice", hashlib.sha256(data).hexdigest(), probe.PIN["sha256"])
    expected = {name for i, (name, ordinal, weak) in enumerate(probe.chained(data))
                if ordinal == 22 and not weak and i in (1754, 1755, 1756, 1757, 1877, 1878)}
    probe.require_equal("pinned slots", len(expected), 6)
    probe.require_equal("group", sorted(expected), sorted((HERE / "imports.txt").read_text().splitlines()))
    target = "arm64-apple-macosx15.0"
    prepare(work, target)
    # Keep the actual View requirements, witnesses and environment. This
    # modifier-only diagnostic does not need the platform text/color leaves.
    graph = VIEW.split("extension Text: View")[0]
    (work / "View.swift").write_text("\n".join(line for line in graph.splitlines()
                                               if "case text(" not in line and "case color(" not in line))
    flags = ["swiftc", "-frontend", "-swift-version", "6", "-target", target, "-I", work,
             "-disable-implicit-string-processing-module-import", "-parse-as-library",
             "-enable-library-evolution", "-O"]
    base = [*flags, "-module-name", "SwiftUI", *BASE, "View.swift"]
    run(*base, "-emit-object", "-o", "before.o", cwd=work)
    for action, suffix in [("module", "swiftmodule"), ("object", "o"), ("ir", "ll")]:
        run(*base, HERE / "Selection.swift", "-emit-" + action, "-o", "SwiftUI." + suffix, cwd=work)
    run(*flags, "-module-name", "Consumer", HERE / "SelectionDemand.swift",
        "-emit-object", "-o", "client.o", cwd=work)
    before, _ = symbols(work / "before.o")
    public, _ = symbols(work / "SwiftUI.o")
    _, client = symbols(work / "client.o")
    probe.require_equal("omission", sorted(expected & before), [])
    probe.require_equal("missing providers", sorted(expected - public), [])
    probe.require_equal("missing consumer imports", sorted(expected - client), [])
    definitions = [line for line in (work / "SwiftUI.ll").read_text().splitlines()
                   if line.startswith("define swiftcc void")]
    init, = (line for line in definitions if "EnabledTextSelectabilityVACycfC" in line)
    method, = (line for line in definitions if "13textSelection" in line)
    probe.require_equal("indirect initializer", "sret(" in init, True)
    position = 0
    for argument in ("sret(%swift.opaque)", "%1,", "%Self,", "%S,", "%Self.View,",
                     "%S.TextSelectability,", "swiftself"):
        position = method.index(argument, position) + len(argument)
    print("PASS six strong SwiftUI providers and independent ARM64 imports")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("thin", type=Path)
    parser.add_argument("color", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        (work / "arm").mkdir()
        arm(work / "arm", args.thin)
        host(work, args.color.resolve())
