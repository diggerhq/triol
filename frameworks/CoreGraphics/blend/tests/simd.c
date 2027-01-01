/* SIMD path equals the scalar path, byte for byte: every (s, sa, d) in
 * 0..255^3 (premultiplied or not), per-pixel and solid sources, all span
 * lengths 0..40 with odd offsets (tails and unaligned loads). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "cgblend.h"

#define N 65536
int main(void) {
    if (!cgb_simd(1)) { printf("simd: not compiled in (UNSUPPORTED)\n"); return 0; }
    uint8_t *src = malloc(4 * N + 64), *a = malloc(4 * N + 64), *b = malloc(4 * N + 64);
    long long diffs = 0, px = 0;
    for (int sa = 0; sa < 256; sa++) {
        for (int i = 0; i < N; i++) {
            int s = i & 255, d = i >> 8;
            uint8_t *p = src + 4 * i;
            p[0] = (uint8_t)s; p[1] = (uint8_t)(s ^ 0x55); p[2] = (uint8_t)(255 - s); p[3] = (uint8_t)sa;
            uint8_t *q = a + 4 * i;
            q[0] = q[1] = q[2] = (uint8_t)d; q[3] = (uint8_t)(d ^ sa);
        }
        memcpy(b, a, 4 * N);
        cgb_simd(1); cgb_span(CGB_NORMAL, a, src, 1, NULL, 255, N);
        cgb_simd(0); cgb_span(CGB_NORMAL, b, src, 1, NULL, 255, N);
        for (int i = 0; i < 4 * N; i++) diffs += a[i] != b[i];
        px += N;
    }
    /* solid source and short unaligned spans */
    for (int len = 0; len <= 40; len++)
        for (int off = 0; off < 4; off++)
            for (int k = 0; k < 64; k++) {
                uint8_t s[4] = {(uint8_t)(k * 3), (uint8_t)(k * 2), (uint8_t)k, (uint8_t)(k * 4 + 3)};
                for (int i = 0; i < 4 * 48; i++) a[i] = b[i] = (uint8_t)(i * 37 + k);
                for (int i = 0; i < 4 * 48; i++) src[i] = (uint8_t)(i * 11 + k);
                cgb_simd(1); cgb_span(CGB_NORMAL, a + 4 * off, (k & 1) ? s : src + 4 * off, (k & 1) ? 0 : 1, NULL, 255, (size_t)len);
                cgb_simd(0); cgb_span(CGB_NORMAL, b + 4 * off, (k & 1) ? s : src + 4 * off, (k & 1) ? 0 : 1, NULL, 255, (size_t)len);
                diffs += memcmp(a, b, 4 * 48) != 0;
                px += len;
            }
    printf("simd: %lld pixels, %lld differing bytes/spans: %s\n", px, diffs, diffs ? "FAIL" : "PASS");
    free(src); free(a); free(b);
    return diffs ? 1 : 0;
}
