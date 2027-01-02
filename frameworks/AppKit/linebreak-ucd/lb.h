// SPDX-License-Identifier: Apache-2.0
// U04-2-1: UAX #14 line breaking (Unicode 15.1.0, revision 51) over the
// UCD-generated class table in lb_table.c.
#ifndef LB_H
#define LB_H
#include <stddef.h>
#include <stdint.h>

// Line break classes after LB1 resolution (AI, SG, XX -> AL; SA -> CM for
// Mn/Mc, else AL; CJ -> NS). Order is fixed by gen/gen_table.py.
typedef enum {
    LB_BK, LB_CR, LB_LF, LB_NL, LB_SP, LB_ZW, LB_ZWJ, LB_CM, LB_WJ, LB_GL,
    LB_BA, LB_HY, LB_BB, LB_B2, LB_CB, LB_CL, LB_CP, LB_EX, LB_IS, LB_SY,
    LB_OP, LB_QU, LB_NS, LB_IN, LB_NU, LB_PR, LB_PO, LB_AL, LB_HL, LB_ID,
    LB_EB, LB_EM, LB_RI, LB_JL, LB_JV, LB_JT, LB_H2, LB_H3, LB_AK, LB_AP,
    LB_AS, LB_VI, LB_VF, LB_COUNT
} LbClass;

// Raw table byte: class in bits 0-5, aux in bits 6-7 (see gen/gen_table.py).
uint8_t lb_props(uint32_t cp);
static inline LbClass lb_class(uint32_t cp) { return (LbClass)(lb_props(cp) & 63u); }

// Action before a position. LB_MANDATORY also counts as a break opportunity.
typedef enum { LB_NO = 0, LB_ALLOWED = 1, LB_MANDATORY = 2 } LbAction;

// out[i] = action before text[i], for i in [0, n]. out[0] is LB_NO (LB2),
// out[n] is LB_MANDATORY (LB3); for n == 0 that is out[0]. n + 1 entries.
// No allocation, no global state.
void lb_breaks32(const uint32_t *text, size_t n, uint8_t *out);
// UTF-16 variant: out[i] before code unit i, i in [0, n]. A trailing
// surrogate of a valid pair gets LB_NO; an unpaired surrogate is SG (AL).
void lb_breaks16(const uint16_t *text, size_t n, uint8_t *out);
// Same, for callers with their own output type: every position is LB_NO
// unless put(ctx, i, action) is called for it (in increasing i, ending
// with i == n, LB_MANDATORY).
void lb_breaks16_cb(const uint16_t *text, size_t n,
                    void (*put)(void *ctx, size_t i, LbAction a), void *ctx);

// Negative-control hook for the conformance harness only: when built with
// -DLB_MUTANTS, rule `lb_disabled_rule` (e.g. "LB25", "LB30a") is skipped
// and code point `lb_override_cp` reads `lb_override_props` from the table.
#ifdef LB_MUTANTS
extern const char *lb_disabled_rule;
extern uint32_t lb_override_cp;
extern uint8_t lb_override_props;
#endif
#endif
