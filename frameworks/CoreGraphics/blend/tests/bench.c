/* 512x512 span benchmark, every mode: this library against a double-precision
 * compositor (the oracle, bytes -> double -> blend -> rounded bytes, the
 * model of Q01's per-pixel path). Per-pixel source, random premultiplied
 * pixels. Cases: full coverage at alpha 255, and an AA coverage row at alpha
 * 128. Unit: Mpix/s (512*512 pixels per frame). Writes JSON to argv[1]. */
#define _POSIX_C_SOURCE 199309L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "cgblend.h"
#include "ref.h"

enum { N = 512 };
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
static uint8_t *src, *dst0, *dst, *cov;

static void ref_span(int m, uint8_t *d, const uint8_t *s, const uint8_t *c, int a, size_t n) {
    for (size_t i = 0; i < n; i++) {
        double o[4];
        ref_pixel(m, s + 4 * i, d + 4 * i, a, c ? c[i] : 255, o);
        for (int k = 0; k < 4; k++) d[4 * i + k] = (uint8_t)(o[k] < 0 ? 0 : o[k] > 255 ? 255 : o[k] + 0.5);
    }
}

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
                else ref_span(m, dst + o, src + o, c ? c + (size_t)y * N : NULL, a, N);
            }
            frames++;
            t = now() - t0;
        } while (t < 0.08);
        double r = (double)N * N * frames / t / 1e6;
        if (r > best) best = r;
    }
    return best;
}

int main(int argc, char **argv) {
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
    FILE *js = argc > 1 ? fopen(argv[1], "w") : stdout;
    fprintf(js, "{\n \"v\": 0,\n \"unit\": \"Mpix/s\",\n \"canvas\": \"512x512 RGBA8 premultiplied, per-pixel source\",\n"
                " \"simd\": %s,\n \"modes\": [\n", cgb_simd(1) ? "true" : "false");
    printf("%-16s %10s %10s %8s | %10s %10s %8s\n", "mode", "int", "double", "x", "int aa/a", "double", "x");
    for (int m = 0; m < CGB_MODE_COUNT; m++) {
        double i1 = run(1, m, NULL, 255), d1 = run(0, m, NULL, 255);
        double i2 = run(1, m, cov, 128), d2 = run(0, m, cov, 128);
        printf("%-16s %10.1f %10.1f %8.1f | %10.1f %10.1f %8.1f\n", cgb_mode_name((cgb_mode)m), i1, d1, i1 / d1, i2, d2, i2 / d2);
        fprintf(js, "  {\"mode\": %d, \"name\": \"%s\", \"full\": {\"fixed\": %.1f, \"double\": %.1f}, \"aa_alpha128\": {\"fixed\": %.1f, \"double\": %.1f}}%s\n",
                m, cgb_mode_name((cgb_mode)m), i1, d1, i2, d2, m + 1 < CGB_MODE_COUNT ? "," : "");
    }
    cgb_simd(0);
    double ns = run(1, CGB_NORMAL, NULL, 255);
    cgb_simd(1);
    printf("Normal scalar (SIMD off): %.1f\n", ns);
    fprintf(js, " ],\n \"normal_scalar_no_simd\": %.1f\n}\n", ns);
    if (js != stdout) fclose(js);
    return 0;
}
