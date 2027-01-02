/* Input generation below follows Q01-2 tests/grid.c, including RNG order.
 * Batch by global alpha so even random inputs reach the vector path. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "cgblend.h"
void oracle_pixel(cgb_mode, uint8_t *, const uint8_t *, const uint8_t *, uint8_t, uint8_t);
static const int ALPHAS[] = {0, 1, 2, 37, 128, 200, 254, 255};
static const int GAS[] = {255, 128, 7};
static const int COVS[] = {255, 100};
#define NA (int)(sizeof ALPHAS / sizeof *ALPHAS)
#define RANDOM 2000000
static uint64_t rng = 0x9e3779b97f4a7c15ULL;
static uint32_t rnd(void) { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return (uint32_t)(rng >> 16); }

enum { N = 64 };
typedef struct {
    uint8_t s[N][4], d[N][4], cov[N];
    unsigned n, index[N];
} batch;
static batch pending[256];
static unsigned count;
static void flush(cgb_mode m, int ga) {
    batch *b = pending + ga;
    if (!b->n) return;
    uint8_t out[N][4];
    memcpy(out, b->d, 4*b->n);
    if (cgb_span(m, *out, *b->s, 1, b->cov, ga, b->n)) exit(2);
    for (unsigned k = 0; k < b->n; k++) {
        uint8_t *s = b->s[k], *d = b->d[k], ref[4], px[4];
        oracle_pixel(m, ref, s, d, ga, b->cov[k]);
        cgb_pixel(m, px, s, d, ga, b->cov[k]);
        if (memcmp(out[k], ref, 4) || memcmp(px, ref, 4)) {
            printf("FAIL %s index=%u src=%u,%u,%u,%u dst=%u,%u,%u,%u alpha=%d cov=%u "
                   "expected=%02x%02x%02x%02x span=%02x%02x%02x%02x pixel=%02x%02x%02x%02x\n",
                   cgb_mode_name(m), b->index[k], s[0],s[1],s[2],s[3],d[0],d[1],d[2],d[3],
                   ga,b->cov[k],ref[0],ref[1],ref[2],ref[3],out[k][0],out[k][1],out[k][2],out[k][3],
                   px[0],px[1],px[2],px[3]);
            exit(1);
        }
    }
    b->n = 0;
}
static void one(int m, const uint8_t *s, const uint8_t *d, int ga, int cov) {
    batch *b = pending + ga;
    unsigned k = b->n++;
    memcpy(b->s[k], s, 4);
    memcpy(b->d[k], d, 4);
    b->cov[k] = cov;
    b->index[k] = count++;
#if defined(BAD_COVERAGE) || defined(BAD_RECIP)
    /* Preserve input order for the first failure while still executing
     * a complete vector. Repeat this pixel in the other three lanes. */
    for (int j = 1; j < 4; j++) {
        memcpy(b->s[j], s, 4);
        memcpy(b->d[j], d, 4);
        b->cov[j] = cov;
        b->index[j] = b->index[0];
    }
    b->n = 4;
    flush(m, ga);
#else
    if (b->n == N) flush(m, ga);
#endif
}
static void fill(uint8_t p[4], int v, int a) {
    p[0] = (uint8_t)v; p[1] = (uint8_t)(a - v); p[2] = (uint8_t)((7 * v) % (a + 1)); p[3] = (uint8_t)a;
}
int main(void) {
    if (!cgb_simd(1)) return 2;
    for (int m = 0; m < CGB_MODE_COUNT; m++) {
#ifdef BAD_RECIP
        if (m != CGB_COLOR_DODGE) continue;
#endif
        count = 0;
        for (int ia = 0; ia < NA; ia++)
            for (int ib = 0; ib < NA; ib++) {
                int sa = ALPHAS[ia], da = ALPHAS[ib];
                for (int s = 0; s <= sa; s++)
                    for (int d = 0; d <= da; d++) {
                        uint8_t sp[4], dp[4];
                        fill(sp, s, sa); fill(dp, d, da);
                        for (unsigned g = 0; g < sizeof GAS / sizeof *GAS; g++)
                            for (unsigned c = 0; c < sizeof COVS / sizeof *COVS; c++)
                                one(m, sp, dp, GAS[g], COVS[c]);
                    }
            }
        for (int k = 0; k < RANDOM; k++) {
            uint8_t sp[4], dp[4];
            sp[3] = (uint8_t)rnd(); dp[3] = (uint8_t)rnd();
            for (int i = 0; i < 3; i++) {
                sp[i] = (uint8_t)(rnd() % (sp[3] + 1u));
                dp[i] = (uint8_t)(rnd() % (dp[3] + 1u));
            }
            int ga = (k & 3) ? 255 : (int)(rnd() & 255), cov = (k & 4) ? 255 : (int)(rnd() & 255);
            one(m, sp, dp, ga, cov);
        }
        for (int a = 0; a < 256; a++) flush(m, a);
        printf("PASS %s %u\n", cgb_mode_name(m), count);
        fflush(stdout);
    }
    return 0;
}
