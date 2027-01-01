// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "typesetting.h"
#include <CoreText/CoreText.h>

// Borrowed fonts, indexed by TsAttributes.font and integer point size.
// Resolver must return the same live, correctly sized font throughout layout.
typedef struct {
    void *context;
    CTFontRef (*get)(void *context, uint32_t font, uint32_t size);
} TsFonts;

// Scalar compatibility for U04-2 callers with valid fonts. For contextual
// shaping and cluster-safe wrapping use ct_layout below.
TsMetrics ct_metrics(const TsFonts *fonts);

typedef struct {
    TsLayout logical;
    // Absolute UTF-16 indices. Advance on first unit only, in 26.6.
    bool boundary[TS_TEXT_MAX + 1];
    int32_t advance[TS_TEXT_MAX];
    uint8_t level[TS_TEXT_MAX];
    // Visual order of logical cluster starts per line, including whitespace
    // and elided text, excluding X9 controls. End sentinel at line_count.
    uint32_t first[TS_LINE_MAX + 1], visual[TS_TEXT_MAX];
} CtLayout;

// Full layout of valid TsText. Heap-allocate the large output. Read with
// ts_line_at and ts_segment_at. Rebuild after edits. Discard on failure.
TsStatus ct_layout(CtLayout *out, const TsText *text, int32_t width, const TsFonts *fonts);
