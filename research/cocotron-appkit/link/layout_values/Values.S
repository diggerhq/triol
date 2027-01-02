// SPDX-License-Identifier: Apache-2.0
// SwiftUI leaf functions for Darwin arm64. No stack, runtime or Swift context.
.macro entry name
    .globl \name
    .p2align 2
\name:
.endm

// Edge case tags in declaration order. Edge.Set stores an Int8 bit mask.
.set top, 1
.set leading, 2
.set bottom, 4
.set trailing, 8

.macro mask name, bits
    entry \name
    mov w0, #\bits
    ret
.endm
mask _$s7SwiftUI4EdgeO3SetV3topAEvgZ, top
mask _$s7SwiftUI4EdgeO3SetV7leadingAEvgZ, leading
mask _$s7SwiftUI4EdgeO3SetV6bottomAEvgZ, bottom
mask _$s7SwiftUI4EdgeO3SetV8trailingAEvgZ, trailing
mask _$s7SwiftUI4EdgeO3SetV10horizontalAEvgZ, (leading|trailing)
mask _$s7SwiftUI4EdgeO3SetV8verticalAEvgZ, (top|bottom)
mask _$s7SwiftUI4EdgeO3SetV3allAEvgZ, (top|leading|bottom|trailing)

entry _$s7SwiftUI4EdgeO3SetV8rawValueAEs4Int8V_tcfC
    sxtb w0, w0
    ret
entry _$s7SwiftUI4EdgeO3SetVyAeCcfC
    mov w8, #1
    lsl w0, w8, w0
    ret

// Opaque, image-local guide identities. All getters share the same six keys.
.p2align 3
Lleading:  .quad 0
Lhcenter:  .quad 0
Ltrailing: .quad 0
Ltop:      .quad 0
Lvcenter:  .quad 0
Lbottom:   .quad 0

entry _$s7SwiftUI19HorizontalAlignmentV7leadingACvgZ
    adr x0, Lleading
    ret
entry _$s7SwiftUI19HorizontalAlignmentV6centerACvgZ
    adr x0, Lhcenter
    ret
entry _$s7SwiftUI17VerticalAlignmentV6centerACvgZ
    adr x0, Lvcenter
    ret

.macro alignment name, horizontal, vertical
    entry \name
    adr x0, \horizontal
    adr x1, \vertical
    ret
.endm
alignment _$s7SwiftUI9AlignmentV10topLeadingACvgZ, Lleading, Ltop
alignment _$s7SwiftUI9AlignmentV3topACvgZ, Lhcenter, Ltop
alignment _$s7SwiftUI9AlignmentV11topTrailingACvgZ, Ltrailing, Ltop
alignment _$s7SwiftUI9AlignmentV7leadingACvgZ, Lleading, Lvcenter
alignment _$s7SwiftUI9AlignmentV6centerACvgZ, Lhcenter, Lvcenter
alignment _$s7SwiftUI9AlignmentV8trailingACvgZ, Ltrailing, Lvcenter
alignment _$s7SwiftUI9AlignmentV13bottomLeadingACvgZ, Lleading, Lbottom
alignment _$s7SwiftUI9AlignmentV6bottomACvgZ, Lhcenter, Lbottom
alignment _$s7SwiftUI9AlignmentV14bottomTrailingACvgZ, Ltrailing, Lbottom

entry _$s7SwiftUI9UnitPointV10topLeadingACvgZ
    fmov d0, xzr
    fmov d1, xzr
    ret
entry _$s7SwiftUI9UnitPointV6centerACvgZ
    fmov d0, #0.5
    fmov d1, #0.5
    ret
entry _$s7SwiftUI9UnitPointV14bottomTrailingACvgZ
    fmov d0, #1.0
    fmov d1, #1.0
    ret
