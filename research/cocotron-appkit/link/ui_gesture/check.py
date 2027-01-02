# SPDX-License-Identifier: Apache-2.0
"""Replay the installed ARM64 gesture group and independent Linux controls."""

import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.ui_button import check as button

require = button.require


def abi(image, group):
    lines = button.output("llvm-objdump", "-d", image)

    def check(suffix, expected):
        (symbol,) = [n for n in group if n.endswith(suffix)]
        (idx,) = [
            i for i, line in enumerate(lines) if line.endswith("<" + symbol + ">:")
        ]
        actual = [
            " ".join(line.split()[2:])
            for line in lines[idx + 1 : idx + 1 + len(expected)]
        ]
        require(symbol, actual, expected)

    check("CoordinateH0OtcfC", ["str d0, [x8]", "ldp q0, q1, [x0]"])
    check("locationSo7CGPointVvg", ["ldp d0, d1, [x20, #0x10]", "ret"])
    check(
        "translationSo6CGSizeVvg",
        ["ldp q0, q1, [x20]", "fsub.2d v0, v1, v0", "mov d1, v0[1]", "ret"],
    )


def concrete(work, src, flags, run, group):
    # A concrete associated recognizer changes client witness selection.
    wrong = work / "concrete"
    wrong.mkdir()
    changed = wrong / "Gesture.swift"
    code = src[-1].read_text()
    for old, new in [
        ("some GestureRecognizer<Value>", "DistanceRecognizer"),
        ("private struct DistanceRecognizer", "public struct DistanceRecognizer"),
        (
            "    typealias Value = DragGesture.Value",
            "    public typealias Value = DragGesture.Value",
        ),
        (
            "    func recognize(_ sample: GestureSample) -> Value? {",
            "    public func recognize(_ sample: GestureSample) -> Value? {",
        ),
    ]:
        require(old, code.count(old), 1)
        code = code.replace(old, new)
    changed.write_text(code)
    run(
        *flags,
        "-module-name",
        "SwiftUI",
        "-emit-module",
        *src[:-1],
        changed,
        "-o",
        wrong / "SwiftUI.swiftmodule",
    )
    run(
        *flags,
        "-module-name",
        "Separate",
        "-I",
        wrong,
        "-emit-object",
        HERE / "Client.swift",
        "-o",
        wrong / "Client.o",
    )
    needs = set(button.output("llvm-nm", "-uj", wrong / "Client.o"))
    prefix = "_$s7SwiftUI11DragGestureVAA0D0AA"
    require("concrete recognizer", group - needs, {prefix + "Mc"})
    require("direct witness", prefix + "WP" in needs, True)


def build(a):
    extra = [HERE / "Gesture.swift"]
    image, group, src, flags, run = button.check_group(
        a,
        HERE,
        extra,
        "a4b9600c53d5bd02d5da4462fcb6f6a9edf9c5f605fc25dd750bb7f3f8bf6c02",
        (654, 21, 388, 2),
        (287, {"rebase": 1631, "bind": 368}),
    )
    abi(image, group)
    concrete(a.work, src, flags, run, group)
    button.native(
        a, extra, [("gestures", ["-parse-as-library", HERE / "Client.swift"])]
    )
    print(
        "PASS 21 new, 388 strong, 2 weak, 266 remaining. Concrete recognizer rejected."
    )


if __name__ == "__main__":
    build(button.arguments(__doc__))
