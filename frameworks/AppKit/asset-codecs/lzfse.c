/* LZFSE and LZVN decoders. Original code, Apache-2.0.
 *
 * Written from the public description of the LZFSE container (block magics,
 * v2 packed header, FSE tables, L/M/D value model) and of the LZVN opcode
 * set; no upstream source was copied. Correctness is established only by
 * round trips against the upstream encoder in tests/roundtrip.c.
 *
 * Invariants: every read of `src` is preceded by a length check against the
 * block or stream end; every write to `dst` is preceded by a check against
 * `cap`; match sources are checked against the output start. No state is
 * shared between calls. */
#include <stdlib.h>
#include <string.h>

#include "codecs.h"

#define MAGIC_END 0x24787662u  /* "bvx$" */
#define MAGIC_RAW 0x2d787662u  /* "bvx-" */
#define MAGIC_V1 0x31787662u   /* "bvx1" */
#define MAGIC_V2 0x32787662u   /* "bvx2" */
#define MAGIC_LZVN 0x6e787662u /* "bvxn" */

#define LIT_STATES 1024
#define L_STATES 64
#define M_STATES 64
#define D_STATES 256
#define L_SYMS 20
#define M_SYMS 20
#define D_SYMS 64
#define LIT_SYMS 256
#define V2_FIXED 32

static uint32_t rd32(const uint8_t *p) {
    return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}
static uint64_t rdle(const uint8_t *p, unsigned nbytes) {
    uint64_t v = 0;
    for (unsigned i = 0; i < nbytes; i++) v |= (uint64_t)p[i] << (8 * i);
    return v;
}

typedef struct {
    uint8_t *dst;
    size_t pos, cap;
} out_t;

/* Append len literal bytes. */
static int put_lits(out_t *o, const uint8_t *s, size_t len) {
    if (len > o->cap - o->pos) return TC_ERR_OVERFLOW;
    memcpy(o->dst + o->pos, s, len);
    o->pos += len;
    return TC_OK;
}
/* Copy len bytes from dist back, byte by byte so overlaps repeat. */
static int put_match(out_t *o, size_t dist, size_t len) {
    if (len == 0) return TC_OK;
    if (dist == 0 || dist > o->pos) return TC_ERR_BAD_DISTANCE;
    if (len > o->cap - o->pos) return TC_ERR_OVERFLOW;
    uint8_t *d = o->dst + o->pos;
    const uint8_t *s = d - dist;
    for (size_t i = 0; i < len; i++) d[i] = s[i];
    o->pos += len;
    return TC_OK;
}

/* ---- LZVN ---------------------------------------------------------- */

/* Decode ops from src[0..n) until end of stream. *used is bytes consumed
 * including the 8-byte end-of-stream op. */
static int lzvn_core(const uint8_t *src, size_t n, out_t *o, size_t *used) {
    size_t i = 0, prev_d = 0;
    for (;;) {
        if (i >= n) return TC_ERR_TRUNCATED;
        uint8_t op = src[i];
        size_t L = 0, M = 0, D = prev_d, oplen;
        if (op == 0x06) { /* end of stream, 8 bytes */
            if (n - i < 8) return TC_ERR_TRUNCATED;
            for (unsigned k = 1; k < 8; k++)
                if (src[i + k]) return TC_ERR_CORRUPT;
            *used = i + 8;
            return TC_OK;
        } else if (op == 0x0e || op == 0x16) { /* nop */
            i++;
            continue;
        } else if (op >= 0xe0) {
            unsigned lo = op & 0x0f;
            int is_match = op >= 0xf0;
            if (lo) {
                oplen = 1;
                if (is_match) M = lo; else L = lo;
            } else {
                if (n - i < 2) return TC_ERR_TRUNCATED;
                oplen = 2;
                if (is_match) M = (size_t)src[i + 1] + 16; else L = (size_t)src[i + 1] + 16;
            }
        } else if ((op & 0xe0) == 0xa0) { /* medium distance 101LLMMM DDDDDDMM DDDDDDDD */
            if (n - i < 3) return TC_ERR_TRUNCATED;
            uint16_t w = (uint16_t)(src[i + 1] | src[i + 2] << 8);
            L = (op >> 3) & 3;
            M = (((size_t)(op & 7) << 2) | (w & 3)) + 3;
            D = w >> 2;
            oplen = 3;
        } else if ((op >= 0x70 && op <= 0x7f) || (op >= 0xd0 && op <= 0xdf) ||
                   (op < 0x40 && (op & 7) == 6)) {
            return TC_ERR_CORRUPT; /* undefined opcode */
        } else {
            L = op >> 6;
            M = ((op >> 3) & 7) + 3;
            switch (op & 7) {
            case 6: /* previous distance, 1 byte */
                oplen = 1;
                break;
            case 7: /* large distance, 3 bytes */
                if (n - i < 3) return TC_ERR_TRUNCATED;
                D = (size_t)src[i + 1] | (size_t)src[i + 2] << 8;
                oplen = 3;
                break;
            default: /* small distance, 2 bytes */
                if (n - i < 2) return TC_ERR_TRUNCATED;
                D = ((size_t)(op & 7) << 8) | src[i + 1];
                oplen = 2;
                break;
            }
        }
        i += oplen;
        if (L) {
            if (n - i < L) return TC_ERR_TRUNCATED;
            int e = put_lits(o, src + i, L);
            if (e) return e;
            i += L;
        }
        if (M) {
            int e = put_match(o, D, M);
            if (e) return e;
            prev_d = D;
        }
    }
}

int tc_lzvn_decode(const uint8_t *src, size_t n, uint8_t *dst, size_t cap, size_t *out_len) {
    if (!out_len || (!src && n) || (!dst && cap)) return TC_ERR_ARG;
    *out_len = 0;
    out_t o = {dst, 0, cap};
    size_t used;
    int e = lzvn_core(src, n, &o, &used);
    if (e) return e;
    if (used != n) return TC_ERR_TRAILING;
    *out_len = o.pos;
    return TC_OK;
}

/* ---- FSE ----------------------------------------------------------- */

/* Backward bit reader: the stream is read from its last byte towards its
 * first, most significant bits first. */
typedef struct {
    uint64_t acc;
    int nbits;
    unsigned virt; /* low bits of acc refilled from before the stream start */
    const uint8_t *p, *start;
} bin_t;

static int bin_init(bin_t *b, int pad, const uint8_t *start, const uint8_t *end) {
    size_t avail = (size_t)(end - start);
    unsigned take = pad ? 8 : 7;
    unsigned have = avail < take ? (unsigned)avail : take;
    b->start = start;
    b->p = end - have;
    b->virt = (take - have) * 8; /* a short stream starts with virtual bytes too */
    b->acc = have ? rdle(b->p, have) << b->virt : 0;
    b->nbits = (int)(take * 8) + pad; /* pad is in [-7, 0] */
    if (b->nbits < 56 || b->nbits > 63 || (b->acc >> b->nbits) != 0) return TC_ERR_CORRUPT;
    return TC_OK;
}
/* Refill to at least 56 bits, whole bytes only. The last refills of a
 * stream may reach before its first byte; those bytes belong to the
 * preceding region and must never be consumed, so they enter as zeros and
 * bin_done rejects a stream that used them. */
static void bin_flush(bin_t *b) {
    unsigned nb = (unsigned)((63 - b->nbits) & ~7);
    if (!nb) return;
    size_t want = nb / 8, have = (size_t)(b->p - b->start);
    if (have > want) have = want;
    b->p -= have;
    unsigned missing = (unsigned)(want - have) * 8;
    b->acc = (b->acc << nb) | (rdle(b->p, (unsigned)have) << missing);
    b->virt += missing;
    b->nbits += (int)nb;
}
static uint64_t bin_pull(bin_t *b, unsigned n) {
    /* Callers pull at most 56 bits between flushes (checked by the table
     * bounds: literals 4x10, L+M+D 14+17+23). */
    b->nbits -= (int)n;
    uint64_t r = b->acc >> b->nbits;
    b->acc &= b->nbits ? (~(uint64_t)0 >> (64 - b->nbits)) : 0;
    return r;
}
/* The decoder must not have consumed virtual bits, and whatever real bits
 * it left must be zero padding. */
static int bin_done(const bin_t *b) {
    if ((unsigned)b->nbits < b->virt || b->acc) return TC_ERR_CORRUPT;
    for (const uint8_t *q = b->start; q < b->p; q++)
        if (*q) return TC_ERR_CORRUPT;
    return TC_OK;
}

typedef struct {
    int8_t k; /* -1: state unused by any symbol */
    uint8_t sym;
    int16_t delta;
} sym_ent;

typedef struct {
    int8_t total; /* state bits + value bits, -1 unused */
    uint8_t vbits;
    int16_t delta;
    int32_t vbase;
} val_ent;

static int clz32(uint32_t x) { return x ? __builtin_clz(x) : 32; }

/* Spread each symbol's frequency over consecutive states. For a symbol with
 * frequency f, k = log2(nstates/f) rounded so that the first j0 states read
 * k bits and the rest k-1, covering the state range exactly once. */
typedef void (*emit_fn)(void *tab, unsigned pos, unsigned sym, int k, int delta);

static int fse_spread(unsigned nstates, unsigned nsym, const uint16_t *freq, void *tab,
                      emit_fn emit, int need_full) {
    unsigned total = 0, pos = 0;
    for (unsigned i = 0; i < nsym; i++) total += freq[i];
    if (total > nstates || (need_full && total != nstates)) return TC_ERR_CORRUPT;
    for (unsigned i = 0; i < nsym; i++) {
        unsigned f = freq[i];
        if (!f) continue;
        int k = clz32(f) - clz32(nstates);
        unsigned j0 = ((2 * nstates) >> k) - f;
        for (unsigned j = 0; j < f; j++, pos++) {
            if (j < j0)
                emit(tab, pos, i, k, (int)(((f + j) << k) - nstates));
            else
                emit(tab, pos, i, k - 1, (int)((j - j0) << (k - 1)));
        }
    }
    return TC_OK;
}

static void emit_sym(void *tab, unsigned pos, unsigned sym, int k, int delta) {
    sym_ent *t = tab;
    t[pos].k = (int8_t)k;
    t[pos].sym = (uint8_t)sym;
    t[pos].delta = (int16_t)delta;
}

typedef struct {
    val_ent *t;
    const uint8_t *xbits;
    const int32_t *base;
} val_ctx;

static const uint8_t L_XBITS[L_SYMS] = {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 3, 5, 8};
static const int32_t L_BASE[L_SYMS] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 20, 28, 60};
static const uint8_t M_XBITS[M_SYMS] = {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 5, 8, 11};
static const int32_t M_BASE[M_SYMS] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 24, 56, 312};
/* Distance classes: four symbols per extra-bit count 0..15; each base
 * starts where the previous symbol's range ends. */
static const uint8_t D_XBITS[D_SYMS] = {
    0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 6, 6, 6, 6, 7, 7,
    7, 7, 8, 8, 8, 8, 9, 9, 9, 9, 10, 10, 10, 10, 11, 11, 11, 11, 12, 12, 12, 12, 13, 13, 13,
    13, 14, 14, 14, 14, 15, 15, 15, 15};
static const int32_t D_BASE[D_SYMS] = {
    0, 1, 2, 3, 4, 6, 8, 10, 12, 16, 20, 24, 28, 36, 44, 52, 60, 76, 92, 108, 124, 156, 188,
    220, 252, 316, 380, 444, 508, 636, 764, 892, 1020, 1276, 1532, 1788, 2044, 2556, 3068,
    3580, 4092, 5116, 6140, 7164, 8188, 10236, 12284, 14332, 16380, 20476, 24572, 28668, 32764,
    40956, 49148, 57340, 65532, 81916, 98300, 114684, 131068, 163836, 196604, 229372};

static void emit_val(void *tab, unsigned pos, unsigned sym, int k, int delta) {
    val_ctx *c = tab;
    c->t[pos].total = (int8_t)(k + c->xbits[sym]);
    c->t[pos].vbits = c->xbits[sym];
    c->t[pos].delta = (int16_t)delta;
    c->t[pos].vbase = c->base[sym];
}

static int val_build(unsigned nstates, unsigned nsym, const uint16_t *freq, val_ent *t,
                     const uint8_t *xb, const int32_t *base, int need_full) {
    for (unsigned i = 0; i < nstates; i++) t[i].total = -1;
    val_ctx c = {t, xb, base};
    return fse_spread(nstates, nsym, freq, &c, emit_val, need_full);
}

static int val_dec(const val_ent *t, uint16_t *state, bin_t *b, uint32_t *v) {
    const val_ent *e = &t[*state];
    if (e->total < 0) return TC_ERR_CORRUPT;
    uint64_t bits = bin_pull(b, (unsigned)e->total);
    *state = (uint16_t)(e->delta + (int)(bits >> e->vbits));
    *v = (uint32_t)e->vbase + (uint32_t)(bits & ((1u << e->vbits) - 1));
    return TC_OK;
}

/* Variable-length frequency code of the v2 header, indexed by the low five
 * bits of the accumulator. Codes ending 0111 carry a 4-bit value (+8) and
 * codes ending 1111 a 10-bit value (+24), both starting at bit 4. */
static const uint8_t FREQ_NBITS[32] = {2, 3, 2, 5, 2, 3, 2, 8, 2, 3, 2, 5, 2, 3, 2, 14,
                                       2, 3, 2, 5, 2, 3, 2, 8, 2, 3, 2, 5, 2, 3, 2, 14};
static const uint8_t FREQ_VALUE[32] = {0, 2, 1, 4, 0, 3, 1, 0, 0, 2, 1, 5, 0, 3, 1, 0,
                                       0, 2, 1, 6, 0, 3, 1, 0, 0, 2, 1, 7, 0, 3, 1, 0};

typedef struct {
    uint32_t n_raw, n_literals, n_matches, n_lit_payload, n_lmd_payload, header_size;
    int literal_bits, lmd_bits;
    uint16_t lit_state[4], l_state, m_state, d_state;
    uint16_t freq[L_SYMS + M_SYMS + D_SYMS + LIT_SYMS];
} v2hdr;

static int parse_v2(const uint8_t *s, size_t avail, v2hdr *h) {
    if (avail < V2_FIXED) return TC_ERR_TRUNCATED;
    uint64_t f0 = rdle(s + 8, 8), f1 = rdle(s + 16, 8), f2 = rdle(s + 24, 8);
    h->n_raw = rd32(s + 4);
    h->n_literals = (uint32_t)(f0 & 0xfffff);
    h->n_lit_payload = (uint32_t)((f0 >> 20) & 0xfffff);
    h->n_matches = (uint32_t)((f0 >> 40) & 0xfffff);
    h->literal_bits = (int)((f0 >> 60) & 7) - 7;
    for (unsigned i = 0; i < 4; i++) h->lit_state[i] = (uint16_t)((f1 >> (10 * i)) & 0x3ff);
    h->n_lmd_payload = (uint32_t)((f1 >> 40) & 0xfffff);
    h->lmd_bits = (int)((f1 >> 60) & 7) - 7;
    h->header_size = (uint32_t)(f2 & 0xffffffff);
    h->l_state = (uint16_t)((f2 >> 32) & 0x3ff);
    h->m_state = (uint16_t)((f2 >> 42) & 0x3ff);
    h->d_state = (uint16_t)((f2 >> 52) & 0x3ff);
    if ((f0 >> 63) || (f1 >> 63) || (f2 >> 62)) return TC_ERR_CORRUPT; /* reserved bits */
    if (h->header_size < V2_FIXED) return TC_ERR_CORRUPT;
    if (h->header_size > avail) return TC_ERR_TRUNCATED;
    if (h->l_state >= L_STATES || h->m_state >= M_STATES || h->d_state >= D_STATES)
        return TC_ERR_CORRUPT;
    const uint8_t *q = s + V2_FIXED, *end = s + h->header_size;
    uint32_t acc = 0;
    unsigned an = 0;
    for (unsigned i = 0; i < sizeof h->freq / sizeof h->freq[0]; i++) {
        while (an + 8 <= 32 && q < end) {
            acc |= (uint32_t)*q++ << an;
            an += 8;
        }
        unsigned code = acc & 31, nb = FREQ_NBITS[code], v;
        if (nb > an) return TC_ERR_CORRUPT;
        if (nb == 8) v = 8 + ((acc >> 4) & 0xf);
        else if (nb == 14) v = 24 + ((acc >> 4) & 0x3ff);
        else v = FREQ_VALUE[code];
        h->freq[i] = (uint16_t)v;
        acc >>= nb;
        an -= nb;
    }
    if (q != end || an >= 8 || acc) return TC_ERR_CORRUPT;
    return TC_OK;
}

static int decode_v2(const uint8_t *s, size_t avail, out_t *o, size_t *used) {
    v2hdr h;
    int e = parse_v2(s, avail, &h);
    if (e) return e;
    size_t payload = (size_t)h.n_lit_payload + h.n_lmd_payload;
    if (payload > avail - h.header_size) return TC_ERR_TRUNCATED;
    if (h.n_raw > o->cap - o->pos) return TC_ERR_OVERFLOW;
    /* Literals are padded to groups of four; never more than the block. */
    if (h.n_literals > (uint64_t)h.n_raw + 3) return TC_ERR_CORRUPT;
    const uint16_t *lf = h.freq, *mf = lf + L_SYMS, *df = mf + M_SYMS, *litf = df + D_SYMS;
    const uint8_t *lit0 = s + h.header_size, *lmd0 = lit0 + h.n_lit_payload;
    size_t block_start = o->pos;

    sym_ent *lt = malloc(sizeof(sym_ent) * LIT_STATES);
    val_ent *vt = malloc(sizeof(val_ent) * (L_STATES + M_STATES + D_STATES));
    uint8_t *lits = malloc((size_t)h.n_literals + 4);
    if (!lt || !vt || !lits) { e = TC_ERR_NOMEM; goto out; }
    val_ent *ltab = vt, *mtab = vt + L_STATES, *dtab = mtab + M_STATES;

    /* Literals: four interleaved FSE states over one backward stream. */
    for (unsigned i = 0; i < LIT_STATES; i++) lt[i].k = -1;
    if ((e = fse_spread(LIT_STATES, LIT_SYMS, litf, lt, emit_sym, h.n_literals != 0))) goto out;
    uint16_t st[4];
    for (unsigned j = 0; j < 4; j++) {
        st[j] = h.lit_state[j];
        if (st[j] >= LIT_STATES) { e = TC_ERR_CORRUPT; goto out; }
    }
    bin_t b;
    if ((e = bin_init(&b, h.literal_bits, lit0, lmd0))) goto out;
    for (uint32_t i = 0; i < h.n_literals; i += 4) {
        bin_flush(&b);
        for (unsigned j = 0; j < 4; j++) {
            const sym_ent *se = &lt[st[j]];
            if (se->k < 0) { e = TC_ERR_CORRUPT; goto out; }
            lits[i + j] = se->sym;
            st[j] = (uint16_t)(se->delta + (int)bin_pull(&b, (unsigned)se->k));
        }
    }
    if ((e = bin_done(&b))) goto out;

    /* Literal/match/distance triples. */
    int full = h.n_matches != 0;
    if ((e = val_build(L_STATES, L_SYMS, lf, ltab, L_XBITS, L_BASE, full)) ||
        (e = val_build(M_STATES, M_SYMS, mf, mtab, M_XBITS, M_BASE, full)) ||
        (e = val_build(D_STATES, D_SYMS, df, dtab, D_XBITS, D_BASE, full)))
        goto out;
    if ((e = bin_init(&b, h.lmd_bits, lmd0, lmd0 + h.n_lmd_payload))) goto out;
    uint16_t ls = h.l_state, ms = h.m_state, ds = h.d_state;
    size_t lp = 0, prev_d = 0, block_end = block_start + h.n_raw;
    for (uint32_t i = 0; i < h.n_matches; i++) {
        uint32_t L, M, D;
        bin_flush(&b);
        if ((e = val_dec(ltab, &ls, &b, &L)) ||
            (e = val_dec(mtab, &ms, &b, &M)) || (e = val_dec(dtab, &ds, &b, &D)))
            goto out;
        if (D) prev_d = D;
        if (L > h.n_literals - lp) { e = TC_ERR_CORRUPT; goto out; }
        if ((uint64_t)L + M > block_end - o->pos) { e = TC_ERR_SIZE_MISMATCH; goto out; }
        if ((e = put_lits(o, lits + lp, L)) || (e = put_match(o, prev_d, M))) goto out;
        lp += L;
    }
    if ((e = bin_done(&b))) goto out;
    if (o->pos != block_end) { e = TC_ERR_SIZE_MISMATCH; goto out; }
    *used = h.header_size + payload;
out:
    free(lt);
    free(vt);
    free(lits);
    return e;
}

int tc_lzfse_decode(const uint8_t *src, size_t n, uint8_t *dst, size_t cap, size_t *out_len) {
    if (!out_len || (!src && n) || (!dst && cap)) return TC_ERR_ARG;
    *out_len = 0;
    out_t o = {dst, 0, cap};
    size_t i = 0;
    for (;;) {
        if (n - i < 4) return TC_ERR_TRUNCATED;
        uint32_t magic = rd32(src + i);
        size_t used = 0;
        int e;
        switch (magic) {
        case MAGIC_END:
            if (i + 4 != n) return TC_ERR_TRAILING;
            *out_len = o.pos;
            return TC_OK;
        case MAGIC_RAW: {
            if (n - i < 8) return TC_ERR_TRUNCATED;
            uint32_t len = rd32(src + i + 4);
            if (len > n - i - 8) return TC_ERR_TRUNCATED;
            if ((e = put_lits(&o, src + i + 8, len))) return e;
            used = 8 + (size_t)len;
            break;
        }
        case MAGIC_LZVN: {
            if (n - i < 12) return TC_ERR_TRUNCATED;
            uint32_t raw = rd32(src + i + 4), pay = rd32(src + i + 8);
            if (pay > n - i - 12) return TC_ERR_TRUNCATED;
            if (raw > o.cap - o.pos) return TC_ERR_OVERFLOW;
            size_t start = o.pos, vused;
            out_t sub = {o.dst, o.pos, o.pos + raw}; /* block may not exceed its size */
            e = lzvn_core(src + i + 12, pay, &sub, &vused);
            if (e == TC_ERR_OVERFLOW) return TC_ERR_SIZE_MISMATCH;
            if (e) return e;
            if (vused != pay) return TC_ERR_CORRUPT;
            if (sub.pos - start != raw) return TC_ERR_SIZE_MISMATCH;
            o.pos = sub.pos;
            used = 12 + (size_t)pay;
            break;
        }
        case MAGIC_V2:
            if ((e = decode_v2(src + i, n - i, &o, &used))) return e;
            break;
        case MAGIC_V1:
            return TC_ERR_UNSUPPORTED;
        default:
            return TC_ERR_BAD_MAGIC;
        }
        i += used;
    }
}

const char *tc_strerror(int err) {
    switch (err) {
    case TC_OK: return "ok";
    case TC_ERR_ARG: return "bad_argument";
    case TC_ERR_TRUNCATED: return "truncated";
    case TC_ERR_BAD_MAGIC: return "bad_magic";
    case TC_ERR_CORRUPT: return "corrupt";
    case TC_ERR_BAD_DISTANCE: return "bad_distance";
    case TC_ERR_OVERFLOW: return "output_overflow";
    case TC_ERR_SIZE_MISMATCH: return "size_mismatch";
    case TC_ERR_CHECKSUM: return "checksum";
    case TC_ERR_UNSUPPORTED: return "unsupported";
    case TC_ERR_NOMEM: return "out_of_memory";
    case TC_ERR_TRAILING: return "trailing_bytes";
    default: return "unknown_error";
    }
}
