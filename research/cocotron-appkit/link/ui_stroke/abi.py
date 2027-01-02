# SPDX-License-Identifier: Apache-2.0
"""Correlate selected pinned caller stores with Swift 6.4.2 ARM64 output."""

from pathlib import Path


def check(button, a, image, flags, run):
    require = button.require
    thin = a.thin.read_bytes()
    # The pinned thin executable's __TEXT starts at 0x100000000, file offset zero.
    for pc, word in {
        0x08F8B0: 0xAA0003F9,  # mov x25, x0
        0x08F944: 0xB9002279,  # str w25, [x19, #32]
        0x04CAC8: 0xB9001A60,  # str w0, [x19, #24]
        0x0FD990: 0xB9001A99,  # str w25, [x20, #24]
        0x0470C8: 0xB9801413,  # field 1 of RoundedRectangle
        0x047108: 0x3D800300,  # str q0, [x24]
        0x16A30C: 0x6D0026C8,  # stp d8, d9, [x22]
        0x16A310: 0x6D012ECA,  # stp d10, d11, [x22, #16]
        0x0D6AC0: 0xAA1A03E0,  # initialize Capsule style at base
        0x04C318: 0xB9802408,  # stroke field offset
        0x04C348: 0xB9803408,  # style field offset
        0x04C350: 0xB9803808,  # fill flags offset
        0x04C358: 0x78286B7A,  # strh w26, [x27, x8]
    }.items():
        require(hex(pc), int.from_bytes(thin[pc : pc + 4], "little"), word)

    def code(path):
        lines = button.output("llvm-objdump", "-d", path)
        labels = {
            line.split("<", 1)[1][:-2]: i
            for i, line in enumerate(lines)
            if line.endswith(">:")
        }

        def body(fragment):
            matches = [name for name in labels if fragment in name]
            (name,) = [n for n in matches if n.endswith(fragment)] or matches
            i = labels[name] + 1
            # The optimizer can fold identical getters to one implementation.
            if lines[i].split()[2] == "b":
                i = labels[lines[i].split("<")[1][:-1]] + 1
            result = []
            while i < len(lines) and lines[i].strip():
                result.append(" ".join(lines[i].split()[2:]).split(";")[0].strip())
                i += 1
            return result

        return body

    body = code(image)
    for name, offset in [
        ("16RoundedRectangleV5styleAA0C11CornerStyleOvg", ", #0x10"),
        ("22UnevenRoundedRectangleV5styleAA0D11CornerStyleOvg", ", #0x20"),
        ("7CapsuleV5styleAA18RoundedCornerStyleOvg", ""),
    ]:
        require(name, body(name)[0], f"ldrb w9, [x20{offset}]")
    require(
        "stroke result",
        body("11StrokeStyleV9lineWidth0E3Cap")[:5],
        [
            "str d0, [x8]",
            "stp w0, w1, [x8, #0x8]",
            "str d1, [x8, #0x10]",
            "str x2, [x8, #0x18]",
            "str d2, [x8, #0x20]",
        ],
    )
    for name, offsets in [
        ("_StrokedShapeV4base5style", [36]),
        ("_TrimmedShapeV4base4from", [36, 40]),
        ("_ShapeViewV9fillStyleAA04FillF0Vvg", [56]),
        (
            "_ShapeViewV05_makeD04view6inputsAA01_D7OutputsVAA11_GraphValueVyACyxq_GG_AA01_D6InputsVtFZ",
            [52, 56],
        ),
    ]:
        loads = [line for line in body(name) if line.startswith("ldrsw ")]
        for offset in offsets:
            require(name, any(line.endswith(f"#0x{offset:x}]") for line in loads), True)
    for suffix in ("7regular", "9ultraThin"):
        require(
            suffix,
            any(
                line.endswith("[x8]") for line in body("8MaterialV" + suffix + "ACvgZ")
            ),
            True,
        )

    for module, expected in [(a.layout, 8), (a.work, 4)]:
        obj = a.work / f"stride{expected}.o"
        run(
            *flags,
            "-module-name",
            "SizeCheck",
            "-I",
            module,
            "-emit-object",
            Path(__file__).with_name("Stride.swift"),
            "-o",
            obj,
        )
        # The first symbol aliases ltmp0 in Mach-O disassembly.
        code_lines = button.output("llvm-objdump", "-d", obj)
        ops = [
            " ".join(line.split()[2:]).split(";")[0].strip()
            for line in code_lines
            if line.startswith(" ")
            and line.strip()
            and line.split()[0].endswith(":")
            and len(line.split()) >= 3
        ]
        require("size and stride", ops, [f"mov w0, #0x{expected}", "ret"] * 2)
