/* Span boundaries and source forms outside the grid's per-pixel feed. */
#include <stdio.h>
#include <string.h>
#include "cgblend.h"
int oracle_span(cgb_mode, uint8_t *, const uint8_t *, int, const uint8_t *, uint8_t, size_t);

int main(void) {
    uint8_t src[80], initial[80], got[80], want[80], mask[19];
    for (int i = 0; i < 80; i++) {
        src[i] = i*17;
        initial[i] = i*53;
    }
    for (int i = 0; i < 19; i++) {
        int off = 1 + 4*i;
        mask[i] = i*85;
        src[off+3] = i*71;
        initial[off+3] = i*29;
        for (int j = 0; j < 3; j++) {
            src[off+j] %= src[off+3]+1;
            initial[off+j] %= initial[off+3]+1;
        }
    }
    for (int m = 0; m < CGB_MODE_COUNT; m++)
    for (int n = 0; n <= 19; n++)
    for (int form = 0; form < 3; form++)
    for (int k = 0; k < 8; k++) {
        memcpy(got, initial, sizeof got);
        memcpy(want, initial, sizeof want);
        const uint8_t *c = k & 1 ? mask : NULL;
        int a = (k/2)*85;
        if (oracle_span(m, want+1, form == 2 ? want+1 : src+1, form != 0, c, a, n) ||
            cgb_span(m, got+1, form == 2 ? got+1 : src+1, form != 0, c, a, n) ||
            memcmp(want, got, sizeof got)) {
            printf("FAIL mode=%d n=%d form=%d k=%d\n", m,n,form,k);
            return 1;
        }
    }
    memcpy(got, initial, sizeof got);
    if (cgb_span(CGB_MODE_COUNT, got+1, src+1, 1, mask, 128, 19) != -1 ||
        cgb_span(CGB_NORMAL, got+1, src+1, 2, mask, 128, 19) != -1 ||
        memcmp(got, initial, sizeof got)) return 1;
    puts("PASS unaligned spans, tails, solid, in-place, invalid arguments");
    return 0;
}
