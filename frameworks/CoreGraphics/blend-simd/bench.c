/* Q01-2 bench.c workload, scalar fixed point baseline. */
#define _POSIX_C_SOURCE 199309L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "cgblend.h"


enum { N = 512 };
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
static uint8_t *src, *dst0, *dst, *cov;

int oracle_span(cgb_mode, uint8_t *, const uint8_t *, int, const uint8_t *, uint8_t, size_t);

static double run(int which, int m, const uint8_t *c, int a) {
    double best = 0; /* best of 3 windows: the worker host is shared */
    for (int rep = 0; rep < 3; rep++) {
        int frames = 0;
        double t0 = now(), t;
        do {
            memcpy(dst, dst0, (size_t)N * N * 4);
            for (int y = 0; y < N; y++) {
                size_t o = (size_t)y * N * 4;
                if (which) cgb_span((cgb_mode)m, dst + o, src + o, 1, c ? c + (size_t)y * N : NULL, (uint8_t)a, N);
                else oracle_span(m, dst + o, src + o, 1, c ? c + (size_t)y * N : NULL, a, N);
            }
            frames++;
            t = now() - t0;
        } while (t < 0.08);
        double r = (double)N * N * frames / t / 1e6;
        if (r > best) best = r;
    }
    return best;
}

int main(void) {
    src = malloc((size_t)N * N * 4); dst0 = malloc((size_t)N * N * 4); dst = malloc((size_t)N * N * 4); cov = malloc((size_t)N * N);
    unsigned long long r = 88172645463325252ULL;
    for (size_t i = 0; i < (size_t)N * N; i++) {
        uint8_t *p[2] = {src + 4 * i, dst0 + 4 * i};
        for (int j = 0; j < 2; j++) {
            r ^= r << 13; r ^= r >> 7; r ^= r << 17;
            p[j][3] = (uint8_t)(r >> 8);
            for (int k = 0; k < 3; k++) p[j][k] = (uint8_t)((r >> (16 + 8 * k)) % (p[j][3] + 1u));
        }
        cov[i] = (uint8_t)(i % 7 == 0 ? 0 : i % 7 == 1 ? 255 : (i * 37) & 255);
    }
    printf("mode full_Mpix/s scalar speedup aa128_Mpix/s scalar speedup\n");
    for (int m = 0; m < CGB_MODE_COUNT; m++) {
        if (m && (m < CGB_COLOR_DODGE || (m > CGB_SOFT_LIGHT && m < CGB_HUE) || m > CGB_XOR)) continue;
        double f = run(1, m, NULL, 255), s = run(0, m, NULL, 255);
        double fa = run(1, m, cov, 128), sa = run(0, m, cov, 128);
        printf("%-16s %8.2f %8.2f %6.3f %8.2f %8.2f %6.3f\n",
               cgb_mode_name(m), f, s, f/s, fa, sa, fa/sa);
        fflush(stdout);
    }
    return 0;
}
