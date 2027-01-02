/* Tirol CoreText internals (Q03). Original code. Not thread-safe yet: the
 * registry and class ids are process-global and initialised on first use. */
#ifndef TIROL_CT_INTERNAL_H
#define TIROL_CT_INTERNAL_H

#include <CoreText/CoreText.h>

#include <hb.h>
#include <ft2build.h>
#include FT_FREETYPE_H

/* One registered face (a file + face index). Lives for the process. */
typedef struct CTFace {
  char *path;
  long index;
  char *postscript, *family, *style, *full;
  unsigned upem;
  FT_Face ft;      /* unscaled, unhinted */
  hb_face_t *hbf;
  hb_font_t *hb;   /* scale = upem, so positions come out in font units */
  int registered;  /* still registered */
} CTFace;

struct __CTFontDescriptor {
  CFRuntimeBase base;
  CFDictionaryRef attrs;
};

struct __CTFont {
  CFRuntimeBase base;
  CTFace *face;
  CGFloat size;
  CGAffineTransform matrix;
  CTFontDescriptorRef desc; /* resolved: name, family, size, URL, cascade (if requested) */
};

struct __CTRun {
  CFRuntimeBase base;
  CFDictionaryRef attrs; /* the string attributes, with kCTFontAttributeName set to the font used */
  CTFontRef font;
  CFRange range;         /* UTF-16 string range (absolute) */
  uint8_t level;         /* bidi embedding level */
  CFIndex n;
  CGGlyph *glyphs;
  CGPoint *pos;          /* line coordinates */
  CGSize *adv;
  CFIndex *idx;          /* absolute UTF-16 string index of each glyph */
};

struct __CTLine {
  CFRuntimeBase base;
  CFRange range;
  CFMutableArrayRef runs; /* visual order */
  double width, ascent, descent, leading, trailingWS;
};

struct __CTTypesetter {
  CFRuntimeBase base;
  CFAttributedStringRef str;
};

struct __CTFramesetter {
  CFRuntimeBase base;
  CTTypesetterRef ts;
};

struct __CTFrame {
  CFRuntimeBase base;
  CFRange range, visible;
  CGPathRef path;
  CFMutableArrayRef lines;
  CGPoint *origins;
};

struct __CTFontCollection {
  CFRuntimeBase base;
  CFArrayRef descs;
};

/* Class ids and allocation. */
enum { CT_FONT, CT_DESC, CT_RUN, CT_LINE, CT_TYPESETTER, CT_FRAMESETTER, CT_FRAME, CT_COLLECTION, CT_NCLASSES };
CFTypeID ct_type(int cls);
void *ct_new(int cls, size_t size);

/* Registry (ct_registry.c). */
void ct_registry_init(void);
size_t ct_face_count(void);
CTFace *ct_face_at(size_t i);
CTFace *ct_face_find(CFStringRef name); /* PostScript, full or family name, then Apple alias */
CTFace *ct_face_find_c(const char *name);
const char *ct_alias(const char *appleName);
const char *const *ct_default_cascade(void); /* NULL-terminated PostScript names */
bool ct_face_has(CTFace *f, uint32_t cp);

/* Font helpers (ct_font.c). */
CTFontRef ct_font_create(CTFace *face, CGFloat size, const CGAffineTransform *m, CFArrayRef cascade);
CTFontRef ct_font_default(void); /* Helvetica 12 -> mapped */
CFArrayRef ct_font_cascade(CTFontRef f); /* the descriptor's kCTFontCascadeListAttribute or NULL */

/* Strings. */
char *ct_cstr(CFStringRef s); /* malloc'd UTF-8 */
CFStringRef ct_str(const char *s);
uint32_t ct_cp_at(const UniChar *t, CFIndex n, CFIndex i, int *units);

/* Lines (ct_line.c). */
CTFontRef ct_font_for_cp(CTFontRef f, uint32_t cp);
CTLineRef ct_line_create(CFAttributedStringRef as, CFRange range);
void ct_line_draw_at(CTLineRef line, CGContextRef ctx, CGFloat x, CGFloat y);

/* Unsupported entry points (ct_unsupported.c). */
_Noreturn void ct_unsupported(unsigned index);
_Noreturn void ct_unsupported_nonrect(void);
_Noreturn void ct_unsupported_vertical(void);
_Noreturn void ct_unsupported_copyattrs(void);
CFDictionaryRef ct_face_attrs(CTFace *f, CFDictionaryRef extra);

/* Negative-control build only (check.sh builds it as a separate binary):
 * TIROL_CT_FAULT_CLUSTER shapes with grapheme-level clusters, so combining
 * marks report their base's string index. Never set in a normal build. */
#ifndef TIROL_CT_FAULT_CLUSTER
#define TIROL_CT_FAULT_CLUSTER 0
#endif

#endif
