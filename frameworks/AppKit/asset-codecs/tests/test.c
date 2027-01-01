/* U12-1 host test for pixel formats and zip. Original, Apache-2.0.
 * Usage: test DIR   (DIR from tests/mkvectors.py)
 * Prints per-format mismatch counts; exit 0 only with no mismatches and
 * every zip negative rejected as expected. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "codecs.h"

static int unhex(const char *h, uint8_t *o, size_t cap, size_t *n) {
    size_t l = strlen(h);
    if (l % 2 || l / 2 > cap) return -1;
    for (size_t i = 0; i < l / 2; i++) {
        unsigned v;
        if (sscanf(h + 2 * i, "%2x", &v) != 1) return -1;
        o[i] = (uint8_t)v;
    }
    *n = l / 2;
    return 0;
}

static uint8_t *slurp(const char *path, size_t *n) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long l = ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t *b = malloc((size_t)l + 1);
    *n = fread(b, 1, (size_t)l, f);
    fclose(f);
    return b;
}

static int pixels(const char *dir) {
    char path[512], fmt[8];
    snprintf(path, sizeof path, "%s/pixels.txt", dir);
    FILE *f = fopen(path, "r");
    if (!f) { perror(path); return 1; }
    static char s[8192], e8[8192], e16[16384];
    unsigned w, h, bpr, n = 0;
    unsigned bad[3] = {0, 0, 0}, seen[3] = {0, 0, 0};
    const char *names[3] = {"GA8", "GA16", "RGBW"};
    while (fscanf(f, "%7s %u %u %u %8191s %8191s %16383s", fmt, &w, &h, &bpr, s, e8, e16) == 7) {
        uint32_t code = !strcmp(fmt, "GA8_") ? TC_PIX_GA8 : !strcmp(fmt, "GA16") ? TC_PIX_GA16 : TC_PIX_RGBW;
        int fi = code == TC_PIX_GA8 ? 0 : code == TC_PIX_GA16 ? 1 : 2;
        uint8_t src[4096], want8[4096], got8[4096];
        uint16_t got16[2048];
        size_t sn, wn;
        if (unhex(s, src, sizeof src, &sn) || unhex(e8, want8, sizeof want8, &wn)) return 1;
        seen[fi]++;
        int r = tc_pixels_rgba8(code, src, sn, w, h, bpr, got8, sizeof got8);
        if (r || memcmp(got8, want8, wn)) bad[fi]++;
        r = tc_pixels_rgba16(code, src, sn, w, h, bpr, got16, sizeof got16);
        for (size_t i = 0; !r && i < (size_t)w * h * 4; i++) {
            unsigned want;
            sscanf(e16 + 4 * i, "%4x", &want);
            if (got16[i] != want) { r = 1; }
        }
        if (r) bad[fi]++;
        /* Negative geometry: one byte short of the last row, and a row stride below the row. */
        size_t need = (size_t)bpr * (h - 1) + (size_t)w * tc_pixel_size(code);
        if (tc_pixels_rgba8(code, src, need - 1, w, h, bpr, got8, sizeof got8) != TC_ERR_TRUNCATED) bad[fi]++;
        if (tc_pixels_rgba8(code, src, sn, w, h, (size_t)w * tc_pixel_size(code) - 1, got8, sizeof got8) != TC_ERR_ARG) bad[fi]++;
        n++;
    }
    fclose(f);
    if (tc_pixels_rgba8(TC_FCC('A', 'R', 'G', 'X'), (const uint8_t *)"", 1, 1, 1, 4, (uint8_t *)e8, 4) != TC_ERR_UNSUPPORTED)
        bad[0]++;
    int fail = 0;
    for (int i = 0; i < 3; i++) {
        printf("pixels %s vectors=%u mismatches=%u\n", names[i], seen[i], bad[i]);
        if (!seen[i] || bad[i]) fail = 1;
    }
    return fail;
}

static int zip(const char *dir) {
    char path[512], kind[8];
    unsigned id, cases = 0, fails = 0, trunc = 0, trunc_rej = 0, flips = 0, flip_rej = 0, flip_undet = 0;
    snprintf(path, sizeof path, "%s/zip/list.txt", dir);
    FILE *f = fopen(path, "r");
    if (!f) { perror(path); return 1; }
    while (fscanf(f, "%u %7s", &id, kind) == 2) {
        size_t in_n, z_n, got;
        snprintf(path, sizeof path, "%s/zip/%03u.in", dir, id);
        uint8_t *in = slurp(path, &in_n);
        snprintf(path, sizeof path, "%s/zip/%03u.z", dir, id);
        uint8_t *z = slurp(path, &z_n);
        if (!in || !z) return 1;
        uint8_t *out = malloc(in_n + 1);
        int zl = !strcmp(kind, "zlib");
        int e = zl ? tc_zlib_decode(z, z_n, out, in_n, &got) : tc_inflate_raw(z, z_n, out, in_n, &got, NULL);
        cases++;
        if (e || got != in_n || memcmp(in, out, in_n)) {
            fails++;
            printf("FAIL zip %03u %s err=%s\n", id, kind, tc_strerror(e));
        }
        /* Negatives on zlib streams up to 2 KiB: every truncation and every
         * bit flip. Adler-32 should catch flips the structure does not. */
        if (zl && z_n <= 2048) {
            for (size_t cut = 0; cut < z_n; cut++) {
                trunc++;
                if (tc_zlib_decode(z, cut, out, in_n, &got) != TC_OK) trunc_rej++;
            }
            uint8_t *m = malloc(z_n);
            for (size_t b = 0; b < z_n * 8; b++) {
                memcpy(m, z, z_n);
                m[b / 8] ^= (uint8_t)(1u << (b % 8));
                flips++;
                e = tc_zlib_decode(m, z_n, out, in_n, &got);
                if (e) flip_rej++;
                else if (got != in_n || memcmp(in, out, in_n)) flip_undet++;
            }
            free(m);
        }
        free(in);
        free(z);
        free(out);
    }
    fclose(f);
    printf("zip cases=%u fails=%u\n", cases, fails);
    printf("negative zip truncations=%u rejected=%u flips=%u rejected=%u undetected_different_output=%u\n",
           trunc, trunc_rej, flips, flip_rej, flip_undet);
    /* Named errors for hand-made streams. */
    static const struct { const char *hex; int want; } NEG[] = {
        {"7801", TC_ERR_TRUNCATED},              /* header only */
        {"7901", TC_ERR_BAD_MAGIC},              /* FCHECK wrong */
        {"78bb", TC_ERR_UNSUPPORTED},            /* preset dictionary (FDICT) */
        {"7801070000ffff00000001", TC_ERR_CORRUPT}, /* block type 3 */
        {"780101000000000000000001", TC_ERR_CORRUPT}, /* stored LEN/NLEN mismatch */
        {"7801030000000002", TC_ERR_CHECKSUM}, /* empty fixed block, Adler-32 should be 1 */
    };
    unsigned named_bad = 0;
    for (unsigned i = 0; i < sizeof NEG / sizeof NEG[0]; i++) {
        uint8_t b[64], o[16];
        size_t n, got;
        unhex(NEG[i].hex, b, sizeof b, &n);
        int e = tc_zlib_decode(b, n, o, sizeof o, &got);
        if (e != NEG[i].want) {
            named_bad++;
            printf("FAIL zip negative %s: got %s want %s\n", NEG[i].hex, tc_strerror(e), tc_strerror(NEG[i].want));
        }
    }
    printf("negative zip named=%u mismatches=%u\n", (unsigned)(sizeof NEG / sizeof NEG[0]), named_bad);
    return fails || named_bad || trunc != trunc_rej || flip_undet;
}

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: test DIR\n"); return 2; }
    int p = pixels(argv[1]);
    if (argc == 2 && getenv("TC_PIXELS_ONLY")) return p;
    int z = zip(argv[1]);
    return p || z;
}
