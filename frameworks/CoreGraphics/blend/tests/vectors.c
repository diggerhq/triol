/* Checks the library against vectors/modes.jsonl: every channel within 1/255
 * of the frozen oracle value. Prints per-mode pass/fail and the failing
 * mode names on the last line ("failed: A B ..."). Exit 0 iff all pass. */
#include <stdio.h>
#include "cgblend.h"

int main(int argc, char **argv) {
    FILE *f = fopen(argc > 1 ? argv[1] : "vectors/modes.jsonl", "r");
    if (!f) { perror("vectors"); return 2; }
    int bad[CGB_MODE_COUNT] = {0}, seen[CGB_MODE_COUNT] = {0}, lines = 0;
    char buf[512];
    while (fgets(buf, sizeof buf, f)) {
        int m, s[4], d[4], ga, cov, o[4];
        double r[4];
        char name[32];
        if (sscanf(buf, "{\"v\":0,\"mode\":%d,\"name\":\"%31[^\"]\",\"src\":[%d,%d,%d,%d],\"dst\":[%d,%d,%d,%d],\"alpha\":%d,\"coverage\":%d,"
                        "\"ref\":[%lf,%lf,%lf,%lf],\"out\":[%d,%d,%d,%d]}",
                   &m, name, &s[0], &s[1], &s[2], &s[3], &d[0], &d[1], &d[2], &d[3], &ga, &cov,
                   &r[0], &r[1], &r[2], &r[3], &o[0], &o[1], &o[2], &o[3]) != 20 || m < 0 || m >= CGB_MODE_COUNT) {
            fprintf(stderr, "malformed vector line %d\n", lines + 1);
            return 2;
        }
        lines++;
        uint8_t sp[4], dp[4], out[4];
        for (int i = 0; i < 4; i++) { sp[i] = (uint8_t)s[i]; dp[i] = (uint8_t)d[i]; }
        cgb_pixel((cgb_mode)m, out, sp, dp, (uint8_t)ga, (uint8_t)cov);
        seen[m]++;
        for (int i = 0; i < 4; i++) {
            double e = out[i] - r[i];
            if (e > 1.0 + 1e-9 || e < -1.0 - 1e-9) { bad[m]++; break; }
        }
    }
    fclose(f);
    int fails = 0;
    for (int m = 0; m < CGB_MODE_COUNT; m++) {
        if (!seen[m]) { printf("%-16s MISSING\n", cgb_mode_name((cgb_mode)m)); fails++; continue; }
        printf("%-16s %s %d/%d\n", cgb_mode_name((cgb_mode)m), bad[m] ? "FAIL" : "PASS", seen[m] - bad[m], seen[m]);
        fails += bad[m] != 0;
    }
    printf("vectors: %d lines, failed:", lines);
    for (int m = 0; m < CGB_MODE_COUNT; m++) if (bad[m]) printf(" %s", cgb_mode_name((cgb_mode)m));
    printf("\n");
    return fails ? 1 : 0;
}
