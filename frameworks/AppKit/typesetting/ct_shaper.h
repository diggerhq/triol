// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "metrics.h"  // U04-2-2

// Caller-owned scratch, one per active layout. Fonts must outlive relayout.
// The raw advances and boundaries describe only the last prepared paragraph.
typedef struct {
    const TsFonts *fonts;
    uint32_t paragraphs, lines;
    bool boundary[TS_TEXT_MAX + 1];
    double raw[TS_TEXT_MAX];
    uint32_t glyph[TS_TEXT_MAX];
    double last_width;  // unrounded fitted advance, including hanging spaces
} TsCTShaper;

TsShaper ts_ct_shaper(TsCTShaper *, const TsFonts *);
