// SPDX-License-Identifier: Apache-2.0
// UAX #14 line breaking: class lookup and the pair rules LB2-LB31.
// Original code written from the rule text of UAX #14 (Unicode 15.0 rule
// numbering). The class table is a hand-written subset; see README.md.
#include "typesetting.h"

typedef struct { uint32_t lo, hi; uint8_t cls; } Span;

#define C(x) TS_LB_##x
// Sorted, non-overlapping. Anything not listed resolves to AL (LB1, XX).
static const Span spans[] = {
    {0x00, 0x08, C(CM)}, {0x09, 0x09, C(BA)}, {0x0A, 0x0A, C(LF)},
    {0x0B, 0x0C, C(BK)}, {0x0D, 0x0D, C(CR)}, {0x0E, 0x1F, C(CM)},
    {0x20, 0x20, C(SP)}, {0x21, 0x21, C(EX)}, {0x22, 0x22, C(QU)},
    {0x24, 0x24, C(PR)}, {0x25, 0x25, C(PO)}, {0x27, 0x27, C(QU)},
    {0x28, 0x28, C(OP)}, {0x29, 0x29, C(CP)}, {0x2B, 0x2B, C(PR)},
    {0x2C, 0x2C, C(IS)}, {0x2D, 0x2D, C(HY)}, {0x2E, 0x2E, C(IS)},
    {0x2F, 0x2F, C(SY)}, {0x30, 0x39, C(NU)}, {0x3A, 0x3B, C(IS)},
    {0x3F, 0x3F, C(EX)}, {0x5B, 0x5B, C(OP)}, {0x5C, 0x5C, C(PR)},
    {0x5D, 0x5D, C(CP)}, {0x7B, 0x7B, C(OP)}, {0x7C, 0x7C, C(BA)},
    {0x7D, 0x7D, C(CL)}, {0x7F, 0x84, C(CM)}, {0x85, 0x85, C(NL)},
    {0x86, 0x9F, C(CM)}, {0xA0, 0xA0, C(GL)}, {0xA1, 0xA1, C(OP)},
    {0xA2, 0xA2, C(PO)}, {0xA3, 0xA5, C(PR)}, {0xAB, 0xAB, C(QU)},
    {0xAD, 0xAD, C(BA)}, {0xB0, 0xB0, C(PO)}, {0xB1, 0xB1, C(PR)},
    {0xB4, 0xB4, C(BB)}, {0xBB, 0xBB, C(QU)}, {0xBF, 0xBF, C(OP)},
    {0x0300, 0x034E, C(CM)}, {0x034F, 0x034F, C(GL)}, {0x0350, 0x036F, C(CM)},
    {0x0591, 0x05BD, C(CM)}, {0x05BE, 0x05BE, C(BA)},
    {0x05D0, 0x05EA, C(HL)},
    // Thai (SA): marks resolve to CM, everything else to AL (LB1).
    {0x0E31, 0x0E31, C(CM)}, {0x0E34, 0x0E3A, C(CM)}, {0x0E47, 0x0E4E, C(CM)},
    {0x1100, 0x115F, C(JL)}, {0x1160, 0x11A7, C(JV)}, {0x11A8, 0x11FF, C(JT)},
    {0x2000, 0x2006, C(BA)}, {0x2007, 0x2007, C(GL)}, {0x2008, 0x200A, C(BA)},
    {0x200B, 0x200B, C(ZW)}, {0x200C, 0x200C, C(CM)}, {0x200D, 0x200D, C(ZWJ)},
    {0x2010, 0x2010, C(BA)}, {0x2011, 0x2011, C(GL)}, {0x2012, 0x2013, C(BA)},
    {0x2014, 0x2014, C(B2)}, {0x2018, 0x2019, C(QU)}, {0x201A, 0x201A, C(OP)},
    {0x201C, 0x201D, C(QU)}, {0x201E, 0x201E, C(OP)}, {0x2024, 0x2026, C(IN)},
    {0x2027, 0x2027, C(BA)}, {0x2028, 0x2029, C(BK)}, {0x202F, 0x202F, C(GL)},
    {0x2030, 0x2037, C(PO)}, {0x2039, 0x203A, C(QU)}, {0x203C, 0x203D, C(NS)},
    {0x2044, 0x2044, C(IS)}, {0x2047, 0x2049, C(NS)}, {0x2060, 0x2060, C(WJ)},
    {0x20A0, 0x20CF, C(PR)},
    {0x261D, 0x261D, C(EB)}, {0x26F9, 0x26F9, C(EB)}, {0x270A, 0x270D, C(EB)},
    {0x2E80, 0x2FFF, C(ID)},
    {0x3000, 0x3000, C(BA)}, {0x3001, 0x3002, C(CL)}, {0x3003, 0x3004, C(ID)},
    {0x3005, 0x3005, C(NS)}, {0x3006, 0x3007, C(ID)},
    {0x3008, 0x3008, C(OP)}, {0x3009, 0x3009, C(CL)}, {0x300A, 0x300A, C(OP)},
    {0x300B, 0x300B, C(CL)}, {0x300C, 0x300C, C(OP)}, {0x300D, 0x300D, C(CL)},
    {0x300E, 0x300E, C(OP)}, {0x300F, 0x300F, C(CL)}, {0x3010, 0x3010, C(OP)},
    {0x3011, 0x3011, C(CL)}, {0x3012, 0x3040, C(ID)},
    // Small kana are CJ, resolved to NS (LB1).
    {0x3041, 0x3041, C(NS)}, {0x3042, 0x3042, C(ID)}, {0x3043, 0x3043, C(NS)},
    {0x3044, 0x3044, C(ID)}, {0x3045, 0x3045, C(NS)}, {0x3046, 0x3046, C(ID)},
    {0x3047, 0x3047, C(NS)}, {0x3048, 0x3048, C(ID)}, {0x3049, 0x3049, C(NS)},
    {0x304A, 0x3062, C(ID)}, {0x3063, 0x3063, C(NS)}, {0x3064, 0x3082, C(ID)},
    {0x3083, 0x3083, C(NS)}, {0x3084, 0x3084, C(ID)}, {0x3085, 0x3085, C(NS)},
    {0x3086, 0x3086, C(ID)}, {0x3087, 0x3087, C(NS)}, {0x3088, 0x308D, C(ID)},
    {0x308E, 0x308E, C(NS)}, {0x308F, 0x3094, C(ID)}, {0x3095, 0x3096, C(NS)},
    {0x3099, 0x309A, C(CM)}, {0x309B, 0x309E, C(NS)}, {0x309F, 0x309F, C(ID)},
    {0x30A0, 0x30A0, C(NS)},
    {0x30A1, 0x30A1, C(NS)}, {0x30A2, 0x30A2, C(ID)}, {0x30A3, 0x30A3, C(NS)},
    {0x30A4, 0x30A4, C(ID)}, {0x30A5, 0x30A5, C(NS)}, {0x30A6, 0x30A6, C(ID)},
    {0x30A7, 0x30A7, C(NS)}, {0x30A8, 0x30A8, C(ID)}, {0x30A9, 0x30A9, C(NS)},
    {0x30AA, 0x30C2, C(ID)}, {0x30C3, 0x30C3, C(NS)}, {0x30C4, 0x30E2, C(ID)},
    {0x30E3, 0x30E3, C(NS)}, {0x30E4, 0x30E4, C(ID)}, {0x30E5, 0x30E5, C(NS)},
    {0x30E6, 0x30E6, C(ID)}, {0x30E7, 0x30E7, C(NS)}, {0x30E8, 0x30ED, C(ID)},
    {0x30EE, 0x30EE, C(NS)}, {0x30EF, 0x30F4, C(ID)}, {0x30F5, 0x30F6, C(NS)},
    {0x30F7, 0x30FA, C(ID)}, {0x30FB, 0x30FC, C(NS)}, {0x30FD, 0x30FE, C(NS)},
    {0x30FF, 0x30FF, C(ID)},
    {0x3400, 0x4DBF, C(ID)}, {0x4E00, 0x9FFF, C(ID)},
    {0xF900, 0xFAFF, C(ID)}, {0xFE00, 0xFE0F, C(CM)}, {0xFEFF, 0xFEFF, C(WJ)},
    {0xFF01, 0xFF01, C(EX)}, {0xFF08, 0xFF08, C(OP)}, {0xFF09, 0xFF09, C(CP)},
    {0xFF0C, 0xFF0C, C(CL)}, {0xFF0E, 0xFF0E, C(CL)}, {0xFF10, 0xFF19, C(ID)},
    {0xFF1A, 0xFF1B, C(NS)}, {0xFF1F, 0xFF1F, C(EX)}, {0xFF21, 0xFF3A, C(ID)},
    {0xFF41, 0xFF5A, C(ID)}, {0xFFFC, 0xFFFC, C(CB)},
    {0x1F000, 0x1F1E5, C(ID)}, {0x1F1E6, 0x1F1FF, C(RI)},
    {0x1F200, 0x1F384, C(ID)}, {0x1F385, 0x1F385, C(EB)},
    {0x1F386, 0x1F3C1, C(ID)}, {0x1F3C2, 0x1F3C4, C(EB)},
    {0x1F3C5, 0x1F3C6, C(ID)}, {0x1F3C7, 0x1F3C7, C(EB)},
    {0x1F3C8, 0x1F3C9, C(ID)}, {0x1F3CA, 0x1F3CC, C(EB)},
    {0x1F3CD, 0x1F3FA, C(ID)}, {0x1F3FB, 0x1F3FF, C(EM)},
    {0x1F400, 0x1F465, C(ID)}, {0x1F466, 0x1F478, C(EB)},
    {0x1F479, 0x1F64F, C(ID)}, {0x1F680, 0x1F6FF, C(ID)},
    {0x1F900, 0x1F917, C(ID)}, {0x1F918, 0x1F91F, C(EB)},
    {0x1F920, 0x1FAFF, C(ID)},
    {0x20000, 0x3FFFD, C(ID)}, {0xE0001, 0xE01EF, C(CM)},
};
#undef C

TsBreakClass ts_break_class(uint32_t c) {
    if (c >= 0xAC00 && c <= 0xD7A3)  // Hangul syllables: LV or LVT
        return (c - 0xAC00) % 28 == 0 ? TS_LB_H2 : TS_LB_H3;
    size_t lo = 0, hi = sizeof spans / sizeof spans[0];
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (c < spans[mid].lo) hi = mid;
        else if (c > spans[mid].hi) lo = mid + 1;
        else return (TsBreakClass)spans[mid].cls;
    }
    return TS_LB_AL;
}

// East Asian Width F/W/H for the LB30 exception (opening/closing brackets).
static bool wide(uint32_t c) {
    return (c >= 0x2E80 && c <= 0x303F) || (c >= 0xFE30 && c <= 0xFE4F) ||
           (c >= 0xFF00 && c <= 0xFF60) || (c >= 0xFFE0 && c <= 0xFFE6);
}

#define IS(x, ...) in_set(x, (const int[]){__VA_ARGS__, -1})
static bool in_set(int x, const int *set) {
    for (; *set >= 0; set++)
        if (*set == x) return true;
    return false;
}
#define L(x) TS_LB_##x

// Rules after LB10 for a cluster boundary between effective classes a and b.
// nsp: class of the last non-SP cluster at or before a; pp: class of the
// cluster before a; ri: RI clusters ending at a; ac/bc: base scalars.
static TsBreak pair(int a, int b, int nsp, int pp, uint32_t ri, uint32_t ac, uint32_t bc) {
    if (a == L(WJ) || b == L(WJ)) return TS_BREAK_NO;                  // LB11
    if (a == L(GL)) return TS_BREAK_NO;                                 // LB12
    if (b == L(GL) && !IS(a, L(SP), L(BA), L(HY))) return TS_BREAK_NO;  // LB12a
    if (IS(b, L(CL), L(CP), L(EX), L(IS), L(SY))) return TS_BREAK_NO;   // LB13
    if (nsp == L(OP)) return TS_BREAK_NO;                               // LB14
    if (nsp == L(QU) && b == L(OP)) return TS_BREAK_NO;                 // LB15
    if (IS(nsp, L(CL), L(CP)) && b == L(NS)) return TS_BREAK_NO;        // LB16
    if (nsp == L(B2) && b == L(B2)) return TS_BREAK_NO;                 // LB17
    if (a == L(SP)) return TS_BREAK_ALLOWED;                            // LB18
    if (a == L(QU) || b == L(QU)) return TS_BREAK_NO;                   // LB19
    if (a == L(CB) || b == L(CB)) return TS_BREAK_ALLOWED;              // LB20
    if (IS(b, L(BA), L(HY), L(NS)) || a == L(BB)) return TS_BREAK_NO;   // LB21
    if (IS(a, L(HY), L(BA)) && pp == L(HL)) return TS_BREAK_NO;         // LB21a
    if (a == L(SY) && b == L(HL)) return TS_BREAK_NO;                   // LB21b
    if (b == L(IN)) return TS_BREAK_NO;                                 // LB22
    if ((IS(a, L(AL), L(HL)) && b == L(NU)) ||
        (a == L(NU) && IS(b, L(AL), L(HL)))) return TS_BREAK_NO;        // LB23
    if ((a == L(PR) && IS(b, L(ID), L(EB), L(EM))) ||
        (IS(a, L(ID), L(EB), L(EM)) && b == L(PO))) return TS_BREAK_NO; // LB23a
    if ((IS(a, L(PR), L(PO)) && IS(b, L(AL), L(HL))) ||
        (IS(a, L(AL), L(HL)) && IS(b, L(PR), L(PO)))) return TS_BREAK_NO; // LB24
    if ((IS(a, L(CL), L(CP), L(NU)) && IS(b, L(PO), L(PR))) ||
        (IS(a, L(PO), L(PR)) && IS(b, L(OP), L(NU))) ||
        (IS(a, L(HY), L(IS), L(NU), L(SY)) && b == L(NU))) return TS_BREAK_NO; // LB25
    if ((a == L(JL) && IS(b, L(JL), L(JV), L(H2), L(H3))) ||
        (IS(a, L(JV), L(H2)) && IS(b, L(JV), L(JT))) ||
        (IS(a, L(JT), L(H3)) && b == L(JT))) return TS_BREAK_NO;        // LB26
    if ((IS(a, L(JL), L(JV), L(JT), L(H2), L(H3)) && b == L(PO)) ||
        (a == L(PR) && IS(b, L(JL), L(JV), L(JT), L(H2), L(H3)))) return TS_BREAK_NO; // LB27
    if (IS(a, L(AL), L(HL)) && IS(b, L(AL), L(HL))) return TS_BREAK_NO; // LB28
    if (a == L(IS) && IS(b, L(AL), L(HL))) return TS_BREAK_NO;          // LB29
    if ((IS(a, L(AL), L(HL), L(NU)) && b == L(OP) && !wide(bc)) ||
        (a == L(CP) && !wide(ac) && IS(b, L(AL), L(HL), L(NU)))) return TS_BREAK_NO; // LB30
    if (a == L(RI) && b == L(RI) && ri % 2 == 1) return TS_BREAK_NO;    // LB30a
    if (a == L(EB) && b == L(EM)) return TS_BREAK_NO;                   // LB30b
    return TS_BREAK_ALLOWED;                                            // LB31
}

void ts_breaks(const char16_t *t, uint32_t n, TsBreak *out) {
    int a = -1, a_raw = -1, nsp = -1, pp = -1;
    uint32_t ri = 0, ac = 0;
    for (uint32_t i = 0; i < n;) {
        uint32_t at = i, c = t[i++];
        if (c >= 0xD800 && c <= 0xDBFF && i < n && t[i] >= 0xDC00 && t[i] <= 0xDFFF) {
            c = 0x10000 + ((c - 0xD800) << 10) + (t[i] - 0xDC00);
            out[i++] = TS_BREAK_NO;
        } else if (c >= 0xD800 && c <= 0xDFFF) {
            c = 0xFFFD;  // unpaired surrogate: SG resolves to AL
        }
        int b = (int)ts_break_class(c);
        TsBreak act;
        bool attach = false;
        if (at == 0) {
            act = TS_BREAK_NO;                                              // LB2
            if (IS(b, L(CM), L(ZWJ))) b = L(AL);                            // LB10
        } else if (a == L(BK)) act = TS_BREAK_MANDATORY;                    // LB4
        else if (a == L(CR) && b == L(LF)) act = TS_BREAK_NO;               // LB5
        else if (IS(a, L(CR), L(LF), L(NL))) act = TS_BREAK_MANDATORY;      // LB5
        else if (IS(b, L(BK), L(CR), L(LF), L(NL))) act = TS_BREAK_NO;      // LB6
        else if (IS(b, L(SP), L(ZW))) act = TS_BREAK_NO;                    // LB7
        else if (nsp == L(ZW)) act = TS_BREAK_ALLOWED;                      // LB8
        else if (a_raw == L(ZWJ)) act = TS_BREAK_NO;                        // LB8a
        else if (IS(b, L(CM), L(ZWJ)) &&
                 !IS(a, L(BK), L(CR), L(LF), L(NL), L(SP), L(ZW))) {
            act = TS_BREAK_NO;                                              // LB9
            attach = true;
        } else {
            if (IS(b, L(CM), L(ZWJ))) b = L(AL);                            // LB10
            act = pair(a, b, nsp, pp, ri, ac, c);
        }
        // LB6/LB7 leave a CM or ZWJ after BK..ZW unattached: it becomes AL.
        if (!attach && IS(b, L(CM), L(ZWJ))) {
            if (IS(a, L(BK), L(CR), L(LF), L(NL), L(SP), L(ZW))) b = L(AL);
            else attach = true;
        }
        out[at] = act;
        a_raw = (int)ts_break_class(c);
        if (attach) continue;
        pp = a;
        a = b;
        ac = c;
        if (b != L(SP)) nsp = b;
        ri = b == L(RI) ? ri + 1 : 0;
    }
}
