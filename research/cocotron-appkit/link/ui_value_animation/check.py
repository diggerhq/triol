# SPDX-License-Identifier: Apache-2.0
"""Signed slice demand, Linux CPU behavior and Darwin log getter ABI."""
from pathlib import Path
from types import SimpleNamespace
import os
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
LINK = HERE.parent
sys.path.insert(0, str(LINK.parent))
from link.check import digest, probe
from link.ui_direct import check as direct
from link.ui_transaction import check as transaction
from link.ui_modifier import check as modifier
from link.swift_os import check as logger


def check(work, thin, color, numeric):
    require = probe.require_equal
    require("slice", digest(thin), probe.PIN["sha256"])
    strong = {n for n, o, weak in probe.chained(thin.read_bytes()) if o == 22 and not weak}
    expected = set((HERE/"imports.txt").read_text().splitlines())
    require("imports", {n for n in strong if n.startswith((
        "_$s7SwiftUI18_AnimationModifier", "_$s7SwiftUI13_VariadicViewO4Tree",
        "_$s7SwiftUI3LogO", "_$s7SwiftUI4ViewPAAE9animation_5value"))}, expected)
    for path in (color, LINK/"ui_font/Font.swift", LINK/"ui_animation/Animation.swift"):
        direct.freeze(path, work)
    transaction.freeze(work/"Animation.swift", work/"Animation.swift")
    files, _ = modifier.sources(SimpleNamespace(direct=work, transaction=work), work, False)
    bridge = ["-Xcc", f"-fmodule-map-file={HERE}/RuntimeLog.modulemap"]
    swift = ["swiftc", "-swift-version", "6", "-parse-as-library", "-I", numeric, *bridge]
    for unit in ("runtime", "decode"):
        subprocess.run(["clang", "-ffreestanding", "-fPIC", "-c",
                        logger.ROOT/f"runtime/oslog/{unit}.c"], check=True, cwd=work)
    subprocess.run([*swift, "-enable-library-evolution", "-emit-library", "-emit-module",
                    "-module-name", "SwiftUI", *files, HERE/"ValueAnimation.swift",
                    HERE/"Variadic.swift", HERE/"RuntimeLog.swift", "runtime.o", "decode.o",
                    "-L", numeric, "-lCoreGraphics", "-o", "libSwiftUI.so"], check=True, cwd=work)
    exports = {"_" + n for n in subprocess.check_output(
        ["nm", "-Dj", "--defined-only", work/"libSwiftUI.so"], text=True).splitlines()}
    log, = (n for n in expected if "Issues" in n)
    require("Linux descriptors and conformance", expected - exports, {log})
    subprocess.run([*swift, "-I", work, "-O", "-emit-object", HERE/"ValueDemand.swift",
                    "-o", "demand.o"], cwd=work, check=True)
    imports = {"_" + n for n in subprocess.check_output(
        ["nm", "-uj", work/"demand.o"], text=True).splitlines()}
    require("client references", expected - imports, {log})
    support = {"_$s7SwiftUI13_VariadicViewO4TreeVMa", "_$s7SwiftUI18_AnimationModifierVMa"}
    require("new client support", support - (imports & exports), set())
    require("support outside measured group", support & strong, set())
    subprocess.run([*swift, "-I", work, "-L", work, "-L", numeric, "-lSwiftUI",
                    "-lCoreGraphics", HERE/"Host.swift", "-o", "host"], cwd=work, check=True)
    result = subprocess.run([work/"host"], env=dict(os.environ, LD_LIBRARY_PATH=f"{work}:{numeric}"),
                            check=True, stderr=subprocess.PIPE)
    require("L10", result.stderr.splitlines(), [b"v=0|error|com.apple.runtime-issues|SwiftUI|none|invalid update"])
    arm = work/"arm"
    arm.mkdir()
    logger.build_object(arm)
    frontend = ["swiftc", "-frontend", "-O", "-target", "arm64-apple-macosx14.0",
                "-I", arm, *bridge, "-disable-implicit-concurrency-module-import",
                "-disable-implicit-string-processing-module-import", "-parse-as-library",
                "-enable-library-evolution"]
    subprocess.run([*frontend, "-module-name", "SwiftUI", HERE/"RuntimeLog.swift",
                    "-emit-object", "-o", arm/"log.o", "-emit-module-path",
                    arm/"SwiftUI.swiftmodule"], check=True)
    subprocess.run([*frontend, "-module-name", "Consumer", HERE/"LogDemand.swift",
                    "-emit-object", "-o", arm/"consumer.o"], check=True)
    def symbols(file, option):
        return subprocess.check_output(["llvm-nm", option, "-j", arm/file], text=True).splitlines()
    require("Darwin getter", log in symbols("log.o", "--defined-only"), True)
    require("Darwin provider", "_os_log_create" in symbols("log.o", "-u"), True)
    require("Darwin consumer", log in symbols("consumer.o", "-u"), True)
    print("PASS four Ghostty imports and ARM64 log getter")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp), *(Path(arg).resolve() for arg in sys.argv[1:]))
