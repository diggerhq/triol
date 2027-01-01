/* Exhaustive grid: every mode against the double oracle.
 *
 * For each pair of alphas (sa, da) from ALPHAS, every premultiplied source
 * value s in [0, sa] and destination value d in [0, da] is composited at
 * every global alpha in GAS and coverage in COVS. The three colour channels
 * carry s, sa - s and (7 s) mod (sa + 1) (likewise for d), so HSL modes see
 * distinct hues. Then RANDOM random premultiplied pixel pairs with random
 * alpha and coverage. Pass: every channel within 1/255 of the oracle.
 *
 * Usage: grid [json-out]   exit 0 iff all 28 modes pass.
 * Prints one line per mode: name, max error, count over 0.5, count over 1. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cgblend.h"
#include "ref.h"

static const int ALPHAS[] = {0, 1, 2, 37, 128, 200, 254, 255};
static const int GAS[] = {255, 128, 7};
static const int COVS[] = {255, 100};
#define NA (int)(sizeof ALPHAS / sizeof *ALPHAS)
#define RANDOM 2000000

typedef struct { double maxerr; long long n, over_half, over_one; uint8_t worst[12]; } stat;

static uint64_t rng = 0x9e3779b97f4a7c15ULL;
static uint32_t rnd(void) { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return (uint32_t)(rng >> 16); }

static void one(int m, stat *st, const uint8_t s[4], const uint8_t d[4], int ga, int cov) {
    uint8_t o[4];
    double r[4];
    cgb_pixel((cgb_mode)m, o, s, d, (uint8_t)ga, (uint8_t)cov);
    ref_pixel(m, s, d, ga, cov, r);
    st->n++;
    for (int i = 0; i < 4; i++) {
        double e = o[i] - r[i];
        if (e < 0) e = -e;
        if (e > 0.5 + 1e-6) st->over_half++;
        if (e > 1.0 + 1e-9) st->over_one++;
        if (e > st->maxerr) {
            st->maxerr = e;
            memcpy(st->worst, s, 4); memcpy(st->worst + 4, d, 4);
            st->worst[8] = (uint8_t)ga; st->worst[9] = (uint8_t)cov; st->worst[10] = (uint8_t)i; st->worst[11] = o[i];
        }
    }
}

static void fill(uint8_t p[4], int v, int a) {
    p[0] = (uint8_t)v; p[1] = (uint8_t)(a - v); p[2] = (uint8_t)((7 * v) % (a + 1)); p[3] = (uint8_t)a;
}

int main(int argc, char **argv) {
    stat st[CGB_MODE_COUNT];
    memset(st, 0, sizeof st);
    for (int m = 0; m < CGB_MODE_COUNT; m++) {
        for (int ia = 0; ia < NA; ia++)
            for (int ib = 0; ib < NA; ib++) {
                int sa = ALPHAS[ia], da = ALPHAS[ib];
                for (int s = 0; s <= sa; s++)
                    for (int d = 0; d <= da; d++) {
                        uint8_t sp[4], dp[4];
                        fill(sp, s, sa); fill(dp, d, da);
                        for (unsigned g = 0; g < sizeof GAS / sizeof *GAS; g++)
                            for (unsigned c = 0; c < sizeof COVS / sizeof *COVS; c++)
                                one(m, &st[m], sp, dp, GAS[g], COVS[c]);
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
            one(m, &st[m], sp, dp, ga, cov);
        }
    }
    int fails = 0;
    FILE *js = argc > 1 ? fopen(argv[1], "w") : NULL;
    if (js) fprintf(js, "{\n \"v\": 0,\n \"tolerance\": \"1/255\",\n \"modes\": [\n");
    for (int m = 0; m < CGB_MODE_COUNT; m++) {
        int ok = st[m].over_one == 0;
        fails += !ok;
        const uint8_t *w = st[m].worst;
        printf("%-16s %s max=%.4f n=%lld over_half=%lld over_one=%lld worst=s(%d,%d,%d,%d) d(%d,%d,%d,%d) a=%d cov=%d ch=%d out=%d\n",
               cgb_mode_name((cgb_mode)m), ok ? "PASS" : "FAIL", st[m].maxerr, st[m].n, st[m].over_half, st[m].over_one,
               w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7], w[8], w[9], w[10], w[11]);
        if (js)
            fprintf(js, "  {\"mode\": %d, \"name\": \"%s\", \"pass\": %s, \"max_err\": %.6f, \"pixels\": %lld, \"over_half\": %lld, \"over_one\": %lld}%s\n",
                    m, cgb_mode_name((cgb_mode)m), ok ? "true" : "false", st[m].maxerr, st[m].n, st[m].over_half,
                    st[m].over_one, m + 1 < CGB_MODE_COUNT ? "," : "");
    }
    if (js) { fprintf(js, " ],\n \"failed_modes\": %d\n}\n", fails); fclose(js); }
    printf("grid: %d/%d modes pass\n", CGB_MODE_COUNT - fails, CGB_MODE_COUNT);
    return fails ? 1 : 0;
}
