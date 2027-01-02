# SPDX-License-Identifier: Apache-2.0
"""Test lifecycle behavior on Linux and compiler-generated ARM64 ABI in scratch."""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK.parent))
from link import combine
from link.check import digest, output, probe
from link.swift_interface import prepare

require = probe.require_equal
PREFIX = ("_$s7SwiftUI16SubscriptionViewV", "_$s7SwiftUI20_ValueActionModifierV",
          "_$s7SwiftUI25_AppearanceActionModifierV")
LIB = "/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI"


def demand(path):
    require("arm64 main", digest(path), probe.PIN["sha256"])
    arm = path.read_bytes()
    require("ordinal 22", probe.macho.read(arm)["dylibs"][21]["name"], LIB)
    names = set((HERE / "imports.txt").read_text().splitlines())
    hits = {i: n for i, (n, o, weak) in enumerate(probe.chained(arm))
            if o == 22 and not weak and n.startswith(PREFIX)}
    require("slots", sorted(hits), [1631, 1632, 1734, 1735, 1768, 1769])
    require("imports", set(hits.values()), names)
    print("PASS six strong Ghostty imports", flush=True)
    return names


def run(*cmd, **kwargs):
    subprocess.run(cmd, check=True, **kwargs)


def graph(work, host):
    # Retain the actual dispatch protocols and generic bodies. Omit the
    # unrelated text/color leaves and geometry, except for IDView's target.
    view = (LINK / "ui_view/View.swift").read_text().split("extension Text: View")[0]
    view = view.replace("fileprivate ", "internal ").replace(
        "case text([Text.Run])\n        case color(Color.Components)", "case layout(TestGeometry, [Node])")
    (work / "View.swift").write_text(view + "\n@_spi(Tirol) public enum TestGeometry { case target(AnyHashable) }\n")
    modifier = (LINK / "ui_modifier/Modifier.swift").read_text().split("    public func frame(")[0]
    (work / "Modifier.swift").write_text(modifier.replace("import CoreGraphics", "") + "}\n")
    for name in ("Structure", "Items"):
        shutil.copyfile(LINK / ("ui_" + name.lower()) / (name + ".swift"), work / (name + ".swift"))
    require("Host.swift", digest(host), "f4184b3effb2966631d0c17ff2fab454f100900d6c829807bcb606747918110e")
    drawing = host.read_text().replace("public import HostingKit",
                                       "public import HostingKit\nimport ObjectiveC\nimport Presentation")
    marker = "    open var rootView: Content {"
    (work / "DrawingHost.swift").write_text(drawing.replace(
        marker, (LINK / "ui_image/presentation/draw.swift.inc").read_text() + "\n" + marker))
    for name in ("structure", "items", "drawinghost"):
        run("patch", "-p1", "-F0", "-i", HERE / (name + ".patch"), cwd=work)
    items = work / "Items.swift"
    code = items.read_text()
    items.write_text(code[code.index("public struct ForEach"):code.index("public protocol _ViewTraitKey")])
    # Only the CPU HostingRoot is needed. The AppKit draw path needs the SDK.
    host = work / "DrawingHost.swift"
    code = host.read_text()
    host.write_text(code[code.index("@_spi(Tirol) public struct HostingRoot"):code.index("#if os(macOS)")])
    return [LINK / "ui_values/Values.swift", LINK / "ui_environment/Environment.swift",
            *[work / (name + ".swift") for name in ("View", "Modifier", "Structure", "Items", "DrawingHost")],
            HERE / "LifecycleSession.swift", HERE / "Lifecycle.swift"]


def linux(work, headers, publishers, sources, names, notifications):
    run("clang++", "-std=c++17", "-fPIC", "-I", headers, "-c",
        headers.parent / "COpenCombineHelpers.cpp", "-o", work / "helpers.o")
    swift = ["swiftc", "-I", headers, "-I", work, "-L", work]
    library = ["-enable-library-evolution", "-emit-library", "-emit-module", "-whole-module-optimization"]
    run(*swift, *library, "-module-name", "Combine", *publishers, work / "helpers.o", "-lstdc++",
        "-o", work / "libCombine.so")
    swift += ["-swift-version", "6", "-parse-as-library", "-lCombine"]
    lib = work / "libSwiftUI.so"
    run(*swift, *library, "-module-name", "SwiftUI", *sources, "-o", lib)
    public = {"_" + n for n in output("nm", "-Dj", "--defined-only", lib)}
    require("Linux exports", sorted(names - public), [])
    run(*swift, "-lSwiftUI", HERE / "Host.swift", HERE / "LifecycleDemand.swift", "-o", work / "client")
    env = dict(os.environ, LD_LIBRARY_PATH=str(work))
    run(work / "client", env=env)
    if notifications:
        require("notification source", digest(notifications),
                "67b87db730ef876754982ac7f2289b52b2a22e8067e7f3a11240ffe4df617829")
        run("swiftc", "-I", headers, "-I", work, "-L", work, "-lCombine", "-parse-as-library",
            "-module-name", "Notices", "-emit-library", "-emit-module", notifications,
            "-o", work / "libNotices.so")
        run(*swift, "-lSwiftUI", "-lNotices", HERE / "NotificationHost.swift", "-o", work / "notice")
        run(work / "notice", env=env)


def arm64(base, headers, publishers, sources, names):
    work = base / "arm"
    work.mkdir()
    target = combine.TARGET
    root = prepare(work, target)
    concurrency = work / "_Concurrency.swiftmodule"
    concurrency.mkdir()
    interface = root / "linux/_Concurrency.swiftmodule/x86_64-unknown-linux-gnu.swiftinterface"
    text = interface.read_text().replace("-target x86_64-unknown-linux-gnu", "-target " + target)
    (concurrency / "arm64-apple-macos.swiftinterface").write_text(re.sub(r"@backDeployed\([^)]*\)", "", text))
    swift = ["swiftc", "-frontend", "-disable-availability-checking", "-disable-readonly-static-objects",
             "-module-cache-path", work / "cache", "-O", "-target", target, "-I", work, "-I", headers,
             "-Xcc", "-ffreestanding", "-disable-objc-interop", "-disable-implicit-string-processing-module-import",
             "-parse-as-library", "-enable-library-evolution"]
    run(*swift, "-module-name", "Combine", *publishers, "-emit-module", "-o", work / "Combine.swiftmodule")
    swift += ["-swift-version", "6"]
    # TupleView uses a reflection SPI absent from the public diagnostic interface.
    sources = [p for p in sources if p.name != "Structure.swift"]
    obj = work / "SwiftUI.o"
    run(*swift, "-module-name", "SwiftUI", *sources, "-emit-module-path", work / "SwiftUI.swiftmodule",
        "-emit-object", "-o", obj)
    client = work / "Client.o"
    run(*swift, "-module-name", "Separate", HERE / "LifecycleDemand.swift", "-emit-object", "-o", client)
    public, _ = combine.symbols(obj)
    _, imports = combine.symbols(client)
    require("ARM64 definitions", sorted(names - public), [])
    support = set((HERE / "support.txt").read_text().splitlines())
    require("client-only metadata", {n for n in imports if n.startswith(PREFIX)} - names, support)
    require("metadata definitions", sorted(support - public), [])
    require("ARM64 client", sorted(names - imports), [])
    print("PASS six ARM64 definitions and optimized client references")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("thin", type=Path)
    parser.add_argument("host", type=Path)
    parser.add_argument("--notifications", type=Path)
    args = parser.parse_args()
    names = demand(args.thin)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        sources = graph(work, args.host)
        publishers = combine.extract_sources(work)
        headers = work / "COpenCombineHelpers/include"
        linux(work, headers, publishers, sources, names, args.notifications)
        arm64(work, headers, publishers, sources, names)
