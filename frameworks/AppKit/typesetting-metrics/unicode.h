// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "typesetting.h"
#include <fribidi.h>

typedef struct {
    FriBidiCharType type[TS_TEXT_MAX];
    FriBidiLevel level[TS_TEXT_MAX];
    FriBidiStrIndex order[TS_TEXT_MAX];
    FriBidiParType base;
    int count;
} Bidi;

// Boundaries are UTF-16 offsets. Bidi indices are scalar offsets.
bool ts_graphemes(const char16_t *s, int n, bool *boundary);
bool ts_bidi_resolve(Bidi *b, const uint32_t *s, int n, FriBidiParType base);
bool ts_bidi_reorder(Bidi *b, int start, int count);
