/* Writes vectors/modes.jsonl from the double oracle: VPM vectors per mode,
 * deterministic. Each line: mode, name, src, dst, alpha, coverage, the oracle
 * value (byte units, 4 decimals) and its rounding. Regenerating must give the
 * same bytes; check.sh compares the SHA-256 against the frozen file. */
#include <stdio.h>
#include "cgblend.h"
#include "ref.h"

#define VPM 32
static unsigned long long st = 0x2545F4914F6CDD1DULL;
static unsigned rnd(void) { st ^= st << 13; st ^= st >> 7; st ^= st << 17; return (unsigned)(st >> 20); }

int main(void) {
    for (int m = 0; m < CGB_MODE_COUNT; m++)
        for (int k = 0; k < VPM; k++) {
            unsigned char s[4], d[4];
            /* mostly translucent pixels (premultiplication matters), some opaque */
            s[3] = (unsigned char)(k % 8 == 0 ? 255 : 16 + rnd() % 224);
            d[3] = (unsigned char)(k % 8 == 1 ? 255 : 16 + rnd() % 224);
            for (int i = 0; i < 3; i++) {
                s[i] = (unsigned char)(rnd() % (s[3] + 1u));
                d[i] = (unsigned char)(rnd() % (d[3] + 1u));
            }
            int ga = k % 4 == 2 ? 64 + (int)(rnd() % 191) : 255;
            int cov = k % 4 == 3 ? 32 + (int)(rnd() % 223) : 255;
            double r[4];
            ref_pixel(m, s, d, ga, cov, r);
            printf("{\"v\":0,\"mode\":%d,\"name\":\"%s\",\"src\":[%d,%d,%d,%d],\"dst\":[%d,%d,%d,%d],\"alpha\":%d,\"coverage\":%d,"
                   "\"ref\":[%.4f,%.4f,%.4f,%.4f],\"out\":[%d,%d,%d,%d]}\n",
                   m, cgb_mode_name((cgb_mode)m), s[0], s[1], s[2], s[3], d[0], d[1], d[2], d[3], ga, cov,
                   r[0], r[1], r[2], r[3], (int)(r[0] + 0.5), (int)(r[1] + 0.5), (int)(r[2] + 0.5), (int)(r[3] + 0.5));
        }
    return 0;
}
