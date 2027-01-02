// SPDX-License-Identifier: Apache-2.0
// Freestanding caller. No Apple headers or Swift runtime.
typedef unsigned long Key;
typedef struct { Key horizontal, vertical; } Alignment;
typedef struct { double x, y; } Point;
typedef signed char Mask;
#define ABI(s) __asm__("_$s7SwiftUI" s) __attribute__((swiftcall))
#define EDGE(n, s) extern Mask n(void) ABI("4EdgeO3SetV" s "AEvgZ")
EDGE(top, "3top");
EDGE(leading, "7leading");
EDGE(bottom, "6bottom");
EDGE(trailing, "8trailing");
EDGE(horizontal, "10horizontal");
EDGE(vertical, "8vertical");
EDGE(all, "3all");
extern Mask raw(Mask) ABI("4EdgeO3SetV8rawValueAEs4Int8V_tcfC");
extern Mask singleton(unsigned char) ABI("4EdgeO3SetVyAeCcfC");

extern Key leftKey(void) ABI("19HorizontalAlignmentV7leadingACvgZ");
extern Key midX(void) ABI("19HorizontalAlignmentV6centerACvgZ");
extern Key midY(void) ABI("17VerticalAlignmentV6centerACvgZ");
#define ALIGN(n, s) extern Alignment n(void) ABI("9AlignmentV" s "ACvgZ")
ALIGN(tl, "10topLeading");
ALIGN(tc, "3top");
ALIGN(tr, "11topTrailing");
ALIGN(cl, "7leading");
ALIGN(cc, "6center");
ALIGN(cr, "8trailing");
ALIGN(bl, "13bottomLeading");
ALIGN(bc, "6bottom");
ALIGN(br, "14bottomTrailing");
extern Point startPoint(void) ABI("9UnitPointV10topLeadingACvgZ");
extern Point centerPoint(void) ABI("9UnitPointV6centerACvgZ");
extern Point endPoint(void) ABI("9UnitPointV14bottomTrailingACvgZ");

static int check(void) {
    if (top() != 1 || leading() != 2 || bottom() != 4 || trailing() != 8) return 11;
    if (horizontal() != 10 || vertical() != 5 || all() != 15) return 12;
    for (int i = 0; i < 4; ++i)
        if (singleton(i) != (1 << i)) return 13;
    for (int i = -128; i <= 127; ++i)
        if (raw(i) != i) return 14;

    Alignment grid[] = {tl(), tc(), tr(), cl(), cc(), cr(), bl(), bc(), br()};
    Key keys[] = {leftKey(), midX(), cr().horizontal, tc().vertical, midY(), bc().vertical};
    for (int i = 0; i < 6; ++i) {
        if (!keys[i]) return 21;
        for (int j = 0; j < i; ++j)
            if (keys[i] == keys[j]) return 22;
    }
    for (int i = 0; i < 9; ++i)
        if (grid[i].horizontal != keys[i % 3] || grid[i].vertical != keys[3 + i / 3])
            return 23;

    Point points[] = {startPoint(), centerPoint(), endPoint()};
    for (int i = 0; i < 3; ++i)
        if (points[i].x != i * 0.5 || points[i].y != i * 0.5) return 31;
    return 0;
}

void _start(void) {
    register long status __asm__("x0") = check();
    __asm__ volatile("mov x8, #93\nsvc #0" : : "r"(status) : "x8", "memory");
}
