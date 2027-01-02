// SPDX-License-Identifier: Apache-2.0
// UAX #14 (Unicode 15.1.0, revision 51) rules LB2-LB31, with LB13 and LB25
// tailored as in UAX #14 section 8.2 Example 7, which LineBreakTest.txt
// 15.1.0 states it uses. Original C11, written from the rule text.
//
// The text is read as a stream of clusters: a base character plus any
// CM/ZWJ it absorbs (LB9), or a lone CM/ZWJ taking class AL (LB10). Each
// boundary between cluster A and the next cluster B is decided by the rules
// in order; positions inside a cluster are never breaks. Context rules keep
// O(1) state about the clusters before A; three rules look one cluster past B.
#include "lb.h"
#include <stdbool.h>
#include <string.h>

#ifdef LB_MUTANTS
const char *lb_disabled_rule = "";
uint32_t lb_override_cp = 0xFFFFFFFFu;
uint8_t lb_override_props;
#define ON(r) (strcmp(lb_disabled_rule, r) != 0)
static uint8_t props(uint32_t c) { return c == lb_override_cp ? lb_override_props : lb_props(c); }
#else
#define ON(r) 1
#define props lb_props
#endif

#define BIT(c) (1ull << (c))
#define IN(c, set) ((BIT(c) & (set)) != 0)
#define HARD (BIT(LB_BK) | BIT(LB_CR) | BIT(LB_LF) | BIT(LB_NL))
#define ALHL (BIT(LB_AL) | BIT(LB_HL))

typedef struct {
    const uint16_t *u16;
    const uint32_t *u32;
    size_t n;
} Reader;

// Scalar at unit i and its length in units.
static uint32_t decode(const Reader *r, size_t i, size_t *len) {
    *len = 1;
    if (r->u32) return r->u32[i];
    uint32_t c = r->u16[i];
    if (c >= 0xD800 && c <= 0xDBFF && i + 1 < r->n && r->u16[i + 1] >= 0xDC00 &&
        r->u16[i + 1] <= 0xDFFF) {
        *len = 2;
        return 0x10000 + ((c - 0xD800) << 10) + (r->u16[i + 1] - 0xDC00u);
    }
    return c;  // unpaired surrogates are SG in the table, resolved to AL
}

typedef struct {
    size_t start, end;  // units [start, end)
    int cls;            // effective class (LB9/LB10 applied); -1 = eot
    uint8_t aux;        // aux bits of the base character
    bool dotted;        // base is U+25CC DOTTED CIRCLE (LB28a)
    bool ends_zwj;      // last character is ZWJ (LB8a)
} Cluster;

static Cluster cluster_at(const Reader *r, size_t i) {
    Cluster k = {i, i, -1, 0, false, false};
    if (i >= r->n) return k;
    size_t len;
    uint32_t c = decode(r, i, &len);
    uint8_t p = props(c);
    int cls = p & 63;
    k.aux = (uint8_t)(p >> 6);
    k.dotted = c == 0x25CC;
    k.ends_zwj = cls == LB_ZWJ;
    i += len;
    if (cls == LB_CM || cls == LB_ZWJ) cls = LB_AL;  // LB10 (absorbs below per LB9)
    else if (IN(cls, HARD | BIT(LB_SP) | BIT(LB_ZW))) {
        k.cls = cls;
        k.end = i;
        return k;
    }
    while (i < r->n) {  // LB9: X (CM | ZWJ)* is X
        int m = props(decode(r, i, &len)) & 63;
        if (m != LB_CM && m != LB_ZWJ) break;
        k.ends_zwj = m == LB_ZWJ;
        i += len;
    }
    k.cls = cls;
    k.end = i;
    return k;
}

// Context about clusters before and including A.
typedef struct {
    int pp;            // class of the cluster before A (-1 = sot)
    bool pp_aks;       // cluster before A is AK, dotted circle or AS
    bool zw_sp;        // ZW SP*  ends at A
    bool op_sp;        // OP SP*  ends at A
    bool pi_sp;        // (sot|BK|CR|LF|NL|OP|QU|GL|SP|ZW) [Pi&QU] SP* ends at A
    bool clcp_sp;      // (CL|CP) SP* ends at A
    bool b2_sp;        // B2 SP*  ends at A
    bool num;          // NU (NU|SY|IS)* ends at A
    bool num_before;   // NU (NU|SY|IS)* ends at the cluster before A
    uint32_t ri;       // RI clusters ending at A
} Ctx;

static bool aks(const Cluster *k) {
    return k->cls == LB_AK || k->cls == LB_AS || k->dotted;
}

static LbAction decide(const Cluster *a, const Cluster *b, const Cluster *c, const Ctx *x) {
    int A = a->cls, B = b->cls, C = c->cls;
    if (ON("LB4") && A == LB_BK) return LB_MANDATORY;
    if (ON("LB5") && A == LB_CR && B == LB_LF) return LB_NO;
    if (ON("LB5") && IN(A, BIT(LB_CR) | BIT(LB_LF) | BIT(LB_NL))) return LB_MANDATORY;
    if (ON("LB6") && IN(B, HARD)) return LB_NO;
    if (ON("LB7") && IN(B, BIT(LB_SP) | BIT(LB_ZW))) return LB_NO;
    if (ON("LB8") && x->zw_sp) return LB_ALLOWED;
    if (ON("LB8a") && a->ends_zwj) return LB_NO;
    if (ON("LB11") && (A == LB_WJ || B == LB_WJ)) return LB_NO;
    if (ON("LB12") && A == LB_GL) return LB_NO;
    if (ON("LB12a") && B == LB_GL && !IN(A, BIT(LB_SP) | BIT(LB_BA) | BIT(LB_HY))) return LB_NO;
    // LB13, tailored (Example 7): [^NU] x (CL | CP | IS | SY); x EX.
    if (ON("LB13") && (B == LB_EX ||
        (A != LB_NU && IN(B, BIT(LB_CL) | BIT(LB_CP) | BIT(LB_IS) | BIT(LB_SY))))) return LB_NO;
    if (ON("LB14") && x->op_sp) return LB_NO;
    if (ON("LB15a") && x->pi_sp) return LB_NO;
    if (ON("LB15b") && B == LB_QU && b->aux == 2 &&
        (C < 0 || IN(C, BIT(LB_SP) | BIT(LB_GL) | BIT(LB_WJ) | BIT(LB_CL) | BIT(LB_QU) |
                        BIT(LB_CP) | BIT(LB_EX) | BIT(LB_IS) | BIT(LB_SY) | HARD | BIT(LB_ZW))))
        return LB_NO;
    if (ON("LB16") && x->clcp_sp && B == LB_NS) return LB_NO;
    if (ON("LB17") && x->b2_sp && B == LB_B2) return LB_NO;
    if (ON("LB18") && A == LB_SP) return LB_ALLOWED;
    if (ON("LB19") && (A == LB_QU || B == LB_QU)) return LB_NO;
    if (ON("LB20") && (A == LB_CB || B == LB_CB)) return LB_ALLOWED;
    if (ON("LB21") && (IN(B, BIT(LB_BA) | BIT(LB_HY) | BIT(LB_NS)) || A == LB_BB)) return LB_NO;
    if (ON("LB21a") && IN(A, BIT(LB_HY) | BIT(LB_BA)) && x->pp == LB_HL) return LB_NO;
    if (ON("LB21b") && A == LB_SY && B == LB_HL) return LB_NO;
    if (ON("LB22") && B == LB_IN) return LB_NO;
    if (ON("LB23") && ((IN(A, ALHL) && B == LB_NU) || (A == LB_NU && IN(B, ALHL)))) return LB_NO;
    if (ON("LB23a") && ((A == LB_PR && IN(B, BIT(LB_ID) | BIT(LB_EB) | BIT(LB_EM))) ||
                        (IN(A, BIT(LB_ID) | BIT(LB_EB) | BIT(LB_EM)) && B == LB_PO))) return LB_NO;
    if (ON("LB24") && ((IN(A, BIT(LB_PR) | BIT(LB_PO)) && IN(B, ALHL)) ||
                       (IN(A, ALHL) && IN(B, BIT(LB_PR) | BIT(LB_PO))))) return LB_NO;
    if (ON("LB25")) {  // Example 7 regex-number form
        uint64_t nsi = BIT(LB_NU) | BIT(LB_SY) | BIT(LB_IS);
        uint64_t ophy = BIT(LB_OP) | BIT(LB_HY), prpo = BIT(LB_PR) | BIT(LB_PO);
        if (IN(A, prpo) && (B == LB_NU || (IN(B, ophy) && C == LB_NU))) return LB_NO;
        if (IN(A, ophy) && B == LB_NU) return LB_NO;
        if (x->num && IN(B, nsi | BIT(LB_CL) | BIT(LB_CP))) return LB_NO;
        if ((x->num || (IN(A, BIT(LB_CL) | BIT(LB_CP)) && x->num_before)) && IN(B, prpo))
            return LB_NO;
    }
    if (ON("LB26")) {
        if (A == LB_JL && IN(B, BIT(LB_JL) | BIT(LB_JV) | BIT(LB_H2) | BIT(LB_H3))) return LB_NO;
        if (IN(A, BIT(LB_JV) | BIT(LB_H2)) && IN(B, BIT(LB_JV) | BIT(LB_JT))) return LB_NO;
        if (IN(A, BIT(LB_JT) | BIT(LB_H3)) && B == LB_JT) return LB_NO;
    }
    if (ON("LB27")) {
        uint64_t k = BIT(LB_JL) | BIT(LB_JV) | BIT(LB_JT) | BIT(LB_H2) | BIT(LB_H3);
        if ((IN(A, k) && B == LB_PO) || (A == LB_PR && IN(B, k))) return LB_NO;
    }
    if (ON("LB28") && IN(A, ALHL) && IN(B, ALHL)) return LB_NO;
    if (ON("LB28a")) {
        bool ak_b = B == LB_AK || b->dotted;
        if (A == LB_AP && (ak_b || B == LB_AS)) return LB_NO;
        if (aks(a) && IN(B, BIT(LB_VF) | BIT(LB_VI))) return LB_NO;
        if (A == LB_VI && x->pp_aks && ak_b) return LB_NO;
        if (aks(a) && aks(b) && C == LB_VF) return LB_NO;
    }
    if (ON("LB29") && A == LB_IS && IN(B, ALHL)) return LB_NO;
    if (ON("LB30") && ((IN(A, ALHL | BIT(LB_NU)) && B == LB_OP && b->aux == 0) ||
                       (A == LB_CP && a->aux == 0 && IN(B, ALHL | BIT(LB_NU))))) return LB_NO;
    if (ON("LB30a") && A == LB_RI && B == LB_RI && x->ri % 2 == 1) return LB_NO;
    if (ON("LB30b") && B == LB_EM && (A == LB_EB || (a->aux == 1 && !IN(A, BIT(LB_OP) |
                                       BIT(LB_CP) | BIT(LB_QU))))) return LB_NO;
    return LB_ALLOWED;  // LB31
}

// Fold cluster k (the new A) into the context; prev is the old A (cls -1 at sot).
static void advance(Ctx *x, const Cluster *prev, const Cluster *k) {
    int K = k->cls, P = prev->cls;
    bool sp = K == LB_SP;
    x->zw_sp = K == LB_ZW || (sp && x->zw_sp);
    x->op_sp = K == LB_OP || (sp && x->op_sp);
    bool pi = K == LB_QU && k->aux == 1 &&
              (P < 0 || IN(P, HARD | BIT(LB_OP) | BIT(LB_QU) | BIT(LB_GL) | BIT(LB_SP) | BIT(LB_ZW)));
    x->pi_sp = pi || (sp && x->pi_sp);
    x->clcp_sp = IN(K, BIT(LB_CL) | BIT(LB_CP)) || (sp && x->clcp_sp);
    x->b2_sp = K == LB_B2 || (sp && x->b2_sp);
    x->num_before = x->num;
    x->num = K == LB_NU || (IN(K, BIT(LB_SY) | BIT(LB_IS)) && x->num);
    x->ri = K == LB_RI ? x->ri + 1 : 0;
    x->pp = P;
    x->pp_aks = P >= 0 && aks(prev);
}

// Every position starts as LB_NO (LB2, LB9 inside clusters, trailing
// surrogates); put() is called only for the other positions, in order.
typedef void (*Put)(void *ctx, size_t i, LbAction a);

static void run(const Reader *r, Put put, void *ctx) {
    size_t n = r->n;
    if (n > 0) {
        Ctx x = {.pp = -1};
        Cluster none = {0, 0, -1, 0, false, false};
        Cluster a = cluster_at(r, 0);
        advance(&x, &none, &a);
        Cluster b = cluster_at(r, a.end);
        while (b.cls >= 0) {
            Cluster c = cluster_at(r, b.end);
            LbAction act = decide(&a, &b, &c, &x);
            if (act != LB_NO) put(ctx, b.start, act);
            advance(&x, &a, &b);
            a = b;
            b = c;
        }
    }
    put(ctx, n, LB_MANDATORY);  // LB3
}

static void put_byte(void *ctx, size_t i, LbAction a) { ((uint8_t *)ctx)[i] = (uint8_t)a; }

void lb_breaks32(const uint32_t *text, size_t n, uint8_t *out) {
    Reader r = {NULL, text, n};
    memset(out, LB_NO, n + 1);
    run(&r, put_byte, out);
}

void lb_breaks16(const uint16_t *text, size_t n, uint8_t *out) {
    Reader r = {text, NULL, n};
    memset(out, LB_NO, n + 1);
    run(&r, put_byte, out);
}

void lb_breaks16_cb(const uint16_t *text, size_t n,
                    void (*put)(void *ctx, size_t i, LbAction a), void *ctx) {
    Reader r = {text, NULL, n};
    run(&r, put, ctx);
}
