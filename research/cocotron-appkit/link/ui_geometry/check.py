# SPDX-License-Identifier: Apache-2.0
"""Verify geometry proposals and preference reduction on the gesture baseline."""

import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.ui_button import check as button

require = button.require


def prepare(a, work, target):
    src, pins = button.sources(a, work, target)
    layout = work / "Layout.swift"
    require(
        "gesture layout",
        button.digest(layout),
        "b7456c0e3962f3c12cab2223372b2462173fdda3f3d330a1ad5e739417bb85de",
    )
    subprocess.run(
        ["patch", "-F0", layout, HERE / "layout.patch"], cwd=work, check=True
    )
    return [*src, HERE.parent / "ui_gesture/Gesture.swift"], pins


def abi(thin, image, group):
    # The sixth requirement (equality) is weak in the pinned executable.
    symbols = {}
    for line in button.output("llvm-nm", "-ngU", image):
        fields = line.split()
        if len(fields) == 3 and fields[-1] in group:
            symbols[fields[-1]] = int(fields[0], 16)
    base = "_$s7SwiftUI13PreferenceKeyMp"
    requirements = sorted(
        (n for n in group if n.endswith(("Tl", "Tq"))), key=symbols.get
    )
    require(
        "PreferenceKey offsets",
        [symbols[n] - symbols[base] for n in requirements],
        [24, 32, 40, 48, 56, 64],
    )
    binds = {
        int(r[2], 16): r[-1]
        for r in button.prior.rows(thin)
        if r[1] == "__const" and r[4] == "bind" and r[-1] in group
    }
    require(
        "PreferenceKey strong block",
        [binds.get(0x100F3EE10 + i * 8) for i in range(6)],
        [base, *requirements[:-1]],
    )
    weak = {
        n
        for n, o, w in button.probe.chained(thin.read_bytes())
        if o == 22 and w and n in group
    }
    require("weak equality", weak, {n for n in group if "_preferenceValuesEqual" in n})
    require("last requirement", requirements[-1] in weak, True)
    lines = button.output("llvm-objdump", "-d", image)
    for suffix, expected in [
        ("ProxyVc_tcfC", ["ret"]),
        ("sizeSo6CGSizeVvg", ["ldp d0, d1, [x20]", "ret"]),
    ]:
        (symbol,) = [n for n in group if n.endswith(suffix)]
        (idx,) = [
            i for i, line in enumerate(lines) if line.endswith("<" + symbol + ">:")
        ]
        require(
            symbol,
            [
                " ".join(line.split()[2:])
                for line in lines[idx + 1 : idx + 1 + len(expected)]
            ],
            expected,
        )


def build(a):
    extra = [HERE / "Geometry.swift"]
    image, group, *_ = button.check_group(
        a,
        HERE,
        extra,
        "6e03601819910f92a306a03b2af4e79d3ca53e89c04c22e21d4b7e9340f85d18",
        (654, 21, 407, 4),
        (291, {"rebase": 1765, "bind": 378}),
        prepare,
    )
    abi(a.thin, image, group)
    button.native(
        a,
        extra,
        [
            ("geometry", ["-parse-as-library", HERE / "Client.swift"]),
            (
                "gestures",
                ["-parse-as-library", HERE.parent / "ui_gesture/Client.swift"],
            ),
        ],
        prepare,
    )

    print(
        "PASS 19 new strong and 2 new weak, 407 strong and 4 weak total, 247 remaining"
    )


if __name__ == "__main__":
    build(button.arguments(__doc__))
