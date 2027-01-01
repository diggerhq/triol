// SPDX-License-Identifier: Apache-2.0
#include "ct_shaper.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static TsText t;
static TsLayout live, fresh;
static TsCTShaper ctx, other;
static CTFontRef face;
static CTFontRef resolve(void *unused, uint32_t id, uint32_t size) {
    return id == 0 && size == 12 ? face : NULL;
}
static TsFonts fonts = {NULL, resolve};

#define CHECK(test) do { if (!(test)) { \
    fprintf(stderr, "FAIL %s at %d: %s\n", name, __LINE__, #test); exit(1); \
} } while (0)

static void sample(const char16_t *s) {
    const char *name = "input";
    uint32_t n = 0;
    while (s[n]) n++;
    ts_text_init(&t);
    t.styles[0].mode = TS_WRAP_CHAR;
    CHECK(ts_replace(&t, (TsRange){0, 0}, s, n, 0, NULL) == TS_OK);
}

static void full(TsLayout *out, TsCTShaper *state, int width) {
    const char *name = "layout";
    CHECK(ts_layout_shaped(out, &t, width, ct_metrics(&fonts),
                           ts_ct_shaper(state, &fonts)) == TS_OK);
}

static void sweep(const char *name, const char16_t *s, uint32_t length) {
    sample(s);
    full(&live, &ctx, 4096);
    int limit = live.lines[0].width + 1;
    for (int w = 1; w <= limit; w++) {
        full(&live, &ctx, w);
        CHECK(live.lines[0].length == length || live.lines[0].length == t.length);
        if (live.line_count > 1)
            CHECK(live.line_count == 2 && live.lines[1].start == length);
    }
    printf("PASS %s widths 1..%d (26.6)\n", name, limit);
}

static bool equal_layout(const TsLayout *a, const TsLayout *b) {
    return a->height == b->height && a->text_length == b->text_length &&
           a->para_count == b->para_count && a->line_count == b->line_count &&
           a->seg_count == b->seg_count &&
           !memcmp(a->paras, b->paras, a->para_count * sizeof(TsParagraph)) &&
           !memcmp(a->lines, b->lines, a->line_count * sizeof(TsLine)) &&
           !memcmp(a->segs, b->segs, a->seg_count * sizeof(TsSegment));
}

int main(void) {
    face = CTFontCreateWithName(CFSTR("DejaVuSans"), 12, NULL);
    const char *name = "joining-context";
    CHECK(face);
    sample(u"AV مرحبا 👩‍💻 🇺🇸 e\u0301");
    full(&live, &ctx, 32 * 64);
    uint32_t expected[] = {0, 4, 9, 15};
    CHECK(live.line_count == 4);
    for (int i = 0; i < 4; i++) CHECK(live.lines[i].start == expected[i]);
    int32_t adv[4];
    CHECK(live.shaper.line(&ctx, &t, (TsRange){0, t.length}, (TsRange){0, 4}, adv) == TS_OK);
    printf("range [0,4) %.5f pt\n", ctx.last_width);
    int32_t width = adv[0] + adv[1] + adv[2] + adv[3];
    printf("layout [0,4) %.5f pt\n", width / 64.0);
    CHECK(width == 1657 && live.lines[0].width == width);
    CHECK(width == lround(64 * ctx.last_width));
    puts("PASS joining-context starts 0 4 9 15");

    name = "edge-kern";
    sample(u"AV");
    full(&live, &ctx, 1);
    int32_t a = live.lines[0].width;
    CHECK(live.line_count == 2 && a == lround(64 * ctx.raw[0]));
    sample(u"A");
    full(&fresh, &other, 1);
    CHECK(a < fresh.lines[0].width);
    printf("PASS edge-kern A|V %d vs isolated A %d (26.6)\n", a, fresh.lines[0].width);

    name = "incremental-equality";
    sample(u"before\nAV مرحبا 👩‍💻 🇺🇸 e\u0301\nafter");
    full(&live, &ctx, 32 * 64);
    ctx.lines = ctx.paragraphs = 0;
    TsEdit edit;
    CHECK(ts_replace(&t, (TsRange){8, 1}, u"i", 1, 0, &edit) == TS_OK);
    CHECK(ts_relayout(&live, &t, edit) == TS_OK);
    full(&fresh, &other, 32 * 64);
    CHECK(equal_layout(&live, &fresh));
    CHECK(ctx.paragraphs == 1 && live.stats.reused == 2 && live.stats.units.start == 7);
    CHECK(ctx.lines == fresh.paras[1].line_count && ctx.lines < other.lines);
    printf("PASS edit identical to rebuild, %u of %u lines shaped, 2 paragraphs reused\n",
           ctx.lines, other.lines);
    sweep("emoji-zwj", u"👩‍💻x", 5);
    sweep("flag", u"🇺🇸x", 4);
    CFRelease(face);
    return 0;
}
