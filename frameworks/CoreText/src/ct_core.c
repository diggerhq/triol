/* Tirol CoreText: keys, classes, strings, descriptors, collections and the
 * unsupported-entry table (Q03). Original code. */
#define TIROL_CT_KEY
#include "ct_internal.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>

/* Key string values are the ones Apple documents for toll-free bridging with
 * AppKit where known; only equality matters inside Tirol. */
CFStringRef kCTFontAttributeName, kCTKernAttributeName, kCTLigatureAttributeName, kCTForegroundColorAttributeName,
    kCTParagraphStyleAttributeName, kCTFontNameAttribute, kCTFontDisplayNameAttribute, kCTFontFamilyNameAttribute,
    kCTFontStyleNameAttribute, kCTFontSizeAttribute, kCTFontURLAttribute, kCTFontCascadeListAttribute,
    kCTFontPostScriptNameKey, kCTFontFamilyNameKey, kCTFontFullNameKey, kCTFontStyleNameKey;

static void descFinalize(CFTypeRef cf) { CFRelease(((struct __CTFontDescriptor *)cf)->attrs); }
static Boolean descEqual(CFTypeRef a, CFTypeRef b) {
  return CFEqual(((CTFontDescriptorRef)a)->attrs, ((CTFontDescriptorRef)b)->attrs);
}
static void fontFinalize(CFTypeRef cf) { CFRelease(((CTFontRef)cf)->desc); }
static Boolean fontEqual(CFTypeRef a, CFTypeRef b) {
  CTFontRef x = a, y = b;
  return x->face == y->face && x->size == y->size && !memcmp(&x->matrix, &y->matrix, sizeof x->matrix);
}
static void runFinalize(CFTypeRef cf) {
  CTRunRef r = cf;
  CFRelease(r->attrs);
  CFRelease(r->font);
  free(r->glyphs);
  free(r->pos);
  free(r->adv);
  free(r->idx);
}
static void lineFinalize(CFTypeRef cf) { CFRelease(((CTLineRef)cf)->runs); }
static void tsFinalize(CFTypeRef cf) { CFRelease(((CTTypesetterRef)cf)->str); }
static void fsFinalize(CFTypeRef cf) { CFRelease(((CTFramesetterRef)cf)->ts); }
static void frameFinalize(CFTypeRef cf) {
  CTFrameRef f = cf;
  CGPathRelease(f->path);
  CFRelease(f->lines);
  free(f->origins);
}
static void collFinalize(CFTypeRef cf) { CFRelease(((CTFontCollectionRef)cf)->descs); }

static const CFRuntimeClass classes[CT_NCLASSES] = {
    [CT_FONT] = {"CTFont", fontFinalize, fontEqual, NULL},
    [CT_DESC] = {"CTFontDescriptor", descFinalize, descEqual, NULL},
    [CT_RUN] = {"CTRun", runFinalize, NULL, NULL},
    [CT_LINE] = {"CTLine", lineFinalize, NULL, NULL},
    [CT_TYPESETTER] = {"CTTypesetter", tsFinalize, NULL, NULL},
    [CT_FRAMESETTER] = {"CTFramesetter", fsFinalize, NULL, NULL},
    [CT_FRAME] = {"CTFrame", frameFinalize, NULL, NULL},
    [CT_COLLECTION] = {"CTFontCollection", collFinalize, NULL, NULL},
};
static CFTypeID ids[CT_NCLASSES];

static void ct_init(void) {
  if (ids[0]) return;
  for (int i = 0; i < CT_NCLASSES; i++) ids[i] = _CFRuntimeRegisterClass(&classes[i]);
  kCTFontAttributeName = CFSTR("NSFont");
  kCTKernAttributeName = CFSTR("NSKern");
  kCTLigatureAttributeName = CFSTR("NSLigature");
  kCTForegroundColorAttributeName = CFSTR("CTForegroundColor");
  kCTParagraphStyleAttributeName = CFSTR("NSParagraphStyle");
  kCTFontNameAttribute = CFSTR("NSFontNameAttribute");
  kCTFontDisplayNameAttribute = CFSTR("NSFontVisibleNameAttribute");
  kCTFontFamilyNameAttribute = CFSTR("NSFontFamilyAttribute");
  kCTFontStyleNameAttribute = CFSTR("NSFontFaceAttribute");
  kCTFontSizeAttribute = CFSTR("NSFontSizeAttribute");
  kCTFontURLAttribute = CFSTR("NSCTFontFileURLAttribute");
  kCTFontCascadeListAttribute = CFSTR("NSCTFontCascadeListAttribute");
  kCTFontPostScriptNameKey = CFSTR("CTFontPostScriptName");
  kCTFontFamilyNameKey = CFSTR("CTFontFamilyName");
  kCTFontFullNameKey = CFSTR("CTFontFullName");
  kCTFontStyleNameKey = CFSTR("CTFontSubFamilyName");
}
/* Keys are usable before the first CoreText call, as with the real framework. */
__attribute__((constructor(200))) static void ct_ctor(void) { ct_init(); }

CFTypeID ct_type(int cls) {
  ct_init();
  return ids[cls];
}
void *ct_new(int cls, size_t size) {
  return (void *)_CFRuntimeCreateInstance(NULL, ct_type(cls), (CFIndex)(size - sizeof(CFRuntimeBase)), NULL);
}

CFTypeID CTFontGetTypeID(void) { return ct_type(CT_FONT); }
CFTypeID CTFontDescriptorGetTypeID(void) { return ct_type(CT_DESC); }
CFTypeID CTRunGetTypeID(void) { return ct_type(CT_RUN); }
CFTypeID CTLineGetTypeID(void) { return ct_type(CT_LINE); }
CFTypeID CTTypesetterGetTypeID(void) { return ct_type(CT_TYPESETTER); }
CFTypeID CTFramesetterGetTypeID(void) { return ct_type(CT_FRAMESETTER); }
CFTypeID CTFrameGetTypeID(void) { return ct_type(CT_FRAME); }
CFTypeID CTFontCollectionGetTypeID(void) { return ct_type(CT_COLLECTION); }

/* ---- strings ---- */
char *ct_cstr(CFStringRef s) {
  CFIndex cap = CFStringGetLength(s) * 3 + 1;
  char *b = malloc((size_t)cap);
  if (!b || !CFStringGetCString(s, b, cap, kCFStringEncodingUTF8)) abort();
  return b;
}
CFStringRef ct_str(const char *s) {
  CFStringRef r = CFStringCreateWithCString(NULL, s, kCFStringEncodingUTF8);
  if (!r) abort();
  return r;
}
uint32_t ct_cp_at(const UniChar *t, CFIndex n, CFIndex i, int *units) {
  uint32_t c = t[i];
  if (c >= 0xD800 && c < 0xDC00 && i + 1 < n && t[i + 1] >= 0xDC00 && t[i + 1] < 0xE000) {
    if (units) *units = 2;
    return 0x10000 + ((c - 0xD800) << 10) + (t[i + 1] - 0xDC00);
  }
  if (units) *units = 1;
  return c;
}

/* ---- descriptors ---- */
static CTFontDescriptorRef desc_wrap(CFDictionaryRef attrs) {
  struct __CTFontDescriptor *d = ct_new(CT_DESC, sizeof(*d));
  d->attrs = CFDictionaryCreateMutableCopy(NULL, 0, attrs);
  return d;
}

CTFontDescriptorRef CTFontDescriptorCreateWithAttributes(CFDictionaryRef attributes) {
  ct_init();
  return desc_wrap(attributes);
}

CTFontDescriptorRef CTFontDescriptorCreateWithNameAndSize(CFStringRef name, CGFloat size) {
  ct_init();
  CFMutableDictionaryRef d = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  CFDictionarySetValue(d, kCTFontNameAttribute, name);
  if (size > 0) {
    CFNumberRef n = CFNumberCreate(NULL, kCFNumberCGFloatType, &size);
    CFDictionarySetValue(d, kCTFontSizeAttribute, n);
    CFRelease(n);
  }
  CTFontDescriptorRef r = desc_wrap(d);
  CFRelease(d);
  return r;
}

CTFontDescriptorRef CTFontDescriptorCreateCopyWithAttributes(CTFontDescriptorRef orig, CFDictionaryRef attributes) {
  CFMutableDictionaryRef d = CFDictionaryCreateMutableCopy(NULL, 0, orig->attrs);
  CFIndex n = CFDictionaryGetCount(attributes);
  const void **k = malloc(sizeof(void *) * (size_t)(n + 1)), **v = malloc(sizeof(void *) * (size_t)(n + 1));
  if (!k || !v) abort();
  CFDictionaryGetKeysAndValues(attributes, k, v);
  for (CFIndex i = 0; i < n; i++) CFDictionarySetValue(d, k[i], v[i]);
  free(k);
  free(v);
  CTFontDescriptorRef r = desc_wrap(d);
  CFRelease(d);
  return r;
}

CFDictionaryRef CTFontDescriptorCopyAttributes(CTFontDescriptorRef d) {
  return CFDictionaryCreateMutableCopy(NULL, 0, d->attrs);
}

CFTypeRef CTFontDescriptorCopyAttribute(CTFontDescriptorRef d, CFStringRef attribute) {
  CFTypeRef v = CFDictionaryGetValue(d->attrs, attribute);
  if (v) return CFRetain(v);
  /* Unresolved descriptors answer name-derived attributes after matching. */
  if (CFEqual(attribute, kCTFontSizeAttribute)) return NULL;
  CTFontDescriptorRef m = CTFontDescriptorCreateMatchingFontDescriptor(d, NULL);
  if (!m) return NULL;
  v = CFDictionaryGetValue(m->attrs, attribute);
  if (v) CFRetain(v);
  CFRelease(m);
  return v;
}

/* Resolve a descriptor to one registered face. Family + style beat name. */
static CTFace *desc_face(CTFontDescriptorRef d) {
  CFStringRef name = CFDictionaryGetValue(d->attrs, kCTFontNameAttribute);
  CFStringRef fam = CFDictionaryGetValue(d->attrs, kCTFontFamilyNameAttribute);
  CFStringRef sty = CFDictionaryGetValue(d->attrs, kCTFontStyleNameAttribute);
  if (name) return ct_face_find(name);
  if (fam) {
    char *fc = ct_cstr(fam), *sc = sty ? ct_cstr(sty) : NULL;
    CTFace *best = NULL;
    for (size_t i = 0; i < ct_face_count(); i++) {
      CTFace *f = ct_face_at(i);
      if (!f->registered || strcasecmp(f->family, fc)) continue;
      if (sc ? !strcasecmp(f->style, sc) : !strcasecmp(f->style, "Regular")) { best = f; break; }
      if (!best) best = f;
    }
    if (!best && !sc) best = ct_face_find_c(fc);
    free(fc);
    free(sc);
    return best;
  }
  return NULL;
}

CFDictionaryRef ct_face_attrs(CTFace *f, CFDictionaryRef extra); /* ct_font.c */

CTFontDescriptorRef CTFontDescriptorCreateMatchingFontDescriptor(CTFontDescriptorRef d, CFSetRef mandatory) {
  (void)mandatory;
  CTFace *f = desc_face(d);
  if (!f) return NULL;
  CFDictionaryRef a = ct_face_attrs(f, d->attrs);
  CTFontDescriptorRef r = desc_wrap(a);
  CFRelease(a);
  return r;
}

CFArrayRef CTFontDescriptorCreateMatchingFontDescriptors(CTFontDescriptorRef d, CFSetRef mandatory) {
  CTFontDescriptorRef m = CTFontDescriptorCreateMatchingFontDescriptor(d, mandatory);
  if (!m) return NULL;
  CFArrayRef a = CFArrayCreate(NULL, (const void **)&m, 1, &kCFTypeArrayCallBacks);
  CFRelease(m);
  return a;
}

/* ---- collections: every registered face ---- */
CTFontCollectionRef CTFontCollectionCreateFromAvailableFonts(CFDictionaryRef options) {
  (void)options;
  struct __CTFontCollection *c = ct_new(CT_COLLECTION, sizeof(*c));
  CFMutableArrayRef a = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
  for (size_t i = 0; i < ct_face_count(); i++) {
    CTFace *f = ct_face_at(i);
    if (!f->registered) continue;
    CFDictionaryRef at = ct_face_attrs(f, NULL);
    CTFontDescriptorRef d = desc_wrap(at);
    CFArrayAppendValue(a, d);
    CFRelease(d);
    CFRelease(at);
  }
  c->descs = a;
  return c;
}
CFArrayRef CTFontCollectionCreateMatchingFontDescriptors(CTFontCollectionRef c) {
  return CFArrayGetCount(c->descs) ? CFRetain(c->descs) : NULL;
}

/* ---- unsupported entry points ---- */
static const char *const unsupported[] = {
    "ct_line_create_truncated_line", "ct_line_create_justified_line", "ct_line_get_image_bounds",
    "ct_run_get_image_bounds",       "ct_paragraph_style_create",     "ct_font_copy_table",
    "ct_font_copy_variation_axes",   "ct_font_create_with_graphics",  "ct_frame_nonrect_path",
    "ct_font_vertical_orientation",  "ct_font_create_copy_attrs",
};
enum {
  U_TRUNC, U_JUST, U_LINE_IMG, U_RUN_IMG, U_PARA, U_TABLE, U_AXES, U_CGFONT, U_NONRECT, U_VERT, U_COPYATTRS,
};

const char *TirolCTUnsupportedName(unsigned i) {
  return i < sizeof(unsupported) / sizeof(unsupported[0]) ? unsupported[i] : NULL;
}

/* Guest: x16 = index, brk #0x4c12 (the L12 unsupported-trap convention);
 * the kernel reports T0 UNSUPPORTED <launch> <name>. Host: report and abort. */
_Noreturn void ct_unsupported(unsigned i) {
#if defined(__aarch64__) && defined(TIROL_GUEST)
  register unsigned long x16 __asm__("x16") = i;
  __asm__ volatile("brk #0x4c12" : : "r"(x16));
#endif
  fprintf(stderr, "Q03 UNSUPPORTED %s\n", TirolCTUnsupportedName(i));
  fflush(stderr);
  abort();
}

CTLineRef CTLineCreateTruncatedLine(CTLineRef l, double w, CTLineTruncationType t, CTLineRef tok) {
  (void)l; (void)w; (void)t; (void)tok;
  ct_unsupported(U_TRUNC);
}
CTLineRef CTLineCreateJustifiedLine(CTLineRef l, CGFloat f, double w) {
  (void)l; (void)f; (void)w;
  ct_unsupported(U_JUST);
}
CGRect CTLineGetImageBounds(CTLineRef l, CGContextRef c) {
  (void)l; (void)c;
  ct_unsupported(U_LINE_IMG);
}
CGRect CTRunGetImageBounds(CTRunRef r, CGContextRef c, CFRange g) {
  (void)r; (void)c; (void)g;
  ct_unsupported(U_RUN_IMG);
}
CTParagraphStyleRef CTParagraphStyleCreate(const void *s, size_t n) {
  (void)s; (void)n;
  ct_unsupported(U_PARA);
}
CFTypeRef CTFontCopyTable(CTFontRef f, uint32_t t, uint32_t o) {
  (void)f; (void)t; (void)o;
  ct_unsupported(U_TABLE);
}
CFArrayRef CTFontCopyVariationAxes(CTFontRef f) {
  (void)f;
  ct_unsupported(U_AXES);
}
CTFontRef CTFontCreateWithGraphicsFont(const void *g, CGFloat s, const CGAffineTransform *m, CTFontDescriptorRef a) {
  (void)g; (void)s; (void)m; (void)a;
  ct_unsupported(U_CGFONT);
}
_Noreturn void ct_unsupported_nonrect(void) { ct_unsupported(U_NONRECT); }
_Noreturn void ct_unsupported_vertical(void) { ct_unsupported(U_VERT); }
_Noreturn void ct_unsupported_copyattrs(void) { ct_unsupported(U_COPYATTRS); }
