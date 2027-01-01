/* Tirol CoreText lines, runs and typesetter (Q03). Original code.
 *
 * Pipeline for one line: ICU bidi levels (paragraph, then line), per code
 * point font choice (attribute font, cluster continuity, cascade fallback),
 * script itemisation, runs split on attributes/font/level/script, HarfBuzz
 * shaping per run at character cluster level, rule L2 visual reordering of
 * runs, then pen positions. Units are points; y is up. */
#include "ct_internal.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#include <unicode/ubidi.h>
#include <unicode/ubrk.h>


static void *xmalloc(size_t n) {
  void *p = malloc(n ? n : 1);
  if (!p) abort();
  return p;
}

static int is_par_sep(UniChar c) { return c == '\n' || c == '\r' || c == 0x2029 || c == 0x85; }

static int is_joiner_like(uint32_t cp) {
  if (cp == 0x200C || cp == 0x200D || (cp >= 0xFE00 && cp <= 0xFE0F) || (cp >= 0xE0100 && cp <= 0xE01EF)) return 1;
  hb_unicode_general_category_t gc = hb_unicode_general_category(hb_unicode_funcs_get_default(), cp);
  return gc == HB_UNICODE_GENERAL_CATEGORY_NON_SPACING_MARK || gc == HB_UNICODE_GENERAL_CATEGORY_ENCLOSING_MARK ||
         gc == HB_UNICODE_GENERAL_CATEGORY_SPACING_MARK;
}

static int same_font(CTFontRef a, CTFontRef b) {
  return a->face == b->face && a->size == b->size && !memcmp(&a->matrix, &b->matrix, sizeof a->matrix);
}

/* Per UTF-16 unit layout facts for a line (indices relative to line start). */
struct unit {
  CTFontRef font;       /* resolved (owned reference on the first unit of a code point, else borrowed) */
  CFDictionaryRef attrs; /* borrowed from the attributed string */
  CFIndex attrRun;      /* attribute run ordinal */
  hb_script_t script;
  uint8_t level;
  uint8_t lead;         /* first unit of a code point */
};

static double kern_of(CFDictionaryRef attrs) {
  CFNumberRef n = CFDictionaryGetValue(attrs, kCTKernAttributeName);
  double k = 0;
  if (n) CFNumberGetValue(n, kCFNumberCGFloatType, &k);
  return k;
}

static int ligatures_of(CFDictionaryRef attrs) {
  CFNumberRef n = CFDictionaryGetValue(attrs, kCTLigatureAttributeName);
  int v = 1;
  if (n) CFNumberGetValue(n, kCFNumberIntType, &v);
  return v;
}

static struct __CTRun *shape_run(const UniChar *text, CFIndex textLen, CFIndex start, CFIndex len, const struct unit *u,
                                 CFIndex lineStart) {
  struct __CTRun *r = ct_new(CT_RUN, sizeof(*r));
  CTFontRef font = u->font;
  r->font = CFRetain(font);
  CFMutableDictionaryRef a = CFDictionaryCreateMutableCopy(NULL, 0, u->attrs);
  CFDictionarySetValue(a, kCTFontAttributeName, font);
  r->attrs = a;
  r->range = CFRangeMake(lineStart + start, len);
  r->level = u->level;

  hb_buffer_t *b = hb_buffer_create();
  hb_buffer_set_cluster_level(b, TIROL_CT_FAULT_CLUSTER ? HB_BUFFER_CLUSTER_LEVEL_MONOTONE_GRAPHEMES
                                                        : HB_BUFFER_CLUSTER_LEVEL_CHARACTERS);
  hb_buffer_add_utf16(b, (const uint16_t *)text, (int)textLen, (unsigned)(lineStart + start), (int)len);
  hb_buffer_set_direction(b, (u->level & 1) ? HB_DIRECTION_RTL : HB_DIRECTION_LTR);
  hb_buffer_set_script(b, u->script);
  hb_buffer_set_language(b, hb_language_from_string("en", -1));
  hb_feature_t feats[2];
  unsigned nf = 0;
  if (!ligatures_of(u->attrs)) {
    hb_feature_from_string("-liga", -1, &feats[nf++]);
    hb_feature_from_string("-clig", -1, &feats[nf++]);
  }
  hb_shape(font->face->hb, b, feats, nf);

  unsigned n;
  hb_glyph_info_t *gi = hb_buffer_get_glyph_infos(b, &n);
  hb_glyph_position_t *gp = hb_buffer_get_glyph_positions(b, NULL);
  double s = font->size / (double)font->face->upem, kern = kern_of(u->attrs);
  r->n = n;
  r->glyphs = xmalloc(n * sizeof(CGGlyph));
  r->pos = xmalloc(n * sizeof(CGPoint));
  r->adv = xmalloc(n * sizeof(CGSize));
  r->idx = xmalloc(n * sizeof(CFIndex));
  double pen = 0;
  for (unsigned i = 0; i < n; i++) {
    r->glyphs[i] = (CGGlyph)gi[i].codepoint;
    r->idx[i] = gi[i].cluster;
    r->pos[i] = CGPointMake(pen + gp[i].x_offset * s, gp[i].y_offset * s); /* relative; shifted later */
    r->adv[i] = CGSizeMake(gp[i].x_advance * s + kern, gp[i].y_advance * s);
    pen += r->adv[i].width;
  }
  hb_buffer_destroy(b);
  return r;
}

static double run_width(CTRunRef r) {
  double w = 0;
  for (CFIndex i = 0; i < r->n; i++) w += r->adv[i].width;
  return w;
}

/* Paragraph containing index i: [*ps, *pe), pe includes the separator. */
static void paragraph_of(const UniChar *t, CFIndex n, CFIndex i, CFIndex *ps, CFIndex *pe) {
  CFIndex s = i;
  while (s > 0 && !is_par_sep(t[s - 1])) s--;
  CFIndex e = i;
  while (e < n && !is_par_sep(t[e])) e++;
  if (e < n) e += (t[e] == '\r' && e + 1 < n && t[e + 1] == '\n') ? 2 : 1;
  *ps = s;
  *pe = e;
}

/* Embedding levels for [ls, ls+ll) using the paragraph's base level. */
static void bidi_levels(const UniChar *t, CFIndex n, CFIndex ls, CFIndex ll, uint8_t *out, uint8_t *paraLevel) {
  CFIndex ps, pe;
  paragraph_of(t, n, ls, &ps, &pe);
  UErrorCode e = U_ZERO_ERROR;
  UBiDi *para = ubidi_openSized((int32_t)(pe - ps), 0, &e);
  UBiDi *line = ubidi_openSized((int32_t)ll, 0, &e);
  ubidi_setPara(para, (const UChar *)t + ps, (int32_t)(pe - ps), UBIDI_DEFAULT_LTR, NULL, &e);
  CFIndex lineEnd = ls + ll > pe ? pe : ls + ll;
  ubidi_setLine(para, (int32_t)(ls - ps), (int32_t)(lineEnd - ps), line, &e);
  const UBiDiLevel *lv = U_SUCCESS(e) ? ubidi_getLevels(line, &e) : NULL;
  *paraLevel = U_SUCCESS(e) ? ubidi_getParaLevel(para) : 0;
  for (CFIndex i = 0; i < ll; i++) out[i] = (lv && U_SUCCESS(e) && i < lineEnd - ls) ? lv[i] : *paraLevel;
  ubidi_close(line);
  ubidi_close(para);
}

CTLineRef ct_line_create(CFAttributedStringRef as, CFRange range) {
  CFStringRef str = CFAttributedStringGetString(as);
  CFIndex n = CFStringGetLength(str);
  if (range.location < 0 || range.length < 0 || range.location > n || range.length > n - range.location) return NULL;
  UniChar *text = xmalloc(sizeof(UniChar) * (size_t)(n + 1));
  CFStringGetCharacters(str, CFRangeMake(0, n), text);

  struct __CTLine *line = ct_new(CT_LINE, sizeof(*line));
  line->range = range;
  line->runs = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
  CFIndex ls = range.location, ll = range.length;
  if (ll == 0) {
    free(text);
    return line;
  }

  struct unit *u = calloc((size_t)ll, sizeof(*u));
  uint8_t *levels = xmalloc((size_t)ll);
  if (!u) abort();
  uint8_t paraLevel;
  bidi_levels(text, n, ls, ll, levels, &paraLevel);

  /* Attributes and fonts. */
  CTFontRef deflt = NULL;
  CFIndex attrRun = -1, attrEnd = 0;
  CFDictionaryRef attrs = NULL;
  CTFontRef attrFont = NULL, prev = NULL;
  for (CFIndex i = 0; i < ll;) {
    if (ls + i >= attrEnd) {
      CFRange eff;
      attrs = CFAttributedStringGetAttributes(as, ls + i, &eff);
      attrEnd = eff.location + eff.length;
      attrRun++;
      attrFont = CFDictionaryGetValue(attrs, kCTFontAttributeName);
      if (!attrFont) {
        if (!deflt) deflt = ct_font_default();
        attrFont = deflt;
      }
      prev = NULL;
    }
    int w;
    uint32_t cp = ct_cp_at(text + ls, ll, i, &w);
    CTFontRef f;
    hb_script_t sc = hb_unicode_script(hb_unicode_funcs_get_default(), cp);
    if (prev && is_joiner_like(cp) && ct_face_has(prev->face, cp)) f = CFRetain(prev);
    else if (ct_face_has(attrFont->face, cp)) f = CFRetain(attrFont);
    else if (prev && (sc == HB_SCRIPT_COMMON || sc == HB_SCRIPT_INHERITED) && ct_face_has(prev->face, cp)) f = CFRetain(prev);
    else f = ct_font_for_cp(attrFont, cp);
    /* Reuse an equal font object so runs compare by identity. */
    if (prev && prev != f && same_font(prev, f)) { CFRelease(f); f = CFRetain(prev); }
    for (int k = 0; k < w && i + k < ll; k++) {
      u[i + k].font = f;
      u[i + k].attrs = attrs;
      u[i + k].attrRun = attrRun;
      u[i + k].script = sc;
      u[i + k].level = levels[i + k];
      u[i + k].lead = k == 0;
    }
    prev = f;
    i += w;
  }
  /* Resolve Common/Inherited script to the previous real one, or the next. */
  hb_script_t last = HB_SCRIPT_INVALID;
  /* Resolution stays inside a stretch of one font and level, so a neutral never splits a run. */
  for (CFIndex i = 0; i < ll; i++) {
    if (i > 0 && (u[i].font != u[i - 1].font || u[i].level != u[i - 1].level)) last = HB_SCRIPT_INVALID;
    if (u[i].script == HB_SCRIPT_COMMON || u[i].script == HB_SCRIPT_INHERITED || u[i].script == HB_SCRIPT_UNKNOWN) {
      if (last != HB_SCRIPT_INVALID) u[i].script = last;
    } else {
      last = u[i].script;
    }
  }
  hb_script_t next = HB_SCRIPT_LATIN;
  for (CFIndex i = ll; i-- > 0;) {
    if (i + 1 < ll && (u[i].font != u[i + 1].font || u[i].level != u[i + 1].level)) next = HB_SCRIPT_LATIN;
    if (u[i].script == HB_SCRIPT_COMMON || u[i].script == HB_SCRIPT_INHERITED || u[i].script == HB_SCRIPT_UNKNOWN)
      u[i].script = next;
    else
      next = u[i].script;
  }

  /* Split into logical runs. */
  CFIndex nr = 0;
  struct __CTRun **runs = xmalloc(sizeof(*runs) * (size_t)ll);
  for (CFIndex s = 0; s < ll;) {
    CFIndex e = s + 1;
    while (e < ll && (!u[e].lead || (u[e].font == u[s].font && u[e].attrRun == u[s].attrRun && u[e].level == u[s].level &&
                                     u[e].script == u[s].script)))
      e++;
    runs[nr++] = shape_run(text, n, s, e - s, &u[s], ls);
    s = e;
  }

  /* Rule L2: reverse sequences of runs at each level from the highest down to the lowest odd one. */
  uint8_t maxL = 0, minOdd = 255;
  for (CFIndex i = 0; i < nr; i++) {
    if (runs[i]->level > maxL) maxL = runs[i]->level;
    if ((runs[i]->level & 1) && runs[i]->level < minOdd) minOdd = runs[i]->level;
  }
  for (int lv = maxL; lv >= minOdd && lv > 0; lv--) {
    for (CFIndex i = 0; i < nr;) {
      if (runs[i]->level < lv) { i++; continue; }
      CFIndex j = i;
      while (j < nr && runs[j]->level >= lv) j++;
      for (CFIndex a = i, b = j - 1; a < b; a++, b--) {
        struct __CTRun *t = runs[a];
        runs[a] = runs[b];
        runs[b] = t;
      }
      i = j;
    }
  }

  /* Pen positions in visual order; metrics. */
  double x = 0;
  for (CFIndex i = 0; i < nr; i++) {
    struct __CTRun *r = runs[i];
    for (CFIndex g = 0; g < r->n; g++) r->pos[g].x += x;
    x += run_width(r);
    double a = CTFontGetAscent(r->font), d = CTFontGetDescent(r->font), l = CTFontGetLeading(r->font);
    if (a > line->ascent) line->ascent = a;
    if (d > line->descent) line->descent = d;
    if (l > line->leading) line->leading = l;
    CFArrayAppendValue(line->runs, r);
    CFRelease(r);
  }
  line->width = x;

  /* Trailing whitespace (logical end of the line, separators included). */
  CFIndex t = ll;
  while (t > 0) {
    UniChar c = text[ls + t - 1];
    if (c == ' ' || c == '\t' || is_par_sep(c) || c == 0x3000 || c == 0x2028 || c == 0xA0) t--;
    else break;
  }
  for (CFIndex i = 0; i < nr; i++) {
    CTRunRef r = CFArrayGetValueAtIndex(line->runs, i);
    for (CFIndex g = 0; g < r->n; g++)
      if (r->idx[g] >= ls + t) line->trailingWS += r->adv[g].width;
  }

  /* Release per-code-point font references (runs hold their own). */
  for (CFIndex i = 0; i < ll; i++)
    if (u[i].lead) CFRelease(u[i].font);
  if (deflt) CFRelease(deflt);
  free(runs);
  free(levels);
  free(u);
  free(text);
  return line;
}

CTLineRef CTLineCreateWithAttributedString(CFAttributedStringRef as) {
  return ct_line_create(as, CFRangeMake(0, CFAttributedStringGetLength(as)));
}

CFIndex CTLineGetGlyphCount(CTLineRef l) {
  CFIndex c = 0;
  for (CFIndex i = 0; i < CFArrayGetCount(l->runs); i++) c += ((CTRunRef)CFArrayGetValueAtIndex(l->runs, i))->n;
  return c;
}
CFArrayRef CTLineGetGlyphRuns(CTLineRef l) { return l->runs; }
CFRange CTLineGetStringRange(CTLineRef l) { return l->range; }
double CTLineGetTypographicBounds(CTLineRef l, CGFloat *a, CGFloat *d, CGFloat *lead) {
  if (a) *a = l->ascent;
  if (d) *d = l->descent;
  if (lead) *lead = l->leading;
  return l->width;
}
double CTLineGetTrailingWhitespaceWidth(CTLineRef l) { return l->trailingWS; }
double CTLineGetPenOffsetForFlush(CTLineRef l, CGFloat factor, double width) {
  double o = (width - (l->width - l->trailingWS)) * (factor < 0 ? 0 : factor > 1 ? 1 : factor);
  return o > 0 ? o : 0;
}

/* Caret offset: leading edge of the cluster containing the index. */
CGFloat CTLineGetOffsetForStringIndex(CTLineRef l, CFIndex ci, CGFloat *secondary) {
  CGFloat off = 0;
  int found = 0;
  for (CFIndex i = 0; i < CFArrayGetCount(l->runs) && !found; i++) {
    CTRunRef r = CFArrayGetValueAtIndex(l->runs, i);
    if (ci < r->range.location || ci >= r->range.location + r->range.length) continue;
    CFIndex best = -1;
    for (CFIndex g = 0; g < r->n; g++)
      if (r->idx[g] <= ci && (best < 0 || r->idx[g] > r->idx[best] ||
                              (r->idx[g] == r->idx[best] && ((r->level & 1) ? g > best : g < best))))
        best = g;
    if (best < 0) continue;
    off = (r->level & 1) ? r->pos[best].x + r->adv[best].width : r->pos[best].x;
    /* For a cluster of several glyphs the leading edge is its first glyph in reading order. */
    if (!(r->level & 1))
      for (CFIndex g = 0; g < r->n; g++)
        if (r->idx[g] == r->idx[best] && r->pos[g].x < off) off = r->pos[g].x;
    found = 1;
  }
  if (!found) {
    CTRunRef first = CFArrayGetCount(l->runs) ? CFArrayGetValueAtIndex(l->runs, 0) : NULL;
    int rtlPara = first && (first->level & 1) && CFArrayGetCount(l->runs) == 1;
    off = ci >= l->range.location + l->range.length ? (rtlPara ? 0 : l->width) : 0;
  }
  if (secondary) *secondary = off;
  return off;
}

CFIndex CTLineGetStringIndexForPosition(CTLineRef l, CGPoint p) {
  if (!CFArrayGetCount(l->runs)) return l->range.location;
  for (CFIndex i = 0; i < CFArrayGetCount(l->runs); i++) {
    CTRunRef r = CFArrayGetValueAtIndex(l->runs, i);
    for (CFIndex g = 0; g < r->n; g++) {
      double x0 = r->pos[g].x - 0, x1 = x0 + r->adv[g].width;
      if (p.x < x0 || p.x >= x1) continue;
      int before = (r->level & 1) ? p.x >= (x0 + x1) / 2 : p.x < (x0 + x1) / 2;
      if (before) return r->idx[g];
      CFIndex end = r->range.location + r->range.length;
      for (CFIndex k = 0; k < r->n; k++)
        if (r->idx[k] > r->idx[g] && r->idx[k] < end) end = r->idx[k];
      return end;
    }
  }
  CTRunRef first = CFArrayGetValueAtIndex(l->runs, 0);
  int rtl = first->level & 1;
  if (p.x < 0) return rtl ? l->range.location + l->range.length : l->range.location;
  return rtl ? l->range.location : l->range.location + l->range.length;
}

void ct_line_draw_at(CTLineRef l, CGContextRef ctx, CGFloat x, CGFloat y) {
  for (CFIndex i = 0; i < CFArrayGetCount(l->runs); i++) {
    CTRunRef r = CFArrayGetValueAtIndex(l->runs, i);
    CGPoint *p = xmalloc(sizeof(CGPoint) * (size_t)r->n);
    for (CFIndex g = 0; g < r->n; g++) p[g] = CGPointMake(r->pos[g].x + x, r->pos[g].y + y);
    CTFontDrawGlyphs(r->font, r->glyphs, p, (size_t)r->n, ctx);
    free(p);
  }
}
void CTLineDraw(CTLineRef l, CGContextRef ctx) {
  CGPoint tp = CGContextGetTextPosition(ctx);
  ct_line_draw_at(l, ctx, tp.x, tp.y);
}

/* ---- runs ---- */
static CFRange clamp(CTRunRef r, CFRange g) {
  if (g.length == 0) g = CFRangeMake(g.location, r->n - g.location);
  if (g.location < 0 || g.length < 0 || g.location + g.length > r->n) abort();
  return g;
}
CFIndex CTRunGetGlyphCount(CTRunRef r) { return r->n; }
CFDictionaryRef CTRunGetAttributes(CTRunRef r) { return r->attrs; }
CTRunStatus CTRunGetStatus(CTRunRef r) {
  CTRunStatus s = (r->level & 1) ? kCTRunStatusRightToLeft : 0;
  for (CFIndex g = 1; g < r->n; g++)
    if ((r->level & 1) ? r->idx[g] > r->idx[g - 1] : r->idx[g] < r->idx[g - 1]) s |= kCTRunStatusNonMonotonic;
  if (!CGAffineTransformIsIdentity(r->font->matrix)) s |= kCTRunStatusHasNonIdentityMatrix;
  return s;
}
const CGGlyph *CTRunGetGlyphsPtr(CTRunRef r) { return r->glyphs; }
const CGPoint *CTRunGetPositionsPtr(CTRunRef r) { return r->pos; }
const CGSize *CTRunGetAdvancesPtr(CTRunRef r) { return r->adv; }
const CFIndex *CTRunGetStringIndicesPtr(CTRunRef r) { return r->idx; }
void CTRunGetGlyphs(CTRunRef r, CFRange g, CGGlyph b[]) { g = clamp(r, g); memcpy(b, r->glyphs + g.location, sizeof(CGGlyph) * (size_t)g.length); }
void CTRunGetPositions(CTRunRef r, CFRange g, CGPoint b[]) { g = clamp(r, g); memcpy(b, r->pos + g.location, sizeof(CGPoint) * (size_t)g.length); }
void CTRunGetAdvances(CTRunRef r, CFRange g, CGSize b[]) { g = clamp(r, g); memcpy(b, r->adv + g.location, sizeof(CGSize) * (size_t)g.length); }
void CTRunGetStringIndices(CTRunRef r, CFRange g, CFIndex b[]) { g = clamp(r, g); memcpy(b, r->idx + g.location, sizeof(CFIndex) * (size_t)g.length); }
CFRange CTRunGetStringRange(CTRunRef r) { return r->range; }
double CTRunGetTypographicBounds(CTRunRef r, CFRange g, CGFloat *a, CGFloat *d, CGFloat *l) {
  g = clamp(r, g);
  if (a) *a = CTFontGetAscent(r->font);
  if (d) *d = CTFontGetDescent(r->font);
  if (l) *l = CTFontGetLeading(r->font);
  double w = 0;
  for (CFIndex i = g.location; i < g.location + g.length; i++) w += r->adv[i].width;
  return w;
}
CGAffineTransform CTRunGetTextMatrix(CTRunRef r) { (void)r; return CGAffineTransformIdentity; }
void CTRunDraw(CTRunRef r, CGContextRef ctx, CFRange g) {
  g = clamp(r, g);
  CGPoint tp = CGContextGetTextPosition(ctx);
  CGPoint *p = xmalloc(sizeof(CGPoint) * (size_t)g.length);
  for (CFIndex i = 0; i < g.length; i++) p[i] = CGPointMake(r->pos[g.location + i].x + tp.x, r->pos[g.location + i].y + tp.y);
  CTFontDrawGlyphs(r->font, r->glyphs + g.location, p, (size_t)g.length, ctx);
  free(p);
}

/* ---- typesetter ---- */
CTTypesetterRef CTTypesetterCreateWithAttributedString(CFAttributedStringRef s) {
  struct __CTTypesetter *t = ct_new(CT_TYPESETTER, sizeof(*t));
  t->str = CFRetain(s);
  return t;
}
CTLineRef CTTypesetterCreateLine(CTTypesetterRef t, CFRange r) {
  if (r.length == 0) r.length = CFAttributedStringGetLength(t->str) - r.location;
  return ct_line_create(t->str, r);
}

static double fit_width(CTTypesetterRef t, CFIndex start, CFIndex end) {
  CTLineRef l = ct_line_create(t->str, CFRangeMake(start, end - start));
  double w = l->width - l->trailingWS;
  CFRelease(l);
  return w;
}

/* Break opportunities from ICU (line or character), greedy fit. */
static CFIndex suggest(CTTypesetterRef t, CFIndex start, double width, UBreakIteratorType kind) {
  CFStringRef s = CFAttributedStringGetString(t->str);
  CFIndex n = CFStringGetLength(s);
  if (start < 0 || start >= n) return 0;
  UniChar *text = xmalloc(sizeof(UniChar) * (size_t)n);
  CFStringGetCharacters(s, CFRangeMake(0, n), text);
  UErrorCode e = U_ZERO_ERROR;
  UBreakIterator *bi = ubrk_open(kind, "en", (const UChar *)text + start, (int32_t)(n - start), &e);
  if (U_FAILURE(e)) abort();
  CFIndex best = 0;
  for (int32_t b = ubrk_following(bi, 0); b != UBRK_DONE; b = ubrk_next(bi)) {
    int hard = kind == UBRK_LINE && ubrk_getRuleStatus(bi) >= UBRK_LINE_HARD;
    if (fit_width(t, start, start + b) > width && best > 0) break;
    best = b;
    if (fit_width(t, start, start + b) > width) break; /* first opportunity too wide: caller splits clusters */
    if (hard) break;
  }
  ubrk_close(bi);
  free(text);
  return best;
}

CFIndex CTTypesetterSuggestClusterBreak(CTTypesetterRef t, CFIndex start, double width) {
  return suggest(t, start, width, UBRK_CHARACTER);
}

CFIndex CTTypesetterSuggestLineBreak(CTTypesetterRef t, CFIndex start, double width) {
  CFIndex b = suggest(t, start, width, UBRK_LINE);
  if (b > 0 && fit_width(t, start, start + b) > width) {
    CFIndex c = CTTypesetterSuggestClusterBreak(t, start, width);
    if (c > 0 && c < b) b = c;
  }
  return b;
}
