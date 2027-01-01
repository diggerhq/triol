// SPDX-License-Identifier: Apache-2.0
// Drop-in replacement for U04-2's frameworks/AppKit/typesetting/linebreak.c:
// the same ts_break_class / ts_breaks interface (typesetting.h), answered by
// the UCD table and the full 15.1 rule set in lb.c. Build it in place of
// linebreak.c with -I<typesetting> -I<linebreak-ucd>.
#include "typesetting.h"
#include "lb.h"

// U04-2's enum predates Unicode 15.1. The five Brahmic classes map as in
// UAX #14 section 8.2 Example 8 (AK, AP, AS -> AL; VI, VF -> CM), which is
// what layout.c's cluster and hanging checks need. Rules use the full class.
static const TsBreakClass map[LB_COUNT] = {
    [LB_BK] = TS_LB_BK, [LB_CR] = TS_LB_CR, [LB_LF] = TS_LB_LF, [LB_NL] = TS_LB_NL,
    [LB_SP] = TS_LB_SP, [LB_ZW] = TS_LB_ZW, [LB_ZWJ] = TS_LB_ZWJ, [LB_CM] = TS_LB_CM,
    [LB_WJ] = TS_LB_WJ, [LB_GL] = TS_LB_GL, [LB_BA] = TS_LB_BA, [LB_HY] = TS_LB_HY,
    [LB_BB] = TS_LB_BB, [LB_B2] = TS_LB_B2, [LB_CB] = TS_LB_CB, [LB_CL] = TS_LB_CL,
    [LB_CP] = TS_LB_CP, [LB_EX] = TS_LB_EX, [LB_IS] = TS_LB_IS, [LB_SY] = TS_LB_SY,
    [LB_OP] = TS_LB_OP, [LB_QU] = TS_LB_QU, [LB_NS] = TS_LB_NS, [LB_IN] = TS_LB_IN,
    [LB_NU] = TS_LB_NU, [LB_PR] = TS_LB_PR, [LB_PO] = TS_LB_PO, [LB_AL] = TS_LB_AL,
    [LB_HL] = TS_LB_HL, [LB_ID] = TS_LB_ID, [LB_EB] = TS_LB_EB, [LB_EM] = TS_LB_EM,
    [LB_RI] = TS_LB_RI, [LB_JL] = TS_LB_JL, [LB_JV] = TS_LB_JV, [LB_JT] = TS_LB_JT,
    [LB_H2] = TS_LB_H2, [LB_H3] = TS_LB_H3, [LB_AK] = TS_LB_AL, [LB_AP] = TS_LB_AL,
    [LB_AS] = TS_LB_AL, [LB_VI] = TS_LB_CM, [LB_VF] = TS_LB_CM,
};

TsBreakClass ts_break_class(uint32_t scalar) { return map[lb_class(scalar)]; }

static void put(void *ctx, size_t i, LbAction a) {
    TsBreak *out = ctx;
    out[i] = (TsBreak)a;
}

// U04-2 contract: out[i] for i in [0, length); the end-of-text break is
// implied by length, so the final put at i == length is dropped.
typedef struct { TsBreak *out; uint32_t n; } Sink;
static void put_bounded(void *ctx, size_t i, LbAction a) {
    Sink *s = ctx;
    if (i < s->n) put(s->out, i, a);
}

void ts_breaks(const char16_t *text, uint32_t length, TsBreak *out) {
    _Static_assert(TS_BREAK_NO == (int)LB_NO && TS_BREAK_ALLOWED == (int)LB_ALLOWED &&
                   TS_BREAK_MANDATORY == (int)LB_MANDATORY, "action values differ");
    _Static_assert(sizeof(char16_t) == sizeof(uint16_t), "char16_t is not 16-bit");
    for (uint32_t i = 0; i < length; i++) out[i] = TS_BREAK_NO;
    Sink s = {out, length};
    lb_breaks16_cb((const uint16_t *)text, length, put_bounded, &s);
}
