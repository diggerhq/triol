/* Q03 unit tests for the Tirol CoreText API surface outside the corpus comparison.
 * Original code. Each test has a positive case and a negative control.
 *   ct_unit            run all tests (TIROL_CT_FONT_PATH must hold the test fonts)
 *   ct_unit --trap N   call unsupported entry point N; it must trap */
#include <CoreFoundation/CoreFoundation.h>
#include <CoreGraphics/CoreGraphics.h>
#include <CoreText/CoreText.h>

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int fails, passes;
#define CHECK(cond, ...)                                  \
  do {                                                    \
    if (cond) passes++;                                   \
    else {                                                \
      fails++;                                            \
      printf("FAIL %s:%d: ", __FILE__, __LINE__);         \
      printf(__VA_ARGS__);                                \
      printf("\n");                                       \
    }                                                     \
  } while (0)

static CFStringRef S(const char *s) { return CFStringCreateWithCString(NULL, s, kCFStringEncodingUTF8); }

static int ps_is(CTFontRef f, const char *want) {
  char b[256];
  CFStringRef ps = CTFontCopyPostScriptName(f);
  CFStringGetCString(ps, b, sizeof b, kCFStringEncodingUTF8);
  CFRelease(ps);
  return !strcmp(b, want);
}

static CTFontRef font(const char *name, double size) {
  CFStringRef n = S(name);
  CTFontRef f = CTFontCreateWithName(n, size, NULL);
  CFRelease(n);
  return f;
}

static CFAttributedStringRef astr(const char *text, CTFontRef f) {
  CFStringRef s = S(text);
  const void *k[] = {kCTFontAttributeName}, *v[] = {f};
  CFDictionaryRef a = CFDictionaryCreate(NULL, k, v, 1, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  CFAttributedStringRef as = CFAttributedStringCreate(NULL, s, a);
  CFRelease(a);
  CFRelease(s);
  return as;
}

static void test_aliases(void) {
  static const char *const map[][2] = {
      {"Helvetica", "LiberationSans"},       {"Arial", "LiberationSans"},          {"Times New Roman", "LiberationSerif"},
      {"Courier", "LiberationMono"},         {"Menlo", "LiberationMono"},          {".AppleSystemUIFont", "Inter-Regular"},
      {"Geeza Pro", "NotoSansArabic-Regular"}, {"PingFang SC", "NotoSansSC-Regular"}, {"NotoSans-Regular", "NotoSans-Regular"},
      {"Noto Sans", "NotoSans-Regular"},
  };
  for (size_t i = 0; i < sizeof map / sizeof map[0]; i++) {
    CTFontRef f = font(map[i][0], 12);
    CHECK(f && ps_is(f, map[i][1]), "alias %s -> %s", map[i][0], map[i][1]);
    if (f) CFRelease(f);
  }
  /* Negative: an unknown name must not silently become the wrong named face; it gets the default. */
  CTFontRef f = font("No Such Font 123", 12);
  CHECK(f && ps_is(f, "LiberationSans"), "unknown name falls back to the default face");
  CHECK(f && !ps_is(f, "No Such Font 123"), "unknown name is not echoed as a PostScript name");
  if (f) CFRelease(f);
  /* Metric compatibility: Liberation Sans advances are Arial's/Helvetica's widths (2048 upem). */
  CTFontRef h = font("Helvetica", 2048);
  UniChar c[] = {'H', 'i'};
  CGGlyph g[2];
  CGSize adv[2];
  CHECK(CTFontGetGlyphsForCharacters(h, c, g, 2), "glyphs for Hi");
  CTFontGetAdvancesForGlyphs(h, kCTFontOrientationHorizontal, g, adv, 2);
  CHECK(fabs(adv[0].width - 1479) < 0.5 && fabs(adv[1].width - 455) < 0.5, "Helvetica-metric advances H=%g i=%g",
        adv[0].width, adv[1].width);
  CFRelease(h);
}

static void test_metrics_and_glyphs(void) {
  CTFontRef f = font("NotoSans-Regular", 10);
  CHECK(CTFontGetUnitsPerEm(f) == 1000, "upem");
  CHECK(fabs(CTFontGetAscent(f) - 10.69) < 1e-6 && fabs(CTFontGetDescent(f) - 2.93) < 1e-6, "ascent %g descent %g",
        CTFontGetAscent(f), CTFontGetDescent(f));
  CHECK(fabs(CTFontGetSize(f) - 10) < 1e-9, "size");
  UniChar ch[] = {'A', 0x05D0};
  CGGlyph g[2] = {1, 1};
  CHECK(!CTFontGetGlyphsForCharacters(f, ch, g, 2), "NotoSans lacks Hebrew: returns false");
  CHECK(g[0] != 0 && g[1] == 0, "A mapped, alef is glyph 0");
  /* Fallback for a string the font cannot render. */
  CFStringRef heb = S("\xd7\xa9\xd7\x9c\xd7\x95\xd7\x9d");
  CTFontRef fb = CTFontCreateForString(f, heb, CFRangeMake(0, 4));
  CHECK(ps_is(fb, "NotoSansHebrew-Regular"), "CTFontCreateForString picks the Hebrew face");
  CFRelease(fb);
  CFRelease(heb);
  CFStringRef lat = S("abc");
  fb = CTFontCreateForString(f, lat, CFRangeMake(0, 3));
  CHECK(ps_is(fb, "NotoSans-Regular"), "CTFontCreateForString keeps a font that covers the string");
  CFRelease(fb);
  CFRelease(lat);
  /* Outline path of 'O' is two closed contours inside the glyph bounds. */
  CGPathRef p = CTFontCreatePathForGlyph(f, g[0], NULL);
  CHECK(p && !CGPathIsEmpty(p), "outline of A");
  CGRect bb = CGPathGetBoundingBox(p), br;
  CTFontGetBoundingRectsForGlyphs(f, kCTFontOrientationHorizontal, g, &br, 1);
  CHECK(fabs(bb.origin.x - br.origin.x) < 0.02 && fabs(bb.size.height - br.size.height) < 0.02,
        "path bounds match glyph bounds (%g,%g %gx%g vs %g,%g %gx%g)", bb.origin.x, bb.origin.y, bb.size.width,
        bb.size.height, br.origin.x, br.origin.y, br.size.width, br.size.height);
  CGPathRelease(p);
  UniChar sp = ' ';
  CGGlyph gs;
  CTFontGetGlyphsForCharacters(f, &sp, &gs, 1);
  p = CTFontCreatePathForGlyph(f, gs, NULL);
  CHECK(!p || CGPathIsEmpty(p), "space has no outline");
  if (p) CGPathRelease(p);
  CFRelease(f);
}

static void test_descriptor(void) {
  CTFontDescriptorRef d = CTFontDescriptorCreateWithNameAndSize(S("Arial"), 18);
  CTFontRef f = CTFontCreateWithFontDescriptor(d, 0, NULL);
  CHECK(ps_is(f, "LiberationSans") && fabs(CTFontGetSize(f) - 18) < 1e-9, "descriptor name+size");
  CFTypeRef sz = CTFontDescriptorCopyAttribute(d, kCTFontSizeAttribute);
  double v = 0;
  CHECK(sz && CFNumberGetValue(sz, kCFNumberDoubleType, &v) && v == 18, "size attribute");
  CHECK(CTFontDescriptorCopyAttribute(d, kCTFontCascadeListAttribute) == NULL, "absent attribute is NULL");
  CFRelease(f);
  CFRelease(d);
  CFArrayRef names = CTFontManagerCopyAvailablePostScriptNames();
  CHECK(CFArrayGetCount(names) == 10, "10 test faces available, got %ld", (long)CFArrayGetCount(names));
  CFRelease(names);
}

static void test_line_api(void) {
  CTFontRef f = font("LiberationMono", 10); /* monospaced: every glyph has the same advance */
  UniChar ca = 'a';
  CGGlyph ga;
  CGSize sa;
  CTFontGetGlyphsForCharacters(f, &ca, &ga, 1);
  CTFontGetAdvancesForGlyphs(f, kCTFontOrientationHorizontal, &ga, &sa, 1);
  const double cw = sa.width; /* 1229/2048 em */
  CHECK(fabs(cw - 12290.0 / 2048) < 1e-9, "mono advance %g", cw);
  CFAttributedStringRef as = astr("ab cd  ", f);
  CTLineRef l = CTLineCreateWithAttributedString(as);
  CGFloat a, d, lead;
  double w = CTLineGetTypographicBounds(l, &a, &d, &lead);
  CHECK(fabs(w - 7 * cw) < 1e-6, "width %g", w);
  CHECK(fabs(CTLineGetTrailingWhitespaceWidth(l) - 2 * cw) < 1e-6, "trailing ws %g", CTLineGetTrailingWhitespaceWidth(l));
  CHECK(fabs(CTLineGetOffsetForStringIndex(l, 3, NULL) - 3 * cw) < 1e-6, "offset of index 3");
  CHECK(CTLineGetStringIndexForPosition(l, CGPointMake(19, 0)) == 3, "index at x=19");
  CHECK(CTLineGetStringIndexForPosition(l, CGPointMake(22, 0)) == 4, "index at x=22 (right half)");
  CHECK(fabs(CTLineGetPenOffsetForFlush(l, 0.5, 100) - (100 - 5 * cw) / 2) < 1e-6, "centre flush ignores trailing ws");
  CGContextRef ctx = TirolStubCGContextCreateRecording();
  CGContextSetTextPosition(ctx, 10, 20);
  CTLineDraw(l, ctx);
  const TirolStubCGRecord *r = TirolStubCGContextGetRecord(ctx);
  CHECK(r->fills >= 4 && r->bounds.origin.x >= 10 && r->bounds.origin.x < 12, "draw fills %zu at x %g", r->fills,
        r->bounds.origin.x);
  CGContextRelease(ctx);
  CFRelease(l);
  CFRelease(as);

  /* Typesetter: greedy breaks at spaces. "aaa bbb ccc" at 6 pt/char in 45 pt -> "aaa bbb " (7 visible chars = 42 pt). */
  as = astr("aaa bbb ccc", f);
  CTTypesetterRef ts = CTTypesetterCreateWithAttributedString(as);
  CHECK(CTTypesetterSuggestLineBreak(ts, 0, 45) == 8, "line break at 8, got %ld", (long)CTTypesetterSuggestLineBreak(ts, 0, 45));
  CHECK(CTTypesetterSuggestLineBreak(ts, 0, 41) == 4, "narrower: break at 4");
  CHECK(CTTypesetterSuggestLineBreak(ts, 0, 10) == 1, "too narrow for a word: cluster break 1, got %ld",
        (long)CTTypesetterSuggestLineBreak(ts, 0, 10));
  CFRelease(ts);

  /* Framesetter in a rect: 3 lines of 12 pt (ascent+descent of LiberationMono 10 = 11.33) fit in 36 pt. */
  CTFramesetterRef fs = CTFramesetterCreateWithAttributedString(as);
  CGPathRef path = CGPathCreateWithRect(CGRectMake(0, 0, 41, 36), NULL);
  CTFrameRef fr = CTFramesetterCreateFrame(fs, CFRangeMake(0, 0), path, NULL);
  CHECK(CFArrayGetCount(CTFrameGetLines(fr)) == 3, "3 lines, got %ld", (long)CFArrayGetCount(CTFrameGetLines(fr)));
  CGPoint o[3];
  CTFrameGetLineOrigins(fr, CFRangeMake(0, 0), o);
  CHECK(o[0].y > o[1].y && o[1].y > o[2].y, "origins go down");
  CHECK(CTFrameGetVisibleStringRange(fr).length == 11, "all text visible");
  CFRelease(fr);
  CGPathRelease(path);
  path = CGPathCreateWithRect(CGRectMake(0, 0, 41, 20), NULL);
  fr = CTFramesetterCreateFrame(fs, CFRangeMake(0, 0), path, NULL);
  CHECK(CFArrayGetCount(CTFrameGetLines(fr)) == 1 && CTFrameGetVisibleStringRange(fr).length == 4,
        "short frame: 1 line visible, rest clipped");
  CFRelease(fr);
  CGPathRelease(path);
  CFRange fit;
  CGSize sz = CTFramesetterSuggestFrameSizeWithConstraints(fs, CFRangeMake(0, 0), NULL, CGSizeMake(1000, 0), &fit);
  CHECK(sz.width == ceil(11 * cw) && fit.length == 11, "suggest size %gx%g", sz.width, sz.height);
  CFRelease(fs);
  CFRelease(as);
  CFRelease(f);
}

static void test_bidi_runs(void) {
  /* Pure RTL with a number: digits stay left-to-right inside the RTL line. */
  CTFontRef f = font("NotoSansArabic-Regular", 12);
  CFAttributedStringRef as = astr("\xd8\xb3\xd9\x86\xd8\xa9 2027", f);
  CTLineRef l = CTLineCreateWithAttributedString(as);
  CFArrayRef runs = CTLineGetGlyphRuns(l);
  CHECK(CFArrayGetCount(runs) == 2, "two runs, got %ld", (long)CFArrayGetCount(runs));
  if (CFArrayGetCount(runs) == 2) {
    CTRunRef r0 = CFArrayGetValueAtIndex(runs, 0), r1 = CFArrayGetValueAtIndex(runs, 1);
    CHECK(!(CTRunGetStatus(r0) & kCTRunStatusRightToLeft) && CTRunGetStringRange(r0).location == 4,
          "visual first run is the LTR number");
    CHECK(CTRunGetStatus(r1) & kCTRunStatusRightToLeft, "second run RTL");
    const CFIndex *ix = CTRunGetStringIndicesPtr(r0);
    CHECK(ix[0] < ix[CTRunGetGlyphCount(r0) - 1], "digits ascend");
  }
  CFRelease(l);
  CFRelease(as);
  CFRelease(f);
}

static void do_trap(int i) {
  CTFontRef f = font("NotoSans-Regular", 12);
  CFAttributedStringRef as = astr("x", f);
  CTLineRef l = CTLineCreateWithAttributedString(as);
  printf("calling unsupported %d (%s)\n", i, TirolCTUnsupportedName((unsigned)i));
  fflush(stdout);
  switch (i) {
  case 0: CTLineCreateTruncatedLine(l, 1, kCTLineTruncationEnd, NULL); break;
  case 1: CTLineCreateJustifiedLine(l, 1, 100); break;
  case 2: CTLineGetImageBounds(l, NULL); break;
  case 3: CTRunGetImageBounds(CFArrayGetValueAtIndex(CTLineGetGlyphRuns(l), 0), NULL, CFRangeMake(0, 0)); break;
  case 4: CTParagraphStyleCreate(NULL, 0); break;
  case 5: CTFontCopyTable(f, 0x68656164, 0); break;
  case 6: CTFontCopyVariationAxes(f); break;
  case 7: CTFontCreateWithGraphicsFont(NULL, 12, NULL, NULL); break;
  case 8: {
    CGMutablePathRef p = CGPathCreateMutable();
    CGPathMoveToPoint(p, NULL, 0, 0);
    CGPathAddLineToPoint(p, NULL, 100, 0);
    CGPathAddLineToPoint(p, NULL, 50, 100);
    CGPathCloseSubpath(p);
    CTFramesetterCreateFrame(CTFramesetterCreateWithAttributedString(as), CFRangeMake(0, 0), p, NULL);
    break;
  }
  case 9: {
    CGGlyph g = 1;
    CGSize a;
    CTFontGetAdvancesForGlyphs(f, kCTFontOrientationVertical, &g, &a, 1);
    break;
  }
  case 10: {
    CTFontDescriptorRef d = CTFontDescriptorCreateWithNameAndSize(S("Inter-Regular"), 12);
    CTFontCreateCopyWithAttributes(f, 12, NULL, d);
    break;
  }
  }
  printf("entry point %d returned\n", i);
  exit(0);
}

int main(int argc, char **argv) {
  if (argc == 3 && !strcmp(argv[1], "--trap")) do_trap(atoi(argv[2]));
  test_aliases();
  test_metrics_and_glyphs();
  test_descriptor();
  test_line_api();
  test_bidi_runs();
  printf("unit: %d passed, %d failed\n", passes, fails);
  return fails ? 1 : 0;
}
