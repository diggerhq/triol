// SPDX-License-Identifier: Apache-2.0
// Deterministic font-metrics stub standing in for Q03 (CoreText). Test
// configuration only: widths are synthetic and easy to compute by hand.
//   size 10, font 0: most scalars 10 units, space 5, tab 20, wide (CJK,
//   Hangul, fullwidth, emoji) 20, zero-width marks and format controls 0.
//   font 1 ("bold"): 12 for narrow scalars.  font 2 ("wide"): 15.
//   Advances scale linearly with size (integer: base * size / 10).
//   Line metrics: ascent size*8/10, descent size*2/10, leading size/10 for
//   font 2, else 0.
#include "stub_metrics.h"

static bool zero_width(uint32_t c) {
    return c < 0x20 || (c >= 0x7F && c <= 0x9F) || (c >= 0x0300 && c <= 0x036F) ||
           (c >= 0x0591 && c <= 0x05BD) || (c >= 0x200B && c <= 0x200F) ||
           c == 0x2060 || c == 0xFEFF || (c >= 0xFE00 && c <= 0xFE0F) ||
           (c >= 0xE0000 && c <= 0xE01EF);
}

static bool wide(uint32_t c) {
    return (c >= 0x1100 && c <= 0x115F) || (c >= 0x2E80 && c <= 0xA4CF) ||
           (c >= 0xAC00 && c <= 0xD7A3) || (c >= 0xF900 && c <= 0xFAFF) ||
           (c >= 0xFF00 && c <= 0xFF60) || c >= 0x1F000;
}

static int32_t advance(void *ctx, uint32_t font, uint32_t size, uint32_t c) {
    StubMetrics *m = ctx;
    m->advance_calls++;
    int32_t base;
    if (c == 0x09) base = 20;
    else if (zero_width(c)) base = 0;
    else if (c == 0x20 || c == 0xA0 || c == 0x3000) base = c == 0x3000 ? 20 : 5;
    else if (wide(c)) base = 20;
    else base = font == 1 ? 12 : font == 2 ? 15 : 10;
    return (int32_t)((int64_t)base * size / 10);
}

static TsLineMetrics line(void *ctx, uint32_t font, uint32_t size) {
    StubMetrics *m = ctx;
    m->line_calls++;
    int32_t s = (int32_t)size;
    return (TsLineMetrics){s * 8 / 10, s * 2 / 10, font == 2 ? s / 10 : 0};
}

TsMetrics stub_metrics(StubMetrics *m) {
    m->advance_calls = m->line_calls = 0;
    return (TsMetrics){m, advance, line};
}
