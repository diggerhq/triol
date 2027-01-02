// SPDX-License-Identifier: Apache-2.0
#include "metrics.h"
#include "unicode.h"
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <unicode/utf16.h>

static CTFontRef lookup(const TsFonts *f, uint32_t id, uint32_t size) {
    return f->get(f->context, id, size);
}

static TsLineMetrics vertical(void *ctx, uint32_t id, uint32_t size) {
    CTFontRef f = lookup(ctx, id, size);
    return (TsLineMetrics){lround(64 * CTFontGetAscent(f)), lround(64 * CTFontGetDescent(f)),
                           lround(64 * CTFontGetLeading(f))};
}

static CFMutableAttributedStringRef attributed(const char16_t *s, int n) {
    CFStringRef str = CFStringCreateWithCharacters(NULL, s, n);
    CFMutableAttributedStringRef a = CFAttributedStringCreateMutable(NULL, 0);
    CFAttributedStringReplaceString(a, CFRangeMake(0, 0), str);
    CFRelease(str);
    return a;
}

static int32_t scalar(void *ctx, uint32_t id, uint32_t size, uint32_t c) {
    char16_t s[2];
    int n = 0;
    U16_APPEND_UNSAFE(s, n, c);
    CFMutableAttributedStringRef a = attributed(s, n);
    CFAttributedStringSetAttribute(a, CFRangeMake(0, n), kCTFontAttributeName,
                                   lookup(ctx, id, size));
    CTLineRef line = CTLineCreateWithAttributedString(a);
    int32_t w = lround(64 * CTLineGetTypographicBounds(line, NULL, NULL, NULL));
    CFRelease(line);
    CFRelease(a);
    return w;
}

TsMetrics ct_metrics(const TsFonts *fonts) { return (TsMetrics){(void *)fonts, scalar, vertical}; }

typedef struct {
    TsText packed;
    const TsFonts *fonts;
    TsBreak breaks[TS_TEXT_MAX];
    uint32_t offset[TS_TEXT_MAX + 1];
    double width[TS_TEXT_MAX];
    bool glyph[TS_TEXT_MAX];
    CtLayout *out;
} Plan;

// Preserve context (kerning, joining and fallback) across the entire span.
// Q03 exposes absolute UTF-16 indices within this attributed string, even
// when glyphs arrive in RTL order.
static bool shape(Plan *p, const TsText *t, uint32_t start, uint32_t end) {
    CFMutableAttributedStringRef a = attributed(t->units + start, end - start);
    for (uint32_t i = start, j; i < end; i = j) {
        uint16_t index = ts_attrs_at(t, i);
        TsAttributes attr = t->attrs[index];
        for (j = i + 1; j < end && ts_attrs_at(t, j) == index; j++)
            ;
        CFAttributedStringSetAttribute(a, CFRangeMake(i - start, j - i), kCTFontAttributeName,
                                       lookup(p->fonts, attr.font, attr.size));
    }
    CTLineRef line = CTLineCreateWithAttributedString(a);
    CFRelease(a);
    if (!line)
        return false;
    CFArrayRef runs = CTLineGetGlyphRuns(line);
    for (CFIndex i = 0; i < CFArrayGetCount(runs); i++) {
        CTRunRef r = CFArrayGetValueAtIndex(runs, i);
        const CFIndex *idx = CTRunGetStringIndicesPtr(r);
        const CGSize *adv = CTRunGetAdvancesPtr(r);
        for (CFIndex j = 0; j < CTRunGetGlyphCount(r); j++) {
            if (idx[j] < 0 || idx[j] >= end - start) {
                CFRelease(line);
                return false;
            }
            uint32_t at = start + idx[j];
            p->width[at] += adv[j].width;
            p->glyph[at] = true;
        }
    }
    CFRelease(line);
    // A ligature can span multiple graphemes. Suppress internal breaks too.
    for (uint32_t i = start + 1; i < end; i++)
        if (!p->glyph[i])
            p->out->boundary[i] = false;
    return true;
}

static bool hard_unit(char16_t u) {
    TsBreakClass c = ts_break_class(u);
    return c == TS_LB_BK || c == TS_LB_CR || c == TS_LB_LF || c == TS_LB_NL;
}

// One BMP token per indivisible cluster. Separate token ranges preserve
// hanging/justified spaces. Keep hard separators literal for para_end.
enum { TOKEN = 0x4000, SPACE_TOKEN = TOKEN + TS_TEXT_MAX };
static TsStatus pack(Plan *p, const TsText *t) {
    CtLayout *out = p->out;
    TsText *q = &p->packed;
    *q = *t;
    q->length = q->run_count = 0;
    if (!ts_graphemes(t->units, t->length, out->boundary))
        return TS_INVALID;
    for (uint32_t i = 0, j; i < t->length; i = j) {
        if (hard_unit(t->units[i])) {
            j = i + 1;
            continue;
        }
        for (j = i + 1; j < t->length && !hard_unit(t->units[j]); j++)
            ;
        if (!shape(p, t, i, j))
            return TS_INVALID;
    }
    TsBreak original[TS_TEXT_MAX];
    ts_breaks(t->units, t->length, original);
    double total = 0;
    int32_t rounded = 0;
    for (uint32_t i = 0, j; i < t->length; i = j) {
        uint32_t k = q->length++;
        uint16_t a = ts_attrs_at(t, i);
        if (!q->run_count || q->runs[q->run_count - 1].attrs != a)
            q->runs[q->run_count++] = (TsRun){0, a};
        q->runs[q->run_count - 1].length++;
        p->offset[k] = i;
        p->breaks[k] = original[i];
        j = i;
        do {
            total += 64 * p->width[j++];
        } while (j < t->length && !out->boundary[j]);
        if (!isfinite(total) || total > INT32_MAX / 2 || total < 0)
            return TS_OVERFLOW;
        out->advance[i] = lround(total) - rounded;
        if (out->advance[i] < 0)
            return TS_INVALID;
        rounded += out->advance[i];
        char16_t c = t->units[i];
        if (hard_unit(c))
            q->units[k] = j - i == 2 ? 0x85 : c;
        else
            q->units[k] = (c == ' ' && j == i + 1 ? SPACE_TOKEN : TOKEN) + k;
    }
    p->offset[q->length] = t->length;
    return TS_OK;
}

static int32_t token_width(void *ctx, uint32_t id, uint32_t size, uint32_t c) {
    Plan *p = ctx;
    if (c == 0x2026)
        return scalar((void *)p->fonts, id, size, c);
    return p->out->advance[p->offset[(c - TOKEN) % TS_TEXT_MAX]];
}

static TsLineMetrics token_line(void *ctx, uint32_t id, uint32_t size) {
    Plan *p = ctx;
    return vertical((void *)p->fonts, id, size);
}

static void projected_breaks(const Plan *p, const char16_t *s, uint32_t n, TsBreak *out) {
    memcpy(out, p->breaks + (s - p->packed.units), n * sizeof(*out));
}

static TsBreakClass token_class(uint32_t c) {
    if (c >= TOKEN && c < SPACE_TOKEN + TS_TEXT_MAX)
        return c < SPACE_TOKEN ? TS_LB_AL : TS_LB_SP;
    return ts_break_class(c);
}

// Private instantiation of the pinned breaker. Only the two class/break
// queries are redirected. The ordinary layout.c remains separately linkable.
#define ts_break_class token_class
#define ts_breaks(s, n, out) projected_breaks(L->metrics.context, s, n, out)
#define ts_layout packed_layout
#define ts_relayout packed_relayout
#define ts_line_at packed_line_at
#define ts_segment_at packed_segment_at
#define ts_line_for_offset packed_line_for_offset
#include "layout.c"
#undef ts_break_class
#undef ts_breaks
#undef ts_layout
#undef ts_relayout
#undef ts_line_at
#undef ts_segment_at
#undef ts_line_for_offset

static void expand(const uint32_t *map, uint32_t *start, uint32_t *length) {
    *length = map[*start + *length] - map[*start];
    *start = map[*start] - map[0];
}

static void unpack(Plan *p) {
    TsLayout *l = &p->out->logical;
    l->text_length = l->stats.units.length = p->offset[p->packed.length];
    for (uint32_t i = 0; i < l->para_count; i++) {
        TsParagraph *para = &l->paras[i];
        const uint32_t *map = p->offset + para->start;
        for (uint32_t j = 0; j < para->line_count; j++) {
            TsLine *ln = &l->lines[para->line_first + j];
            expand(map, &ln->start, &ln->length);
            expand(map, &ln->elided_start, &ln->elided_length);
            for (uint32_t k = 0; k < ln->seg_count; k++) {
                TsSegment *seg = &l->segs[ln->seg_first + k];
                expand(map, &seg->start, &seg->length);
            }
        }
        expand(p->offset, &para->start, &para->length);
    }
}

// Resolve once per paragraph, then apply L1/L2 separately to each fitted
// line. A visual cluster owns all its scalars, including nonspacing marks.
static bool visual_order(CtLayout *out, const TsText *t) {
    TsLayout *l = &out->logical;
    Bidi b;
    uint32_t cp[TS_TEXT_MAX], unit[TS_TEXT_MAX + 1], cluster[TS_TEXT_MAX];
    bool seen[TS_TEXT_MAX] = {0};
    uint32_t used = 0;
    for (uint32_t i = 0; i < l->para_count; i++) {
        TsParagraph *para = &l->paras[i];
        uint32_t pos = para->start, end = pos + para->length, head = pos;
        int n = 0;
        while (pos < end) {
            unit[n] = pos;
            if (out->boundary[pos])
                head = pos;
            cluster[n] = head;
            U16_NEXT(t->units, pos, end, cp[n]);
            n++;
        }
        unit[n] = end;
        if (n && !ts_bidi_resolve(&b, cp, n, FRIBIDI_PAR_ON))
            return false;
        int next = 0;
        for (uint32_t j = 0; j < para->line_count; j++) {
            uint32_t index = para->line_first + j;
            out->first[index] = used;
            int from = next;
            uint32_t limit = unit[from] + l->lines[index].length;
            while (next < n && unit[next] < limit)
                next++;
            if (next == from)
                continue;
            if (!ts_bidi_reorder(&b, from, next - from))
                return false;
            for (int k = from; k < next; k++) {
                for (uint32_t u = unit[k]; u < unit[k + 1]; u++)
                    out->level[u] = b.level[k];
                int logical = b.order[k];
                uint32_t at = cluster[logical];
                if (!seen[at] && !FRIBIDI_IS_EXPLICIT_OR_BN(b.type[logical])) {
                    out->visual[used++] = at;
                    seen[at] = true;
                }
            }
        }
    }
    out->first[l->line_count] = used;
    return true;
}

TsStatus ct_layout(CtLayout *out, const TsText *t, int32_t width, const TsFonts *fonts) {
    if (!out || !t || !fonts || !fonts->get || width <= 0 || width > INT32_MAX / 2 ||
        t->length > TS_TEXT_MAX || t->attr_count > TS_ATTR_MAX || t->run_count > TS_RUN_MAX ||
        t->style_count > TS_STYLE_MAX)
        return TS_INVALID;
    for (uint32_t i = 0; i < t->attr_count; i++) {
        TsAttributes a = t->attrs[i];
        if (!a.size || a.size > 4096 || !lookup(fonts, a.font, a.size))
            return TS_INVALID;
    }
    memset(out, 0, sizeof *out);
    Plan *p = calloc(1, sizeof *p);
    if (!p)
        return TS_OVERFLOW;
    p->fonts = fonts;
    p->out = out;
    TsStatus status = pack(p, t);
    if (status == TS_OK) {
        status = packed_layout(&out->logical, &p->packed, width,
                               (TsMetrics){p, token_width, token_line});
        out->logical.metrics = (TsMetrics){0};
    }
    if (status == TS_OK) {
        unpack(p);
        if (!visual_order(out, t))
            status = TS_INVALID;
    }
    free(p);
    return status;
}
