// SPDX-License-Identifier: Apache-2.0
#include "unicode.h"
#include <string.h>
#include <unicode/ubrk.h>

bool ts_graphemes(const char16_t *s, int n, bool *boundary) {
    if (n < 0 || n > TS_TEXT_MAX)
        return false;
    UErrorCode err = U_ZERO_ERROR;
    UBreakIterator *it = ubrk_open(UBRK_CHARACTER, "root", s, n, &err);
    if (U_FAILURE(err))
        return false;
    memset(boundary, 0, (n + 1) * sizeof(*boundary));
    for (int i = ubrk_first(it); i != UBRK_DONE; i = ubrk_next(it))
        boundary[i] = true;
    ubrk_close(it);
    return true;
}

bool ts_bidi_resolve(Bidi *b, const uint32_t *s, int n, FriBidiParType base) {
    FriBidiBracketType brackets[TS_TEXT_MAX];
    if (n <= 0 || n > TS_TEXT_MAX)
        return false;
    b->base = base;
    b->count = n;
    fribidi_get_bidi_types(s, n, b->type);
    fribidi_get_bracket_types(s, n, b->type, brackets);
    return fribidi_get_par_embedding_levels_ex(b->type, brackets, n, &b->base, b->level) != 0;
}

bool ts_bidi_reorder(Bidi *b, int start, int count) {
    if (start < 0 || count <= 0 || start > b->count - count)
        return false;
    for (int i = start; i < start + count; i++)
        b->order[i] = i;
    return fribidi_reorder_line(0, b->type, count, start, b->base, b->level, NULL, b->order) != 0;
}
