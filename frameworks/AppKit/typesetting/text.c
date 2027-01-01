// SPDX-License-Identifier: Apache-2.0
// Attributed text storage: UTF-16 units plus run-length attribute runs.
#include "typesetting.h"
#include <string.h>

static bool lead(char16_t u) { return u >= 0xD800 && u <= 0xDBFF; }
static bool trail(char16_t u) { return u >= 0xDC00 && u <= 0xDFFF; }

TsStatus ts_text_init(TsText *t) {
    memset(t, 0, sizeof *t);
    // Attribute set 0 and style 0 always exist so empty text has a style.
    t->styles[0] = (TsParagraphStyle){0};
    t->style_count = 1;
    t->attrs[0] = (TsAttributes){0, 12, 0};
    t->attr_count = 1;
    return TS_OK;
}

TsStatus ts_add_style(TsText *t, TsParagraphStyle s, uint16_t *id) {
    if (s.alignment > TS_ALIGN_NATURAL || s.mode > TS_TRUNCATE_MIDDLE)
        return TS_INVALID;
    if (t->style_count >= TS_STYLE_MAX) return TS_OVERFLOW;
    t->styles[t->style_count] = s;
    *id = (uint16_t)t->style_count++;
    return TS_OK;
}

TsStatus ts_add_attrs(TsText *t, TsAttributes a, uint16_t *id) {
    if (a.style >= t->style_count) return TS_INVALID;
    if (t->attr_count >= TS_ATTR_MAX) return TS_OVERFLOW;
    t->attrs[t->attr_count] = a;
    *id = (uint16_t)t->attr_count++;
    return TS_OK;
}

uint16_t ts_attrs_at(const TsText *t, uint32_t offset) {
    if (t->length == 0) return t->typing_attrs;
    if (offset >= t->length) offset = t->length - 1;
    uint32_t pos = 0;
    for (uint32_t i = 0; i < t->run_count; i++) {
        pos += t->runs[i].length;
        if (offset < pos) return t->runs[i].attrs;
    }
    return t->typing_attrs;  // unreachable while runs cover the text
}

static bool range_ok(const TsText *t, TsRange r) {
    if (r.start > t->length || r.length > t->length - r.start) return false;
    uint32_t end = r.start + r.length;
    // Neither end may split a surrogate pair.
    if (r.start > 0 && r.start < t->length && trail(t->units[r.start]) &&
        lead(t->units[r.start - 1])) return false;
    if (end > 0 && end < t->length && trail(t->units[end]) && lead(t->units[end - 1]))
        return false;
    return true;
}

// Rebuild runs so that [start, start+old) becomes `count` units of `attrs`.
static TsStatus splice_runs(TsText *t, uint32_t start, uint32_t old, uint32_t count,
                            uint16_t attrs) {
    TsRun out[TS_RUN_MAX + 3];
    uint32_t n = 0, pos = 0, end = start + old;
    bool placed = false;
#define PUSH(len, at)                                                   \
    do {                                                                \
        if ((len) == 0) break;                                          \
        if (n > 0 && out[n - 1].attrs == (at)) { out[n - 1].length += (len); break; } \
        if (n >= TS_RUN_MAX + 3) return TS_OVERFLOW;                    \
        out[n++] = (TsRun){(len), (at)};                                \
    } while (0)
    for (uint32_t i = 0; i < t->run_count; i++) {
        uint32_t rs = pos, re = pos + t->runs[i].length;
        pos = re;
        if (rs < start) PUSH((re < start ? re : start) - rs, t->runs[i].attrs);
        if (!placed && re > start) { PUSH(count, attrs); placed = true; }
        if (re > end) PUSH(re - (rs > end ? rs : end), t->runs[i].attrs);
    }
    if (!placed) PUSH(count, attrs);
#undef PUSH
    if (n > TS_RUN_MAX) return TS_OVERFLOW;
    memcpy(t->runs, out, n * sizeof out[0]);
    t->run_count = n;
    return TS_OK;
}

TsStatus ts_replace(TsText *t, TsRange r, const char16_t *u, uint32_t count,
                    uint16_t attrs, TsEdit *edit) {
    if (!range_ok(t, r) || attrs >= t->attr_count || (count && !u)) return TS_INVALID;
    for (uint32_t i = 0; i < count; i++) {
        if (lead(u[i]) && !(i + 1 < count && trail(u[i + 1]))) return TS_INVALID;
        if (trail(u[i]) && !(i > 0 && lead(u[i - 1]))) return TS_INVALID;
    }
    if (count > r.length && count - r.length > TS_TEXT_MAX - t->length) return TS_OVERFLOW;
    TsRun saved[TS_RUN_MAX];
    uint32_t saved_count = t->run_count;
    memcpy(saved, t->runs, saved_count * sizeof saved[0]);
    TsStatus s = splice_runs(t, r.start, r.length, count, attrs);
    if (s != TS_OK) {
        memcpy(t->runs, saved, saved_count * sizeof saved[0]);
        t->run_count = saved_count;
        return s;
    }
    uint32_t end = r.start + r.length;
    memmove(t->units + r.start + count, t->units + end, (t->length - end) * sizeof(char16_t));
    if (count) memcpy(t->units + r.start, u, count * sizeof(char16_t));
    t->length = t->length - r.length + count;
    if (t->length == 0) t->typing_attrs = attrs;
    if (edit) *edit = (TsEdit){r, count};
    return TS_OK;
}

TsStatus ts_set_attrs(TsText *t, TsRange r, uint16_t attrs, TsEdit *edit) {
    if (!range_ok(t, r) || attrs >= t->attr_count) return TS_INVALID;
    if (r.length == 0) {
        if (t->length == 0) t->typing_attrs = attrs;
        if (edit) *edit = (TsEdit){r, 0};
        return TS_OK;
    }
    TsRun saved[TS_RUN_MAX];
    uint32_t saved_count = t->run_count;
    memcpy(saved, t->runs, saved_count * sizeof saved[0]);
    TsStatus s = splice_runs(t, r.start, r.length, r.length, attrs);
    if (s != TS_OK) {
        memcpy(t->runs, saved, saved_count * sizeof saved[0]);
        t->run_count = saved_count;
        return s;
    }
    if (edit) *edit = (TsEdit){r, r.length};
    return TS_OK;
}
