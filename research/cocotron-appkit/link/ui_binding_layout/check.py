# SPDX-License-Identifier: Apache-2.0
"""Run the alternate binding layout with Swift 6 against separate Linux clients."""
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
LINK = HERE.parent


def run(work):
    swift = ["swiftc", "-swift-version", "6"]
    subprocess.run([*swift, "-emit-library", "-emit-module", "-enable-library-evolution",
                    "-module-name", "SwiftUI", HERE / "BindingState.swift",
                    LINK / "ui_animation/Animation.swift", "-o", "libSwiftUI.so"],
                   cwd=work, check=True)
    required = set((LINK / "binding_state/imports.txt").read_text().splitlines())
    names = subprocess.check_output(["nm", "-D", "--defined-only", "-j", work / "libSwiftUI.so"],
                                    text=True)
    missing = required - {"_" + name for name in names.splitlines()}
    if missing:
        raise ValueError(f"missing Linux definitions: {sorted(missing)}")
    for directory in (HERE, LINK / "binding_state", LINK / "ui_animation"):
        flags = ["-parse-as-library"] if directory.name == "ui_animation" else []
        client = work / directory.name
        subprocess.run([*swift, *flags, "-I", work, "-L", work, "-lSwiftUI",
                        "-Xlinker", "-rpath", "-Xlinker", work,
                        directory / "Client.swift", "-o", client], check=True)
        subprocess.run([client], check=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp))
