# SPDX-License-Identifier: Apache-2.0
"""Exercise pinned Ghostty's conflict checks. Never install CoreDock stubs."""
import csv
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
REV = "83fb95624b0439ee660c2679b43b38c8b63769cd"
APP = "/System/Library/Frameworks/ApplicationServices.framework/Versions/A/ApplicationServices"


def source(repo, path):
    return subprocess.check_output(["git", "--no-replace-objects", "-C", repo, "show",
                                    REV + ":macos/Sources/" + path], text=True)


def member(text, first):
    start = text.index(first)
    return text[start:text.index("\n    }", start) + 6]


def check(repo, tmp):
    display = (HERE.parent / "tirol_display.m").read_text()
    if "- (NSRect)visibleFrame { return [self frame]; }" not in display:
        raise ValueError("review changed C05 work area")
    screen = source(repo, "Helpers/Extensions/NSScreen+Extension.swift")
    position = source(repo, "Features/QuickTerminal/QuickTerminalPosition.swift")
    controller = source(repo, "Features/QuickTerminal/QuickTerminalController.swift")
    conflict = controller.index("        if position.conflictsWithDock(on: screen) {")
    branch = controller[conflict:controller.index("\n        }\n", controller.index("        } else {", conflict)) + 10]
    harness = ("\nclass Controller {\n    private var hiddenDock: HiddenDock?\n" +
               member(controller, "    private class HiddenDock {") +
               "\n    func update(_ position: QuickTerminalPosition, _ screen: NSScreen) {\n" +
               branch + "\n    }\n}\n")
    dock = source(repo, "Helpers/Private/Dock.swift")
    with (ROOT / "research/v2-demand/matrix.tsv").open() as f:
        names = {row["symbol"] for row in csv.DictReader(f, delimiter="\t")
                 if row["lib"] == APP and "ghostty" in row["app_ids"].split(",")
                 and row["symbol"].startswith("_CoreDock")}
    if len(names) != 3 or any(f'@_silgen_name("{s[1:]}")' not in dock for s in names):
        raise ValueError(names)

    # Compile the actual wrappers and predicates. Only the host spies stand in
    # for service requests. No test symbol is linked into the Mach-O control.
    main = tmp / "main.swift"
    wrapper = dock[dock.index("enum DockOrientation"):]
    for call, spy in [("GetAutoHideEnabled", "observeRead"), ("SetAutoHideEnabled", "observeWrite"),
                      ("GetOrientationAndPinning", "observeEdge")]:
        wrapper = wrapper.replace("CoreDock" + call, spy)
    main.write_text((HERE / "Screen.swift").read_text() + wrapper +
                    "\nextension NSScreen {\n" + member(screen, "    var hasDock:") + "\n}\n" +
                    position[position.index("enum QuickTerminalPosition"):position.index("    ///")] +
                    member(position, "    func conflictsWithDock(") + "\n}\n" +
                    harness + (HERE / "Test.swift").read_text())
    subprocess.run(["swiftc", main, "-o", tmp / "test"], check=True)
    subprocess.run([tmp / "test"], check=True)

    build = ROOT / "frameworks/ApplicationServices/guest/build.sh"
    subprocess.run([build, tmp], check=True)
    asm = ".data\n.p2align 3\n" + "".join(".quad " + n + "\n" for n in sorted(names))
    obj = tmp / "client.o"
    subprocess.run(["clang", "-target", "arm64-apple-macos14", "-x", "assembler",
                    "-c", "-", "-o", obj], input=asm, text=True, check=True)
    r = subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                        "-dylib", "-undefined", "error", "-o", tmp / "client.dylib", obj,
                        tmp / "ApplicationServices"], capture_output=True, text=True)
    errors = sorted(line for line in r.stderr.splitlines() if "error:" in line)
    if r.returncode != 1 or errors != sorted("ld64.lld: error: undefined symbol: " + n for n in names):
        raise ValueError(r.stderr)
    print("AX-only ApplicationServices missing exactly", *sorted(names))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as out:
        check(Path(sys.argv[1]), Path(out))
