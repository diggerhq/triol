/* Tirol CoreText fonts (Q03). Original code.
 * Metrics and advances are unhinted design units scaled by size/unitsPerEm.
 * Vertical metrics come from hhea (FreeType's ascender/descender/height). */
#include "ct_internal.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>

#include FT_OUTLINE_H
#include FT_TRUETYPE_TABLES_H

static double scale(CTFontRef f) { return f->size / (double)f->face->upem; }

static void set_num(CFMutableDictionaryRef d, CFStringRef k, double v) {
  CFNumberRef n = CFNumberCreate(NULL, kCFNumberCGFloatType, &v);
  CFDictionarySetValue(d, k, n);
  CFRelease(n);
}
static void set_str(CFMutableDictionaryRef d, CFStringRef k, const char *v) {
  CFStringRef s = ct_str(v);
  CFDictionarySetValue(d, k, s);
  CFRelease(s);
}

CFDictionaryRef ct_face_attrs(CTFace *f, CFDictionaryRef extra) {
  CFMutableDictionaryRef d = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  set_str(d, kCTFontNameAttribute, f->postscript);
  set_str(d, kCTFontFamilyNameAttribute, f->family);
  set_str(d, kCTFontStyleNameAttribute, f->style);
  set_str(d, kCTFontDisplayNameAttribute, f->full);
  CFURLRef u = CFURLCreateFromFileSystemRepresentation(NULL, (const uint8_t *)f->path, (CFIndex)strlen(f->path), false);
  CFDictionarySetValue(d, kCTFontURLAttribute, u);
  CFRelease(u);
  if (extra) {
    const void *c = CFDictionaryGetValue(extra, kCTFontCascadeListAttribute);
    if (c) CFDictionarySetValue(d, kCTFontCascadeListAttribute, c);
    const void *s = CFDictionaryGetValue(extra, kCTFontSizeAttribute);
    if (s) CFDictionarySetValue(d, kCTFontSizeAttribute, s);
  }
  return d;
}

CTFontRef ct_font_create(CTFace *face, CGFloat size, const CGAffineTransform *m, CFArrayRef cascade) {
  if (!face) return NULL;
  struct __CTFont *f = ct_new(CT_FONT, sizeof(*f));
  f->face = face;
  f->size = size > 0 ? size : 12.0;
  f->matrix = m ? *m : CGAffineTransformIdentity;
  CFMutableDictionaryRef d = (CFMutableDictionaryRef)ct_face_attrs(face, NULL);
  set_num(d, kCTFontSizeAttribute, f->size);
  if (cascade) CFDictionarySetValue(d, kCTFontCascadeListAttribute, cascade);
  f->desc = CTFontDescriptorCreateWithAttributes(d);
  CFRelease(d);
  return f;
}

static CTFace *default_face(void) {
  CTFace *f = ct_face_find_c("Helvetica");
  return f ? f : ct_face_at(0);
}

CTFontRef ct_font_default(void) { return ct_font_create(default_face(), 12.0, NULL, NULL); }

CFArrayRef ct_font_cascade(CTFontRef f) { return CFDictionaryGetValue(f->desc->attrs, kCTFontCascadeListAttribute); }

CTFontRef CTFontCreateWithName(CFStringRef name, CGFloat size, const CGAffineTransform *matrix) {
  CTFace *face = name ? ct_face_find(name) : NULL;
  return ct_font_create(face ? face : default_face(), size, matrix, NULL);
}

CTFontRef CTFontCreateWithFontDescriptor(CTFontDescriptorRef desc, CGFloat size, const CGAffineTransform *matrix) {
  CTFontDescriptorRef m = CTFontDescriptorCreateMatchingFontDescriptor(desc, NULL);
  CTFace *face = NULL;
  if (m) {
    face = ct_face_find(CFDictionaryGetValue(m->attrs, kCTFontNameAttribute));
    CFRelease(m);
  }
  if (size <= 0) {
    CFNumberRef n = CFDictionaryGetValue(desc->attrs, kCTFontSizeAttribute);
    if (n) CFNumberGetValue(n, kCFNumberCGFloatType, &size);
  }
  return ct_font_create(face ? face : default_face(), size, matrix,
                        CFDictionaryGetValue(desc->attrs, kCTFontCascadeListAttribute));
}

CTFontRef CTFontCreateUIFontForLanguage(CTFontUIFontType t, CGFloat size, CFStringRef language) {
  (void)language;
  const char *name;
  CGFloat def;
  switch (t) {
    case kCTFontUIFontUser: name = "Helvetica"; def = 12; break;
    case kCTFontUIFontUserFixedPitch: name = "Menlo"; def = 10; break;
    case kCTFontUIFontSystem: case kCTFontUIFontEmphasizedSystem: name = ".AppleSystemUIFont"; def = 13; break;
    default: return NULL;
  }
  CTFace *f = ct_face_find_c(name);
  return f ? ct_font_create(f, size > 0 ? size : def, NULL, NULL) : NULL;
}

CTFontRef CTFontCreateCopyWithAttributes(CTFontRef font, CGFloat size, const CGAffineTransform *matrix,
                                         CTFontDescriptorRef attributes) {
  if (attributes) ct_unsupported_copyattrs();
  return ct_font_create(font->face, size > 0 ? size : font->size, matrix ? matrix : &font->matrix, ct_font_cascade(font));
}

/* The cascade for fallback: the font's own list, then the default one. */
static CTFace *fallback_face(CTFontRef f, uint32_t cp) {
  CFArrayRef list = ct_font_cascade(f);
  for (CFIndex i = 0; i < CFArrayGetCount(list); i++) {
    CTFontDescriptorRef d = CFArrayGetValueAtIndex(list, i);
    CTFontDescriptorRef m = CTFontDescriptorCreateMatchingFontDescriptor(d, NULL);
    if (!m) continue;
    CTFace *face = ct_face_find(CFDictionaryGetValue(m->attrs, kCTFontNameAttribute));
    CFRelease(m);
    if (face && ct_face_has(face, cp)) return face;
  }
  for (const char *const *n = ct_default_cascade(); *n; n++) {
    CTFace *face = ct_face_find_c(*n);
    if (face && ct_face_has(face, cp)) return face;
  }
  return NULL;
}

/* Font for the code point: the font itself when it has a glyph, else the cascade, else itself (.notdef). */
CTFontRef ct_font_for_cp(CTFontRef f, uint32_t cp) {
  if (ct_face_has(f->face, cp)) return CFRetain(f);
  CTFace *face = fallback_face(f, cp);
  if (!face) return CFRetain(f);
  return ct_font_create(face, f->size, &f->matrix, NULL);
}

CTFontRef CTFontCreateForString(CTFontRef cur, CFStringRef string, CFRange range) {
  UniChar *t = malloc(sizeof(UniChar) * (size_t)(range.length + 1));
  if (!t) abort();
  CFStringGetCharacters(string, range, t);
  CTFontRef r = NULL;
  for (CFIndex i = 0; i < range.length;) {
    int u;
    uint32_t cp = ct_cp_at(t, range.length, i, &u);
    i += u;
    if (ct_face_has(cur->face, cp)) continue;
    CTFace *face = fallback_face(cur, cp);
    if (face) { r = ct_font_create(face, cur->size, &cur->matrix, NULL); break; }
  }
  free(t);
  return r ? r : CFRetain(cur);
}

CTFontDescriptorRef CTFontCopyFontDescriptor(CTFontRef f) { return CFRetain(f->desc); }
CFTypeRef CTFontCopyAttribute(CTFontRef f, CFStringRef a) {
  CFTypeRef v = CFDictionaryGetValue(f->desc->attrs, a);
  return v ? CFRetain(v) : NULL;
}
CGFloat CTFontGetSize(CTFontRef f) { return f->size; }
CGAffineTransform CTFontGetMatrix(CTFontRef f) { return f->matrix; }
CTFontSymbolicTraits CTFontGetSymbolicTraits(CTFontRef f) {
  CTFontSymbolicTraits t = 0;
  if (f->face->ft->style_flags & FT_STYLE_FLAG_ITALIC) t |= kCTFontTraitItalic;
  if (f->face->ft->style_flags & FT_STYLE_FLAG_BOLD) t |= kCTFontTraitBold;
  if (FT_IS_FIXED_WIDTH(f->face->ft)) t |= kCTFontTraitMonoSpace;
  return t;
}
CFStringRef CTFontCopyPostScriptName(CTFontRef f) { return ct_str(f->face->postscript); }
CFStringRef CTFontCopyFamilyName(CTFontRef f) { return ct_str(f->face->family); }
CFStringRef CTFontCopyFullName(CTFontRef f) { return ct_str(f->face->full); }
CFStringRef CTFontCopyDisplayName(CTFontRef f) { return ct_str(f->face->full); }
CFStringRef CTFontCopyName(CTFontRef f, CFStringRef key) {
  if (CFEqual(key, kCTFontPostScriptNameKey)) return CTFontCopyPostScriptName(f);
  if (CFEqual(key, kCTFontFamilyNameKey)) return CTFontCopyFamilyName(f);
  if (CFEqual(key, kCTFontFullNameKey)) return CTFontCopyFullName(f);
  if (CFEqual(key, kCTFontStyleNameKey)) return ct_str(f->face->style);
  return NULL;
}

CFArrayRef CTFontCopyDefaultCascadeListForLanguages(CTFontRef f, CFArrayRef langs) {
  (void)langs;
  CFMutableArrayRef a = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
  for (const char *const *n = ct_default_cascade(); *n; n++) {
    CTFace *face = ct_face_find_c(*n);
    if (!face || face == f->face) continue;
    CFStringRef s = ct_str(face->postscript);
    CTFontDescriptorRef d = CTFontDescriptorCreateWithNameAndSize(s, 0);
    CFArrayAppendValue(a, d);
    CFRelease(d);
    CFRelease(s);
  }
  return a;
}

CGFloat CTFontGetAscent(CTFontRef f) { return f->face->ft->ascender * scale(f); }
CGFloat CTFontGetDescent(CTFontRef f) { return -f->face->ft->descender * scale(f); }
CGFloat CTFontGetLeading(CTFontRef f) {
  FT_Face ft = f->face->ft;
  int gap = ft->height - ft->ascender + ft->descender;
  return (gap > 0 ? gap : 0) * scale(f);
}
unsigned CTFontGetUnitsPerEm(CTFontRef f) { return f->face->upem; }
CFIndex CTFontGetGlyphCount(CTFontRef f) { return f->face->ft->num_glyphs; }
CGRect CTFontGetBoundingBox(CTFontRef f) {
  FT_BBox b = f->face->ft->bbox;
  double s = scale(f);
  return CGRectMake(b.xMin * s, b.yMin * s, (b.xMax - b.xMin) * s, (b.yMax - b.yMin) * s);
}
CGFloat CTFontGetUnderlinePosition(CTFontRef f) { return f->face->ft->underline_position * scale(f); }
CGFloat CTFontGetUnderlineThickness(CTFontRef f) { return f->face->ft->underline_thickness * scale(f); }
CGFloat CTFontGetSlantAngle(CTFontRef f) {
  TT_Postscript *p = FT_Get_Sfnt_Table(f->face->ft, FT_SFNT_POST);
  return p ? p->italicAngle / 65536.0 : 0;
}
CGFloat CTFontGetCapHeight(CTFontRef f) {
  TT_OS2 *o = FT_Get_Sfnt_Table(f->face->ft, FT_SFNT_OS2);
  return o && o->version >= 2 ? o->sCapHeight * scale(f) : CTFontGetAscent(f);
}
CGFloat CTFontGetXHeight(CTFontRef f) {
  TT_OS2 *o = FT_Get_Sfnt_Table(f->face->ft, FT_SFNT_OS2);
  return o && o->version >= 2 ? o->sxHeight * scale(f) : 0;
}

CGGlyph CTFontGetGlyphWithName(CTFontRef f, CFStringRef name) {
  char *c = ct_cstr(name);
  hb_codepoint_t g = 0;
  if (!hb_font_get_glyph_from_name(f->face->hb, c, -1, &g)) g = 0;
  free(c);
  return (CGGlyph)g;
}

/* Surrogate pairs map to one glyph followed by glyph 0, as documented. */
bool CTFontGetGlyphsForCharacters(CTFontRef f, const UniChar chars[], CGGlyph glyphs[], CFIndex count) {
  bool all = true;
  for (CFIndex i = 0; i < count;) {
    int u;
    uint32_t cp = ct_cp_at(chars, count, i, &u);
    hb_codepoint_t g = 0;
    if (!hb_font_get_nominal_glyph(f->face->hb, cp, &g)) g = 0;
    if (!g) all = false;
    glyphs[i] = (CGGlyph)g;
    if (u == 2) glyphs[i + 1] = 0;
    i += u;
  }
  return all;
}

double CTFontGetAdvancesForGlyphs(CTFontRef f, CTFontOrientation o, const CGGlyph glyphs[], CGSize adv[], CFIndex n) {
  if (o == kCTFontOrientationVertical) ct_unsupported_vertical();
  double total = 0, s = scale(f);
  for (CFIndex i = 0; i < n; i++) {
    double a = hb_font_get_glyph_h_advance(f->face->hb, glyphs[i]) * s;
    if (adv) adv[i] = CGSizeMake(a, 0);
    total += a;
  }
  return total;
}

CGRect CTFontGetBoundingRectsForGlyphs(CTFontRef f, CTFontOrientation o, const CGGlyph glyphs[], CGRect rects[], CFIndex n) {
  if (o == kCTFontOrientationVertical) ct_unsupported_vertical();
  double s = scale(f);
  CGRect u = CGRectNull;
  for (CFIndex i = 0; i < n; i++) {
    hb_glyph_extents_t e;
    CGRect r = CGRectZero;
    if (hb_font_get_glyph_extents(f->face->hb, glyphs[i], &e) && e.width && e.height)
      r = CGRectMake(e.x_bearing * s, (e.y_bearing + e.height) * s, e.width * s, -e.height * s);
    if (rects) rects[i] = r;
    if (r.size.width > 0 && r.size.height > 0) u = CGRectUnion(u, r);
  }
  return u;
}

/* ---- outlines ---- */
struct pathctx {
  CGMutablePathRef p;
  CGAffineTransform m;
  int open;
};
static CGPoint pt(const struct pathctx *c, const FT_Vector *v) {
  return CGPointApplyAffineTransform(CGPointMake(v->x, v->y), c->m);
}
static int mv(const FT_Vector *to, void *u) {
  struct pathctx *c = u;
  if (c->open) CGPathCloseSubpath(c->p);
  CGPoint q = pt(c, to);
  CGPathMoveToPoint(c->p, NULL, q.x, q.y);
  c->open = 1;
  return 0;
}
static int ln(const FT_Vector *to, void *u) {
  struct pathctx *c = u;
  CGPoint q = pt(c, to);
  CGPathAddLineToPoint(c->p, NULL, q.x, q.y);
  return 0;
}
static int cn(const FT_Vector *ctl, const FT_Vector *to, void *u) {
  struct pathctx *c = u;
  CGPoint a = pt(c, ctl), q = pt(c, to);
  CGPathAddQuadCurveToPoint(c->p, NULL, a.x, a.y, q.x, q.y);
  return 0;
}
static int cu(const FT_Vector *c1, const FT_Vector *c2, const FT_Vector *to, void *u) {
  struct pathctx *c = u;
  CGPoint a = pt(c, c1), b = pt(c, c2), q = pt(c, to);
  CGPathAddCurveToPoint(c->p, NULL, a.x, a.y, b.x, b.y, q.x, q.y);
  return 0;
}

CGPathRef CTFontCreatePathForGlyph(CTFontRef f, CGGlyph glyph, const CGAffineTransform *matrix) {
  FT_Face ft = f->face->ft;
  if (FT_Load_Glyph(ft, glyph, FT_LOAD_NO_SCALE | FT_LOAD_NO_HINTING | FT_LOAD_NO_BITMAP)) return NULL;
  if (ft->glyph->format != FT_GLYPH_FORMAT_OUTLINE) return NULL;
  double s = scale(f);
  struct pathctx c = {CGPathCreateMutable(), CGAffineTransformMakeScale(s, s), 0};
  c.m = CGAffineTransformConcat(c.m, f->matrix);
  if (matrix) c.m = CGAffineTransformConcat(c.m, *matrix);
  static const FT_Outline_Funcs funcs = {mv, ln, cn, cu, 0, 0};
  FT_Outline_Decompose(&ft->glyph->outline, &funcs, &c);
  if (c.open) CGPathCloseSubpath(c.p);
  return c.p;
}

void CTFontDrawGlyphs(CTFontRef f, const CGGlyph glyphs[], const CGPoint pos[], size_t count, CGContextRef ctx) {
  CGAffineTransform tm = CGContextGetTextMatrix(ctx);
  tm.tx = tm.ty = 0;
  for (size_t i = 0; i < count; i++) {
    CGAffineTransform m = CGAffineTransformConcat(tm, CGAffineTransformMakeTranslation(pos[i].x, pos[i].y));
    CGPathRef p = CTFontCreatePathForGlyph(f, glyphs[i], &m);
    if (!p) continue;
    if (!CGPathIsEmpty(p)) {
      CGContextBeginPath(ctx);
      CGContextAddPath(ctx, p);
      CGContextFillPath(ctx);
    }
    CGPathRelease(p);
  }
}
