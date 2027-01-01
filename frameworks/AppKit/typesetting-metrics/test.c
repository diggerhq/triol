// SPDX-License-Identifier: Apache-2.0
#include "metrics.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// Reuse only U04-2's input helpers. Its original assertions run separately
// with the original synthetic font, whose units differ from real 26.6.
#define main original_main
#include "tests/run.c"
#undef main

static CtLayout result, repeat;
static CTFontRef cache[32];
static CTFontRef font(void *ctx, uint32_t id, uint32_t size) {
    if (id > 1 || size >= 32)
        return NULL;
    if (!cache[size])
        cache[size] = CTFontCreateWithName(CFSTR("DejaVuSans"), size, NULL);
    return cache[size];
}
static TsFonts fonts = {NULL, font};

#define REQUIRE(cond)                                                                              \
    do {                                                                                           \
        if (!(cond)) {                                                                             \
            fprintf(stderr, "FAIL %s at %d: %s\n", name, __LINE__, #cond);                         \
            exit(1);                                                                               \
        }                                                                                          \
    } while (0)

static int comparisons;
static double worst;
// Separate oracle using only CTLine typographic bounds, never glyph data.
static double reference(uint32_t start, uint32_t end, bool in_context) {
    // A range inside an Arabic word needs the surrounding characters for
    // joining. Standalone hard spans have no such context.
    uint32_t lo = in_context ? 0 : start;
    uint32_t hi = in_context ? text.length : end;
    CFStringRef s = CFStringCreateWithCharacters(NULL, text.units + lo, hi - lo);
    CFMutableAttributedStringRef a = CFAttributedStringCreateMutable(NULL, 0);
    CFAttributedStringReplaceString(a, CFRangeMake(0, 0), s);
    for (uint32_t i = lo, j; i < hi; i = j) {
        TsAttributes attr = text.attrs[ts_attrs_at(&text, i)];
        for (j = i + 1; j < hi && ts_attrs_at(&text, j) == ts_attrs_at(&text, i); j++)
            ;
        CFAttributedStringSetAttribute(a, CFRangeMake(i - lo, j - i), kCTFontAttributeName,
                                       font(NULL, attr.font, attr.size));
    }
    CTLineRef line;
    if (in_context) {
        CTTypesetterRef setter = CTTypesetterCreateWithAttributedString(a);
        line = CTTypesetterCreateLine(setter, CFRangeMake(start, end - start));
        CFRelease(setter);
    } else
        line = CTLineCreateWithAttributedString(a);
    double width = CTLineGetTypographicBounds(line, NULL, NULL, NULL);
    CFRelease(line);
    CFRelease(a);
    CFRelease(s);
    return width;
}

static void verify(const char *name, int width) {
    REQUIRE(ct_layout(&result, &text, width, &fonts) == TS_OK);
    TsLayout *l = &result.logical;
    uint32_t next = 0;
    for (uint32_t i = 0; i < l->line_count; i++) {
        TsLine ln;
        REQUIRE(ts_line_at(l, i, &ln));
        REQUIRE(ln.start == next);
        next += ln.length;
        REQUIRE(result.boundary[next]);
        REQUIRE(result.boundary[ln.elided_start] &&
                result.boundary[ln.elided_start + ln.elided_length]);
        for (uint32_t j = 0; j < ln.seg_count; j++) {
            TsSegment segment;
            REQUIRE(ts_segment_at(l, i, j, &segment));
            REQUIRE(result.boundary[segment.start] &&
                    result.boundary[segment.start + segment.length]);
        }
    }
    REQUIRE(next == text.length);
    for (uint32_t i = 0, j; i < text.length; i = j) {
        j = i;
        int32_t sum = 0;
        while (j < text.length && text.units[j] != '\n' && text.units[j] != '\r' &&
               text.units[j] != 0x2028) {
            sum += result.advance[j++];
        }
        if (j == i) {
            j++;
            continue;
        }
        double error = fabs(sum / 64.0 - reference(i, j, false));
        REQUIRE(error <= 1.0 / 64);
        if (error > worst)
            worst = error;
        comparisons++;
    }
}

// Check unadjusted advances for each U04-2 fitted range, including spaces
// and hidden text. Justification and inserted ellipses change display widths.
static void verify_replay(const char *name, int width) {
    verify(name, width);
    for (uint32_t i = 0; i < result.logical.line_count; i++) {
        TsLine line;
        REQUIRE(ts_line_at(&result.logical, i, &line));
        uint32_t end = line.start + line.length;
        while (end > line.start && (text.units[end - 1] == '\n' || text.units[end - 1] == '\r' ||
                                    text.units[end - 1] == 0x2028))
            end--;
        if (end == line.start)
            continue;
        int32_t sum = 0;
        for (uint32_t j = line.start; j < end; j++)
            sum += result.advance[j];
        double error = fabs(sum / 64.0 - reference(line.start, end, true));
        if (error > 1.0 / 64)
            fprintf(stderr, "%s [%u,%u) %.5f vs %.5f\n", name, line.start, end, sum / 64.,
                    reference(line.start, end, true));
        REQUIRE(error <= 1.0 / 64);
        if (error > worst)
            worst = error;
        comparisons++;
    }
}

static void replay(const char *path) {
    char name[128] = "layout.txt", buf[2048];
    FILE *f = fopen(path, "r");
    REQUIRE(f);
    int width = 0, vectors = 0, edits = 0;
    while (fgets(buf, sizeof buf, f)) {
        char *p = strchr(buf, ' ');
        unsigned a, b, c;
        uint16_t id;
        char16_t units[1024];
        if (sscanf(buf, "vector %127s", name) == 1) {
            ts_text_init(&text);
            vectors++;
        } else if (sscanf(buf, "width %u", &a) == 1)
            width = a * 64;
        else if (!strncmp(buf, "style ", 6)) {
            TsParagraphStyle style;
            REQUIRE(parse_style(p, &style));
            style.first_head_indent *= 64;
            style.head_indent *= 64;
            style.tail_indent *= 64;
            style.line_spacing *= 64;
            style.spacing_before *= 64;
            style.spacing_after *= 64;
            style.min_line_height *= 64;
            style.max_line_height *= 64;
            REQUIRE(ts_add_style(&text, style, &id) == TS_OK);
        } else if (sscanf(buf, "attr %u %u %u", &a, &b, &c) == 3) {
            REQUIRE(ts_add_attrs(&text, (TsAttributes){a, b, c}, &id) == TS_OK);
        } else if (sscanf(buf, "typing %u", &a) == 1)
            text.typing_attrs = a;
        else if (sscanf(buf, "text %u", &a) == 1) {
            unsigned n = unescape(quoted(p), units, 1024);
            REQUIRE(ts_replace(&text, (TsRange){text.length, 0}, units, n, a, NULL) == TS_OK);
        } else if (!strncmp(buf, "edit ", 5)) {
            verify_replay(name, width);
            edits++;
            if (sscanf(buf, "edit replace %u %u %u", &a, &b, &c) == 3) {
                unsigned n = unescape(quoted(p), units, 1024);
                REQUIRE(ts_replace(&text, (TsRange){a, b}, units, n, c, NULL) == TS_OK);
            } else {
                REQUIRE(sscanf(buf, "edit attrs %u %u %u", &a, &b, &c) == 3);
                REQUIRE(ts_set_attrs(&text, (TsRange){a, b}, c, NULL) == TS_OK);
            }
        } else if (!strncmp(buf, "end", 3))
            verify_replay(name, width);
    }
    fclose(f);
    REQUIRE(vectors == 19 && edits == 8);
    printf("U04-2 real-font replay %d vectors %d edits\n", vectors, edits);
}

#define SAMPLE(s, w) sample(name, s, sizeof(s) / sizeof(char16_t) - 1, w)
static void sample(const char *name, const char16_t *s, uint32_t n, int width) {
    ts_text_init(&text);
    text.styles[0].mode = TS_WRAP_CHAR;
    REQUIRE(ts_replace(&text, (TsRange){0, 0}, s, n, 0, NULL) == TS_OK);
    verify_replay(name, width);
}

int main(int argc, char **argv) {
    const char *name = "emoji-zwj";
    SAMPLE(u"👩‍💻x", 1);
    REQUIRE(result.logical.lines[0].length == 5 && result.advance[3] == 0);
    puts("PASS emoji-zwj");
    name = "bidi-line";
    SAMPLE(u"A אב B", 4096);
    uint32_t expected[] = {0, 1, 3, 2, 4, 5};
    REQUIRE(result.first[1] == 6 && !memcmp(result.visual, expected, sizeof expected));
    REQUIRE(result.level[2] == 1 && result.level[5] == 0);
    SAMPLE(u"A\u2028אב", 4096);
    REQUIRE(result.first[1] == 2 && result.first[2] == 4);
    REQUIRE(result.visual[2] == 3 && result.visual[3] == 2);
    puts("PASS bidi-line");
    name = "cr-crlf";
    SAMPLE(u"x\r\r\ny", 4096);
    REQUIRE(result.logical.para_count == 3 && result.logical.paras[1].length == 2);
    name = "bidi-wrapped";
    SAMPLE(u"אבגד", 17 * 64);
    REQUIRE(result.logical.line_count == 2);
    uint32_t wrapped[] = {1, 0, 3, 2};
    REQUIRE(result.first[1] == 2 && result.first[2] == 4 &&
            !memcmp(result.visual, wrapped, sizeof wrapped));
    name = "flag-wrap";
    SAMPLE(u"🇺🇸e\u0301", 1);
    REQUIRE(result.logical.lines[0].length == 4 && result.logical.lines[1].length == 2);
    for (int mode = TS_TRUNCATE_HEAD; mode <= TS_TRUNCATE_MIDDLE; mode++) {
        text.styles[0].mode = mode;
        verify(name, 18 * 64);
        REQUIRE(result.logical.lines[0].flags & TS_LINE_TRUNCATED);
    }
    name = "mixed";
    SAMPLE(u"AV مرحبا 👩‍💻 🇺🇸 e\u0301", 32 * 64);
    REQUIRE(result.logical.line_count > 1);
    REQUIRE(ct_layout(&repeat, &text, 32 * 64, &fonts) == TS_OK);
    REQUIRE(result.logical.line_count == repeat.logical.line_count);
    REQUIRE(!memcmp(result.visual, repeat.visual, sizeof result.visual));
    REQUIRE(!memcmp(result.first, repeat.first, sizeof result.first));
    REQUIRE(!memcmp(result.advance, repeat.advance, sizeof result.advance));
    for (uint32_t i = 0; i < result.logical.line_count; i++) {
        REQUIRE(result.logical.lines[i].start == repeat.logical.lines[i].start);
        REQUIRE(result.logical.lines[i].width == repeat.logical.lines[i].width);
    }
    printf("PASS mixed UTF-16 line starts");
    for (uint32_t i = 0; i < result.logical.line_count; i++)
        printf(" %u", result.logical.lines[i].start);
    puts("");
    name = "scalar-metrics";
    SAMPLE(u"A", 4096);
    TsMetrics m = ct_metrics(&fonts);
    REQUIRE(ts_layout(&layout, &text, 4096, m) == TS_OK);
    REQUIRE(layout.lines[0].width == result.advance[0]);
    TsLineMetrics lm = m.line(m.context, 0, 12);
    REQUIRE(lm.ascent == lround(64 * CTFontGetAscent(cache[12])));
    REQUIRE(lm.descent == lround(64 * CTFontGetDescent(cache[12])));
    REQUIRE(lm.leading == lround(64 * CTFontGetLeading(cache[12])));
    REQUIRE(layout.lines[0].height == lm.ascent + lm.descent + lm.leading);
    REQUIRE(argc == 2);
    replay(argv[1]);
    printf("CTLine comparisons %d max error %.8f pt\n", comparisons, worst);
    for (int i = 0; i < 32; i++)
        if (cache[i])
            CFRelease(cache[i]);
    return 0;
}
