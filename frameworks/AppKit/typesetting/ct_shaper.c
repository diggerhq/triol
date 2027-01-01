// SPDX-License-Identifier: Apache-2.0
#include "ct_shaper.h"
#include "unicode.h"
#include <math.h>
#include <string.h>

static bool separator(char16_t c) {
    TsBreakClass k = ts_break_class(c);
    return k == TS_LB_CR || k == TS_LB_LF || k == TS_LB_BK || k == TS_LB_NL;
}

// Q03 passes the full string and item offset to HarfBuzz. Only the item
// produces glyphs. Never pass a zero-length range (Q03 means "to end").
static CTLineRef shape_range(const TsCTShaper *ctx, const TsText *t, TsRange context,
                             TsRange item) {
    CFStringRef str = CFStringCreateWithCharacters(NULL, t->units + context.start, context.length);
    CFMutableAttributedStringRef a = CFAttributedStringCreateMutable(NULL, 0);
    CFAttributedStringReplaceString(a, CFRangeMake(0, 0), str);
    CFRelease(str);
    for (uint32_t i = context.start, end = i + context.length, j; i < end; i = j) {
        uint16_t id = ts_attrs_at(t, i);
        for (j = i + 1; j < end && ts_attrs_at(t, j) == id; j++) {}
        TsAttributes attr = t->attrs[id];
        CTFontRef font = ctx->fonts->get(ctx->fonts->context, attr.font, attr.size);
        if (!font) {
            CFRelease(a);
            return NULL;
        }
        CFAttributedStringSetAttribute(a, CFRangeMake(i - context.start, j - i),
                                       kCTFontAttributeName, font);
    }
    CTTypesetterRef setter = CTTypesetterCreateWithAttributedString(a);
    CTLineRef line = CTTypesetterCreateLine(setter, CFRangeMake(item.start - context.start,
                                                               item.length));
    CFRelease(setter);
    CFRelease(a);
    return line;
}

// Store by logical index even when the runs arrive in visual order.
// Zero means no glyph. Multiple glyphs at one index are not a simple pair.
static bool collect(CTLineRef line, uint32_t offset, uint32_t n, double *raw, uint32_t *glyph) {
    if (!line) return false;
    CFArrayRef runs = CTLineGetGlyphRuns(line);
    bool ok = true;
    for (CFIndex i = 0; ok && i < CFArrayGetCount(runs); i++) {
        CTRunRef run = CFArrayGetValueAtIndex(runs, i);
        const CFIndex *index = CTRunGetStringIndicesPtr(run);
        const CGSize *adv = CTRunGetAdvancesPtr(run);
        const CGGlyph *ids = CTRunGetGlyphsPtr(run);
        for (CFIndex j = 0; j < CTRunGetGlyphCount(run); j++) {
            if (index[j] < offset || index[j] >= offset + n) {
                ok = false;
                break;
            }
            uint32_t k = index[j] - offset;
            raw[k] += adv[j].width;
            glyph[k] = glyph[k] ? UINT32_MAX : 1u + ids[j];
        }
    }
    CFRelease(line);
    return ok;
}

// Round cumulative positions, so fractional advances do not drift.
static TsStatus quantize(const bool *boundary, const double *raw, uint32_t n, int32_t *adv) {
    double total = 0;
    int32_t previous = 0;
    memset(adv, 0, n * sizeof(*adv));
    for (uint32_t i = 0, j; i < n; i = j) {
        j = i;
        do total += 64 * raw[j++]; while (j < n && !boundary[j]);
        if (!isfinite(total) || total < 0 || total > INT32_MAX / 2) return TS_OVERFLOW;
        int32_t rounded = lround(total);
        adv[i] = rounded - previous;
        previous = rounded;
    }
    return TS_OK;
}

static TsStatus prepare_ct(void *opaque, const TsText *t, TsRange para, bool *starts, int32_t *adv) {
    TsCTShaper *ctx = opaque;
    ctx->paragraphs++;
    const char16_t *u = t->units + para.start;
    if (!ts_graphemes(u, para.length, starts)) return TS_INVALID;
    memset(ctx->raw, 0, para.length * sizeof(*ctx->raw));
    memset(ctx->glyph, 0, para.length * sizeof(*ctx->glyph));
    for (uint32_t i = 0, j; i < para.length; i = j) {
        j = i + 1;
        if (separator(u[i])) continue;
        while (j < para.length && !separator(u[j])) j++;
        TsRange span = {para.start + i, j - i};
        if (!collect(shape_range(ctx, t, span, span), 0, span.length,
                     ctx->raw + i, ctx->glyph + i)) return TS_INVALID;
        // Do not cut a ligature spanning multiple ICU graphemes.
        for (uint32_t k = i + 1; k < j; k++)
            if (!ctx->glyph[k]) starts[k] = false;
    }
    memcpy(ctx->boundary, starts, (para.length + 1) * sizeof(*starts));
    return quantize(starts, ctx->raw, para.length, adv);
}

static TsStatus line_ct(void *opaque, const TsText *t, TsRange para, TsRange line, int32_t *adv) {
    TsCTShaper *ctx = opaque;
    ctx->lines++;
    ctx->last_width = 0;
    uint32_t first = line.start - para.start;
    while (line.length && separator(t->units[line.start + line.length - 1])) line.length--;
    if (!line.length) return TS_OK;
    double raw[TS_TEXT_MAX];
    uint32_t glyph[TS_TEXT_MAX];
    memset(raw, 0, line.length * sizeof(*raw));
    memset(glyph, 0, line.length * sizeof(*glyph));
    TsRange context = para;
    if (!collect(shape_range(ctx, t, context, line), line.start - context.start,
                 line.length, raw, glyph)) return TS_INVALID;
    // HarfBuzz uses surrounding text for joining, but positions only the
    // emitted glyphs. Restore the span's pair adjustment at either edge
    // when it is the same glyph. Do not overwrite a changed joining form.
    uint32_t last = line.length - 1;
    while (last && !ctx->boundary[first + last]) last--;
    for (uint32_t i = 0; i < line.length; i++) {
        if ((i == 0 || i == last) && glyph[i] && glyph[i] != UINT32_MAX &&
            glyph[i] == ctx->glyph[first + i])
            raw[i] = ctx->raw[first + i];
        ctx->last_width += raw[i];
    }
    return quantize(ctx->boundary + first, raw, line.length, adv);
}

TsShaper ts_ct_shaper(TsCTShaper *ctx, const TsFonts *fonts) {
    ctx->fonts = fonts;
    ctx->paragraphs = ctx->lines = 0;
    return (TsShaper){ctx, prepare_ct, line_ct};
}
