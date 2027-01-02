/* U12-1 round trips: upstream lzfse encoder -> tc_lzfse_decode / tc_lzvn_decode.
 * Original test code, Apache-2.0. Links the upstream library (BSD-3-Clause)
 * as a test-time encoder only.
 *
 * Usage: roundtrip [--negative]
 * Positive: a deterministic generated corpus must decode byte-exact.
 * --negative: every truncation of a sample set must fail with a named
 * error; every single-bit flip must fail, or decode without memory errors
 * (counted as undetected when the output differs). */
#include <lzfse.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "codecs.h"

static uint64_t rng = 0x9e3779b97f4a7c15ull;
static uint32_t rnd(void) {
    rng ^= rng << 13;
    rng ^= rng >> 7;
    rng ^= rng << 17;
    return (uint32_t)(rng >> 16);
}

static uint64_t fnv = 0xcbf29ce484222325ull;
static void digest(const uint8_t *p, size_t n) {
    for (size_t i = 0; i < n; i++) fnv = (fnv ^ p[i]) * 0x100000001b3ull;
}

/* Corpus kinds. Sizes span empty, tiny (raw blocks), < 4 KiB (LZVN blocks)
 * and multi-block LZFSE; patterns span incompressible, text, short and long
 * repeats and long distances. */
static const char *WORDS[] = {"the ", "asset ", "catalog ", "rendition ", "image ", "colour ",
                              "appearance ", "dark ", "light ", "scale ", "idiom ", "\n"};
static void fill(uint8_t *b, size_t n, unsigned kind) {
    size_t i = 0;
    switch (kind) {
    case 0: memset(b, 0, n); break;
    case 1: for (; i < n; i++) b[i] = (uint8_t)rnd(); break;
    case 2:
        while (i < n) {
            const char *w = WORDS[rnd() % 12];
            for (; *w && i < n; w++) b[i++] = (uint8_t)*w;
        }
        break;
    case 3: { /* short period */
        unsigned per = 1 + rnd() % 7;
        for (; i < n; i++) b[i] = (uint8_t)("abcdefg"[i % per]);
        break;
    }
    case 4: { /* random block repeated at a long distance */
        size_t per = 1000 + rnd() % 120000;
        for (; i < n; i++) b[i] = i < per ? (uint8_t)rnd() : b[i - per];
        break;
    }
    case 5: /* mostly random with copied spans from anywhere before */
        while (i < n) {
            if (i > 16 && rnd() % 3) {
                size_t d = 1 + rnd() % i, len = 3 + rnd() % 300;
                for (size_t k = 0; k < len && i < n; k++, i++) b[i] = b[i - d];
            } else {
                b[i++] = (uint8_t)(rnd() % 16);
            }
        }
        break;
    default: /* gradient pixels, like an image row */
        for (; i < n; i++) b[i] = (uint8_t)((i / 4) * (i % 4 + 1));
        break;
    }
}
#define KINDS 7

typedef struct {
    unsigned raw, lzvn, v2, other;
} blocks_t;

/* Walk blocks by their declared sizes to count which kinds the encoder used. */
static void count_blocks(const uint8_t *s, size_t n, blocks_t *c) {
    size_t i = 0;
    while (i + 4 <= n) {
        uint32_t m = s[i] | s[i + 1] << 8 | s[i + 2] << 16 | (uint32_t)s[i + 3] << 24;
        uint32_t a = i + 8 <= n ? (uint32_t)(s[i + 4] | s[i + 5] << 8 | s[i + 6] << 16 | (uint32_t)s[i + 7] << 24) : 0;
        uint32_t b = i + 12 <= n ? (uint32_t)(s[i + 8] | s[i + 9] << 8 | s[i + 10] << 16 | (uint32_t)s[i + 11] << 24) : 0;
        if (m == 0x24787662u) return;
        if (m == 0x2d787662u) { c->raw++; i += 8 + a; }
        else if (m == 0x6e787662u) { c->lzvn++; i += 12 + b; }
        else if (m == 0x32787662u) {
            uint64_t f2 = 0;
            for (int k = 0; k < 8; k++) f2 |= (uint64_t)s[i + 24 + k] << (8 * k);
            uint64_t f0 = 0, f1 = 0;
            for (int k = 0; k < 8; k++) f0 |= (uint64_t)s[i + 8 + k] << (8 * k);
            for (int k = 0; k < 8; k++) f1 |= (uint64_t)s[i + 16 + k] << (8 * k);
            c->v2++;
            i += (uint32_t)f2 + ((f0 >> 20) & 0xfffff) + ((f1 >> 40) & 0xfffff);
        } else { c->other++; return; }
    }
}

/* If the stream is exactly one LZVN block, expose its raw LZVN payload. */
static int lzvn_payload(const uint8_t *s, size_t n, const uint8_t **p, size_t *pn) {
    if (n < 16 || memcmp(s, "bvxn", 4)) return 0;
    uint32_t pay = s[8] | s[9] << 8 | s[10] << 16 | (uint32_t)s[11] << 24;
    if (12 + (size_t)pay + 4 != n || memcmp(s + 12 + pay, "bvx$", 4)) return 0;
    *p = s + 12;
    *pn = pay;
    return 1;
}

static uint8_t *encode(const uint8_t *in, size_t n, size_t *en) {
    size_t cap = n + n / 2 + 4096;
    uint8_t *e = malloc(cap);
    void *scratch = malloc(lzfse_encode_scratch_size());
    *en = lzfse_encode_buffer(e, cap, in, n, scratch);
    free(scratch);
    if (!*en) { fprintf(stderr, "upstream encoder failed for %zu bytes\n", n); exit(2); }
    return e;
}

static int positive(void) {
    static const size_t SIZES[] = {0, 1, 2, 7, 8, 15, 64, 200, 1000, 4095, 4096, 4097, 20000,
                                   65536, 100000, 300000, 1100000};
    unsigned cases = 0, fails = 0, raw_lzvn = 0;
    blocks_t bc = {0, 0, 0, 0};
    size_t total = 0;
    for (unsigned si = 0; si < sizeof SIZES / sizeof SIZES[0]; si++) {
        for (unsigned k = 0; k < KINDS; k++) {
            size_t n = SIZES[si], en, got = 0;
            uint8_t *in = malloc(n + 1), *out = malloc(n + 1);
            fill(in, n, k);
            uint8_t *enc = encode(in, n, &en);
            digest(in, n);
            digest(enc, en);
            count_blocks(enc, en, &bc);
            int e = tc_lzfse_decode(enc, en, out, n, &got);
            cases++;
            if (e || got != n || memcmp(in, out, n)) {
                fails++;
                printf("FAIL lzfse size=%zu kind=%u err=%s got=%zu\n", n, k, tc_strerror(e), got);
            }
            const uint8_t *vp;
            size_t vn;
            if (lzvn_payload(enc, en, &vp, &vn)) {
                e = tc_lzvn_decode(vp, vn, out, n, &got);
                cases++;
                raw_lzvn++;
                if (e || got != n || memcmp(in, out, n)) {
                    fails++;
                    printf("FAIL lzvn size=%zu kind=%u err=%s got=%zu\n", n, k, tc_strerror(e), got);
                }
            }
            total += n;
            free(in);
            free(out);
            free(enc);
        }
    }
    printf("roundtrip cases=%u fails=%u bytes=%zu raw_lzvn_streams=%u blocks bvx2=%u bvxn=%u bvx-=%u other=%u corpus_fnv=%016llx\n",
           cases, fails, total, raw_lzvn, bc.v2, bc.lzvn, bc.raw, bc.other, (unsigned long long)fnv);
    if (!bc.v2 || !bc.lzvn || !raw_lzvn) { printf("FAIL corpus did not exercise bvx2 and LZVN\n"); return 1; }
    return fails != 0;
}

typedef struct {
    unsigned trunc, trunc_rejected, flips, flip_rejected, flip_same, flip_differs;
    unsigned by_err[16];
} neg_t;

typedef int (*dec_fn)(const uint8_t *, size_t, uint8_t *, size_t, size_t *);

static void negative_one(dec_fn dec, const uint8_t *in, size_t n, const uint8_t *enc, size_t en, neg_t *s) {
    uint8_t *out = malloc(n + 1), *mut = malloc(en);
    size_t got;
    for (size_t cut = 0; cut < en; cut++) {
        int e = dec(enc, cut, out, n, &got);
        s->trunc++;
        if (e != TC_OK) { s->trunc_rejected++; s->by_err[e & 15]++; }
        else printf("FAIL truncation at %zu of %zu accepted\n", cut, en);
    }
    for (size_t bit = 0; bit < en * 8; bit++) {
        memcpy(mut, enc, en);
        mut[bit / 8] ^= (uint8_t)(1u << (bit % 8));
        /* Give the decoder the declared size as its cap, as a CAR reader would. */
        int e = dec(mut, en, out, n, &got);
        s->flips++;
        if (e != TC_OK) { s->flip_rejected++; s->by_err[e & 15]++; }
        else if (got == n && !memcmp(out, in, n)) s->flip_same++;
        else s->flip_differs++;
    }
    free(out);
    free(mut);
}

static int negative(void) {
    neg_t lz = {0}, vn = {0};
    static const size_t SIZES[] = {1, 40, 900, 3000, 9000};
    for (unsigned si = 0; si < sizeof SIZES / sizeof SIZES[0]; si++) {
        for (unsigned k = 1; k < 6; k += 1) {
            size_t n = SIZES[si], en;
            uint8_t *in = malloc(n);
            fill(in, n, k);
            uint8_t *enc = encode(in, n, &en);
            negative_one(tc_lzfse_decode, in, n, enc, en, &lz);
            const uint8_t *vp;
            size_t vpn;
            if (lzvn_payload(enc, en, &vp, &vpn)) negative_one(tc_lzvn_decode, in, n, vp, vpn, &vn);
            free(in);
            free(enc);
        }
    }
    const neg_t *all[2] = {&lz, &vn};
    const char *name[2] = {"lzfse", "lzvn"};
    int bad = 0;
    for (int i = 0; i < 2; i++) {
        const neg_t *s = all[i];
        printf("negative %s truncations=%u rejected=%u flips=%u rejected=%u same_output=%u undetected_different_output=%u errors:",
               name[i], s->trunc, s->trunc_rejected, s->flips, s->flip_rejected, s->flip_same, s->flip_differs);
        for (int e = 1; e < 16; e++)
            if (s->by_err[e]) printf(" %s=%u", tc_strerror(e), s->by_err[e]);
        printf("\n");
        if (s->trunc != s->trunc_rejected || !s->trunc) bad = 1;
    }
    return bad;
}

/* Structural damage with a named, deterministic error. Streams come from
 * the upstream encoder: a multi-block text stream (bvx2 ... bvx$) and a
 * single LZVN block. */
static int named(void) {
    size_t n = 100000, en, sn = 1000, sen, got;
    uint8_t *in = malloc(n), *small = malloc(sn), *out = malloc(n);
    fill(in, n, 2);
    fill(small, sn, 2);
    uint8_t *enc = encode(in, n, &en), *senc = encode(small, sn, &sen);
    uint8_t *m = malloc(en + sen + 16);
    unsigned bad = 0, cases = 0;
#define CASE(label, buf, len, cap, want)                                                       \
    do {                                                                                       \
        int e_ = tc_lzfse_decode(buf, len, out, cap, &got);                                    \
        cases++;                                                                               \
        if (e_ != (want)) {                                                                    \
            bad++;                                                                             \
            printf("FAIL named %s: got %s want %s\n", label, tc_strerror(e_), tc_strerror(want)); \
        }                                                                                      \
    } while (0)
    if (memcmp(enc, "bvx2", 4) || memcmp(senc, "bvxn", 4)) { printf("FAIL named: unexpected block kinds\n"); return 1; }
    memcpy(m, enc, en); m[0] ^= 1;                  CASE("first magic bit", m, en, n, TC_ERR_BAD_MAGIC);
    memcpy(m, enc, en); m[3] = '1';                 CASE("v1 block", m, en, n, TC_ERR_UNSUPPORTED);
    memcpy(m, enc, en); m[en - 1] ^= 0x80;          CASE("end magic bit", m, en, n, TC_ERR_BAD_MAGIC);
    memcpy(m, enc, en); m[en] = 0;                  CASE("trailing byte", m, en + 1, n, TC_ERR_TRAILING);
    memcpy(m, enc, en); m[7] ^= 0x80;               CASE("n_raw high bit", m, en, n, TC_ERR_OVERFLOW);
    memcpy(m, enc, en); m[27] ^= 0x80;              CASE("header_size high bit", m, en, n, TC_ERR_TRUNCATED);
    memcpy(m, enc, en); m[31] ^= 0x80;              CASE("reserved header bit", m, en, n, TC_ERR_CORRUPT);
    memcpy(m, enc, en);                             CASE("cap one short", m, en, n - 1, TC_ERR_OVERFLOW);
    memcpy(m, senc, sen); m[4] -= 1;                CASE("lzvn n_raw one less", m, sen, sn, TC_ERR_SIZE_MISMATCH);
    memcpy(m, senc, sen); m[11] ^= 0x80;            CASE("lzvn payload length", m, sen, sn, TC_ERR_TRUNCATED);
    memcpy(m, senc, sen); m[sen - 5] ^= 1;          CASE("lzvn end-of-stream padding", m, sen, sn, TC_ERR_CORRUPT);
    /* Eight bytes after the end-of-stream op, still inside the declared payload. */
    memcpy(m, senc, sen - 4); memset(m + sen - 4, 0xe1, 8); memcpy(m + sen + 4, "bvx$", 4); m[8] += 8;
    CASE("lzvn bytes after end-of-stream", m, sen + 8, sn, TC_ERR_CORRUPT);
    printf("negative named cases=%u mismatches=%u\n", cases, bad);
    free(in); free(small); free(out); free(enc); free(senc); free(m);
    return bad != 0;
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "--named")) return named();
    if (argc > 1 && !strcmp(argv[1], "--negative")) return negative();
    return positive();
}
