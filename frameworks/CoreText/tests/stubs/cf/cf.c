/* TEST STUB CoreFoundation subset for Q03 (see CoreFoundation.h). Original code.
 * Single-threaded, no allocator support, abort() on allocation failure. */
#include <CoreFoundation/CoreFoundation.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void *xcalloc(size_t n, size_t sz) {
  void *p = calloc(n ? n : 1, sz ? sz : 1);
  if (!p) abort();
  return p;
}
static void *xrealloc(void *p, size_t sz) {
  p = realloc(p, sz ? sz : 1);
  if (!p) abort();
  return p;
}

/* ---- runtime ---- */
#define MAX_CLASSES 64
static const CFRuntimeClass *classes[MAX_CLASSES];
static CFTypeID nclasses = 1; /* 0 is invalid */

CFTypeID _CFRuntimeRegisterClass(const CFRuntimeClass *cls) {
  if (nclasses >= MAX_CLASSES) abort();
  classes[nclasses] = cls;
  return nclasses++;
}

CFTypeRef _CFRuntimeCreateInstance(CFAllocatorRef a, CFTypeID type, CFIndex extra, unsigned char *cat) {
  (void)a;
  (void)cat;
  if (type == 0 || type >= nclasses || extra < 0) abort();
  CFRuntimeBase *b = xcalloc(1, sizeof(CFRuntimeBase) + (size_t)extra);
  b->_type = type;
  b->_rc = 1;
  return b;
}

const CFAllocatorRef kCFAllocatorDefault = NULL;

CFTypeRef CFRetain(CFTypeRef cf) {
  if (!cf) abort();
  CFRuntimeBase *b = (CFRuntimeBase *)cf;
  if (b->_rc >= 0) b->_rc++; /* negative: immortal */
  return cf;
}

void CFRelease(CFTypeRef cf) {
  if (!cf) abort();
  CFRuntimeBase *b = (CFRuntimeBase *)cf;
  if (b->_rc < 0) return;
  if (b->_rc == 0) abort(); /* over-release */
  if (--b->_rc == 0) {
    const CFRuntimeClass *c = classes[b->_type];
    if (c->finalize) c->finalize(cf);
    free(b);
  }
}

CFIndex CFGetRetainCount(CFTypeRef cf) { return ((const CFRuntimeBase *)cf)->_rc; }
CFTypeID CFGetTypeID(CFTypeRef cf) { return ((const CFRuntimeBase *)cf)->_type; }

Boolean CFEqual(CFTypeRef a, CFTypeRef b) {
  if (a == b) return 1;
  if (!a || !b || CFGetTypeID(a) != CFGetTypeID(b)) return 0;
  const CFRuntimeClass *c = classes[CFGetTypeID(a)];
  return c->equal ? c->equal(a, b) : 0;
}

CFHashCode CFHash(CFTypeRef cf) {
  const CFRuntimeClass *c = classes[CFGetTypeID(cf)];
  return c->hash ? c->hash(cf) : (CFHashCode)(uintptr_t)cf;
}

/* ---- boolean ---- */
struct __CFBoolean {
  CFRuntimeBase base;
  int v;
};
static const CFRuntimeClass boolClass = {"CFBoolean", NULL, NULL, NULL};
static CFTypeID boolType;
static struct __CFBoolean trueObj, falseObj;
const CFBooleanRef kCFBooleanTrue = &trueObj;
const CFBooleanRef kCFBooleanFalse = &falseObj;

/* ---- string ---- */
struct __CFString {
  CFRuntimeBase base;
  CFIndex len;
  UniChar *chars;
};
static void strFinalize(CFTypeRef cf) { free(((struct __CFString *)cf)->chars); }
static Boolean strEqual(CFTypeRef a, CFTypeRef b) {
  const struct __CFString *x = a, *y = b;
  return x->len == y->len && memcmp(x->chars, y->chars, (size_t)x->len * 2) == 0;
}
static CFHashCode strHash(CFTypeRef cf) {
  const struct __CFString *s = cf;
  CFHashCode h = 1469598103934665603ul;
  for (CFIndex i = 0; i < s->len; i++) h = (h ^ s->chars[i]) * 1099511628211ul;
  return h;
}
static const CFRuntimeClass strClass = {"CFString", strFinalize, strEqual, strHash};
static CFTypeID strType, dictType, arrType, numType, asType, urlType;

static const CFRuntimeClass dictClass, arrClass, numClass, asClass, urlClass;

__attribute__((constructor(101))) static void cfInit(void) {
  boolType = _CFRuntimeRegisterClass(&boolClass);
  trueObj.base._type = falseObj.base._type = boolType;
  trueObj.base._rc = falseObj.base._rc = -1;
  trueObj.v = 1;
  strType = _CFRuntimeRegisterClass(&strClass);
  dictType = _CFRuntimeRegisterClass(&dictClass);
  arrType = _CFRuntimeRegisterClass(&arrClass);
  numType = _CFRuntimeRegisterClass(&numClass);
  asType = _CFRuntimeRegisterClass(&asClass);
  urlType = _CFRuntimeRegisterClass(&urlClass);
}

CFTypeID CFStringGetTypeID(void) { return strType; }

static struct __CFString *newString(CFIndex len) {
  struct __CFString *s = (struct __CFString *)_CFRuntimeCreateInstance(NULL, strType, sizeof(*s) - sizeof(CFRuntimeBase), NULL);
  s->len = len;
  s->chars = xcalloc((size_t)len + 1, sizeof(UniChar));
  return s;
}

CFStringRef CFStringCreateWithCharacters(CFAllocatorRef a, const UniChar *chars, CFIndex n) {
  (void)a;
  struct __CFString *s = newString(n);
  if (n) memcpy(s->chars, chars, (size_t)n * 2);
  return s;
}

/* Strict UTF-8 decode to UTF-16; returns NULL on malformed input. */
CFStringRef CFStringCreateWithCString(CFAllocatorRef a, const char *cs, CFStringEncoding enc) {
  (void)a;
  (void)enc;
  const unsigned char *p = (const unsigned char *)cs;
  size_t n = strlen(cs);
  UniChar *buf = xcalloc(n * 2 + 1, sizeof(UniChar));
  CFIndex o = 0;
  for (size_t i = 0; i < n;) {
    uint32_t c = p[i], need = 0;
    if (c < 0x80) need = 0;
    else if ((c & 0xE0) == 0xC0) { c &= 0x1F; need = 1; }
    else if ((c & 0xF0) == 0xE0) { c &= 0x0F; need = 2; }
    else if ((c & 0xF8) == 0xF0) { c &= 0x07; need = 3; }
    else goto bad;
    for (uint32_t k = 1; k <= need; k++) {
      if (i + k >= n || (p[i + k] & 0xC0) != 0x80) goto bad;
      c = (c << 6) | (p[i + k] & 0x3F);
    }
    i += need + 1;
    if (c >= 0x10000) {
      c -= 0x10000;
      buf[o++] = (UniChar)(0xD800 + (c >> 10));
      buf[o++] = (UniChar)(0xDC00 + (c & 0x3FF));
    } else {
      buf[o++] = (UniChar)c;
    }
  }
  CFStringRef s = CFStringCreateWithCharacters(NULL, buf, o);
  free(buf);
  return s;
bad:
  free(buf);
  return NULL;
}

CFStringRef CFStringCreateWithSubstring(CFAllocatorRef a, CFStringRef s, CFRange r) {
  if (r.location < 0 || r.length < 0 || r.location + r.length > s->len) abort();
  return CFStringCreateWithCharacters(a, s->chars + r.location, r.length);
}

CFIndex CFStringGetLength(CFStringRef s) { return s->len; }
UniChar CFStringGetCharacterAtIndex(CFStringRef s, CFIndex i) {
  if (i < 0 || i >= s->len) abort();
  return s->chars[i];
}
void CFStringGetCharacters(CFStringRef s, CFRange r, UniChar *buf) {
  if (r.location < 0 || r.length < 0 || r.location + r.length > s->len) abort();
  memcpy(buf, s->chars + r.location, (size_t)r.length * 2);
}
const UniChar *CFStringGetCharactersPtr(CFStringRef s) { return s->chars; }

Boolean CFStringGetCString(CFStringRef s, char *buf, CFIndex size, CFStringEncoding enc) {
  (void)enc;
  CFIndex o = 0;
  for (CFIndex i = 0; i < s->len; i++) {
    uint32_t c = s->chars[i];
    if (c >= 0xD800 && c < 0xDC00 && i + 1 < s->len) {
      c = 0x10000 + ((c - 0xD800) << 10) + (s->chars[++i] - 0xDC00);
    }
    unsigned char t[4];
    int k;
    if (c < 0x80) { t[0] = (unsigned char)c; k = 1; }
    else if (c < 0x800) { t[0] = 0xC0 | (c >> 6); t[1] = 0x80 | (c & 0x3F); k = 2; }
    else if (c < 0x10000) { t[0] = 0xE0 | (c >> 12); t[1] = 0x80 | ((c >> 6) & 0x3F); t[2] = 0x80 | (c & 0x3F); k = 3; }
    else { t[0] = 0xF0 | (c >> 18); t[1] = 0x80 | ((c >> 12) & 0x3F); t[2] = 0x80 | ((c >> 6) & 0x3F); t[3] = 0x80 | (c & 0x3F); k = 4; }
    if (o + k + 1 > size) return 0;
    memcpy(buf + o, t, (size_t)k);
    o += k;
  }
  if (size < 1) return 0;
  buf[o] = 0;
  return 1;
}

static UniChar fold(UniChar c) { return (c >= 'A' && c <= 'Z') ? (UniChar)(c + 32) : c; }
CFComparisonResult CFStringCompare(CFStringRef a, CFStringRef b, CFOptionFlags opts) {
  CFIndex n = a->len < b->len ? a->len : b->len;
  for (CFIndex i = 0; i < n; i++) {
    UniChar x = a->chars[i], y = b->chars[i];
    if (opts & kCFCompareCaseInsensitive) { x = fold(x); y = fold(y); }
    if (x != y) return x < y ? kCFCompareLessThan : kCFCompareGreaterThan;
  }
  if (a->len == b->len) return kCFCompareEqualTo;
  return a->len < b->len ? kCFCompareLessThan : kCFCompareGreaterThan;
}

/* Constant strings are interned forever (immortal). */
static struct {
  const char *key;
  CFStringRef s;
} *consts;
static size_t nconsts;
CFStringRef __CFStringMakeConstantString(const char *cs) {
  for (size_t i = 0; i < nconsts; i++)
    if (strcmp(consts[i].key, cs) == 0) return consts[i].s;
  CFStringRef s = CFStringCreateWithCString(NULL, cs, kCFStringEncodingUTF8);
  if (!s) abort();
  ((CFRuntimeBase *)s)->_rc = -1;
  consts = xrealloc(consts, (nconsts + 1) * sizeof(*consts));
  consts[nconsts].key = strdup(cs);
  consts[nconsts].s = s;
  return consts[nconsts++].s;
}

/* ---- dictionary (linear) ---- */
struct __CFDictionary {
  CFRuntimeBase base;
  CFIndex n, cap;
  const void **k, **v;
};
static void dictFinalize(CFTypeRef cf) {
  struct __CFDictionary *d = (struct __CFDictionary *)cf;
  for (CFIndex i = 0; i < d->n; i++) { CFRelease(d->k[i]); CFRelease(d->v[i]); }
  free(d->k);
  free(d->v);
}
static Boolean dictEqual(CFTypeRef a, CFTypeRef b) {
  CFDictionaryRef x = a, y = b;
  if (x->n != y->n) return 0;
  for (CFIndex i = 0; i < x->n; i++) {
    const void *o = CFDictionaryGetValue(y, x->k[i]);
    if (!o || !CFEqual(o, x->v[i])) return 0;
  }
  return 1;
}
static const CFRuntimeClass dictClass = {"CFDictionary", dictFinalize, dictEqual, NULL};
const CFDictionaryKeyCallBacks kCFTypeDictionaryKeyCallBacks = {0};
const CFDictionaryValueCallBacks kCFTypeDictionaryValueCallBacks = {0};
const CFArrayCallBacks kCFTypeArrayCallBacks = {0};
CFTypeID CFDictionaryGetTypeID(void) { return dictType; }

CFMutableDictionaryRef CFDictionaryCreateMutable(CFAllocatorRef a, CFIndex cap, const CFDictionaryKeyCallBacks *kcb,
                                                 const CFDictionaryValueCallBacks *vcb) {
  (void)a; (void)cap; (void)kcb; (void)vcb;
  return (CFMutableDictionaryRef)_CFRuntimeCreateInstance(NULL, dictType, sizeof(struct __CFDictionary) - sizeof(CFRuntimeBase), NULL);
}
void CFDictionarySetValue(CFMutableDictionaryRef d, const void *key, const void *value) {
  if (!key || !value) abort();
  CFRetain(value);
  for (CFIndex i = 0; i < d->n; i++)
    if (CFEqual(d->k[i], key)) { CFRelease(d->v[i]); d->v[i] = value; return; }
  if (d->n == d->cap) {
    d->cap = d->cap ? d->cap * 2 : 4;
    d->k = xrealloc(d->k, (size_t)d->cap * sizeof(void *));
    d->v = xrealloc(d->v, (size_t)d->cap * sizeof(void *));
  }
  d->k[d->n] = CFRetain(key);
  d->v[d->n++] = value;
}
CFDictionaryRef CFDictionaryCreate(CFAllocatorRef a, const void **keys, const void **values, CFIndex n,
                                   const CFDictionaryKeyCallBacks *kcb, const CFDictionaryValueCallBacks *vcb) {
  CFMutableDictionaryRef d = CFDictionaryCreateMutable(a, n, kcb, vcb);
  for (CFIndex i = 0; i < n; i++) CFDictionarySetValue(d, keys[i], values[i]);
  return d;
}
CFMutableDictionaryRef CFDictionaryCreateMutableCopy(CFAllocatorRef a, CFIndex cap, CFDictionaryRef src) {
  CFMutableDictionaryRef d = CFDictionaryCreateMutable(a, cap, NULL, NULL);
  if (src)
    for (CFIndex i = 0; i < src->n; i++) CFDictionarySetValue(d, src->k[i], src->v[i]);
  return d;
}
const void *CFDictionaryGetValue(CFDictionaryRef d, const void *key) {
  if (!d) return NULL;
  for (CFIndex i = 0; i < d->n; i++)
    if (CFEqual(d->k[i], key)) return d->v[i];
  return NULL;
}
CFIndex CFDictionaryGetCount(CFDictionaryRef d) { return d ? d->n : 0; }
void CFDictionaryGetKeysAndValues(CFDictionaryRef d, const void **keys, const void **values) {
  for (CFIndex i = 0; i < d->n; i++) {
    if (keys) keys[i] = d->k[i];
    if (values) values[i] = d->v[i];
  }
}

/* ---- array ---- */
struct __CFArray {
  CFRuntimeBase base;
  CFIndex n, cap;
  const void **v;
};
static void arrFinalize(CFTypeRef cf) {
  struct __CFArray *a = (struct __CFArray *)cf;
  for (CFIndex i = 0; i < a->n; i++) CFRelease(a->v[i]);
  free(a->v);
}
static Boolean arrEqual(CFTypeRef a, CFTypeRef b) {
  CFArrayRef x = a, y = b;
  if (x->n != y->n) return 0;
  for (CFIndex i = 0; i < x->n; i++)
    if (!CFEqual(x->v[i], y->v[i])) return 0;
  return 1;
}
static const CFRuntimeClass arrClass = {"CFArray", arrFinalize, arrEqual, NULL};
CFTypeID CFArrayGetTypeID(void) { return arrType; }
CFMutableArrayRef CFArrayCreateMutable(CFAllocatorRef a, CFIndex cap, const CFArrayCallBacks *cb) {
  (void)a; (void)cap; (void)cb;
  return (CFMutableArrayRef)_CFRuntimeCreateInstance(NULL, arrType, sizeof(struct __CFArray) - sizeof(CFRuntimeBase), NULL);
}
void CFArrayAppendValue(CFMutableArrayRef a, const void *value) {
  if (!value) abort();
  if (a->n == a->cap) {
    a->cap = a->cap ? a->cap * 2 : 4;
    a->v = xrealloc(a->v, (size_t)a->cap * sizeof(void *));
  }
  a->v[a->n++] = CFRetain(value);
}
CFArrayRef CFArrayCreate(CFAllocatorRef al, const void **values, CFIndex n, const CFArrayCallBacks *cb) {
  CFMutableArrayRef a = CFArrayCreateMutable(al, n, cb);
  for (CFIndex i = 0; i < n; i++) CFArrayAppendValue(a, values[i]);
  return a;
}
CFIndex CFArrayGetCount(CFArrayRef a) { return a ? a->n : 0; }
const void *CFArrayGetValueAtIndex(CFArrayRef a, CFIndex i) {
  if (i < 0 || i >= a->n) abort();
  return a->v[i];
}

/* ---- number (stored as double or int64) ---- */
struct __CFNumber {
  CFRuntimeBase base;
  int isFloat;
  double d;
  int64_t i;
};
static Boolean numEqual(CFTypeRef a, CFTypeRef b) {
  CFNumberRef x = a, y = b;
  return x->isFloat || y->isFloat ? (x->isFloat ? x->d : (double)x->i) == (y->isFloat ? y->d : (double)y->i) : x->i == y->i;
}
static const CFRuntimeClass numClass = {"CFNumber", NULL, numEqual, NULL};
CFTypeID CFNumberGetTypeID(void) { return numType; }
CFNumberRef CFNumberCreate(CFAllocatorRef a, CFNumberType t, const void *value) {
  (void)a;
  struct __CFNumber *n = (struct __CFNumber *)_CFRuntimeCreateInstance(NULL, numType, sizeof(*n) - sizeof(CFRuntimeBase), NULL);
  switch (t) {
    case kCFNumberSInt32Type: case kCFNumberIntType: n->i = *(const int32_t *)value; break;
    case kCFNumberSInt64Type: n->i = *(const int64_t *)value; break;
    case kCFNumberFloat64Type: case kCFNumberDoubleType: case kCFNumberCGFloatType:
      n->isFloat = 1; n->d = *(const double *)value; break;
    default: abort();
  }
  return n;
}
Boolean CFNumberGetValue(CFNumberRef n, CFNumberType t, void *value) {
  double d = n->isFloat ? n->d : (double)n->i;
  int64_t i = n->isFloat ? (int64_t)n->d : n->i;
  switch (t) {
    case kCFNumberSInt32Type: case kCFNumberIntType: *(int32_t *)value = (int32_t)i; break;
    case kCFNumberSInt64Type: *(int64_t *)value = i; break;
    case kCFNumberFloat64Type: case kCFNumberDoubleType: case kCFNumberCGFloatType: *(double *)value = d; break;
    default: return 0;
  }
  return 1;
}

/* ---- attributed string: runs of (start, len, dict) covering [0, len) ---- */
struct asRun {
  CFIndex start, len;
  CFDictionaryRef attrs;
};
struct __CFAttributedString {
  CFRuntimeBase base;
  CFStringRef str;
  CFIndex nruns;
  struct asRun *runs;
};
static void asFinalize(CFTypeRef cf) {
  struct __CFAttributedString *as = (struct __CFAttributedString *)cf;
  for (CFIndex i = 0; i < as->nruns; i++) CFRelease(as->runs[i].attrs);
  free(as->runs);
  CFRelease(as->str);
}
static const CFRuntimeClass asClass = {"CFAttributedString", asFinalize, NULL, NULL};
CFTypeID CFAttributedStringGetTypeID(void) { return asType; }

CFMutableAttributedStringRef CFAttributedStringCreateMutable(CFAllocatorRef a, CFIndex maxLength) {
  (void)a; (void)maxLength;
  struct __CFAttributedString *as = (struct __CFAttributedString *)_CFRuntimeCreateInstance(NULL, asType, sizeof(*as) - sizeof(CFRuntimeBase), NULL);
  as->str = CFStringCreateWithCharacters(NULL, NULL, 0);
  return as;
}

/* Insert a run boundary at loc (0 < loc < len). */
static void asSplit(struct __CFAttributedString *as, CFIndex loc) {
  for (CFIndex i = 0; i < as->nruns; i++) {
    struct asRun *r = &as->runs[i];
    if (loc > r->start && loc < r->start + r->len) {
      as->runs = xrealloc(as->runs, (size_t)(as->nruns + 1) * sizeof(struct asRun));
      r = &as->runs[i];
      memmove(r + 1, r, (size_t)(as->nruns - i) * sizeof(struct asRun));
      as->nruns++;
      CFIndex left = loc - r->start;
      r[1].start = loc;
      r[1].len = r->len - left;
      r[1].attrs = CFRetain(r->attrs);
      r->len = left;
      return;
    }
  }
}

/* Only whole-string replacement of an empty string or of the full range is supported by the stub. */
void CFAttributedStringReplaceString(CFMutableAttributedStringRef as, CFRange r, CFStringRef repl) {
  if (r.location == as->str->len && r.length == 0 && as->str->len > 0) { /* append: new text gets empty attributes */
    if (!repl->len) return;
    CFIndex n = as->str->len;
    UniChar *c = xrealloc(NULL, sizeof(UniChar) * (size_t)(n + repl->len));
    memcpy(c, as->str->chars, sizeof(UniChar) * (size_t)n);
    memcpy(c + n, repl->chars, sizeof(UniChar) * (size_t)repl->len);
    CFStringRef ns = CFStringCreateWithCharacters(NULL, c, n + repl->len);
    free(c);
    CFRelease(as->str);
    as->str = ns;
    as->runs = xrealloc(as->runs, sizeof(struct asRun) * (size_t)(as->nruns + 1));
    as->runs[as->nruns].start = n;
    as->runs[as->nruns].len = repl->len;
    as->runs[as->nruns].attrs = CFDictionaryCreateMutable(NULL, 0, NULL, NULL);
    as->nruns++;
    return;
  }
  if (r.location != 0 || r.length != as->str->len) abort(); /* stub: only whole-string replace or append */
  for (CFIndex i = 0; i < as->nruns; i++) CFRelease(as->runs[i].attrs);
  CFRelease(as->str);
  as->str = CFStringCreateWithCharacters(NULL, repl->chars, repl->len);
  as->nruns = repl->len ? 1 : 0;
  as->runs = xrealloc(as->runs, sizeof(struct asRun));
  as->runs[0].start = 0;
  as->runs[0].len = repl->len;
  as->runs[0].attrs = CFDictionaryCreateMutable(NULL, 0, NULL, NULL);
}

void CFAttributedStringSetAttribute(CFMutableAttributedStringRef as, CFRange r, CFStringRef key, CFTypeRef value) {
  if (r.location < 0 || r.length < 0 || r.location + r.length > as->str->len) abort();
  if (r.length == 0) return;
  asSplit(as, r.location);
  asSplit(as, r.location + r.length);
  for (CFIndex i = 0; i < as->nruns; i++) {
    struct asRun *run = &as->runs[i];
    if (run->start >= r.location && run->start + run->len <= r.location + r.length) {
      CFMutableDictionaryRef d = CFDictionaryCreateMutableCopy(NULL, 0, run->attrs);
      CFDictionarySetValue(d, key, value);
      CFRelease(run->attrs);
      run->attrs = d;
    }
  }
}

CFAttributedStringRef CFAttributedStringCreate(CFAllocatorRef a, CFStringRef s, CFDictionaryRef attrs) {
  CFMutableAttributedStringRef as = CFAttributedStringCreateMutable(a, 0);
  CFAttributedStringReplaceString(as, CFRangeMake(0, 0), s);
  if (attrs && as->nruns) {
    CFRelease(as->runs[0].attrs);
    as->runs[0].attrs = CFDictionaryCreateMutableCopy(NULL, 0, attrs);
  }
  return as;
}

CFStringRef CFAttributedStringGetString(CFAttributedStringRef as) { return as->str; }
CFIndex CFAttributedStringGetLength(CFAttributedStringRef as) { return as->str->len; }

/* Effective range merges adjacent runs with equal attributes, as CF does. */
CFDictionaryRef CFAttributedStringGetAttributes(CFAttributedStringRef as, CFIndex loc, CFRange *eff) {
  if (loc < 0 || loc >= as->str->len) abort();
  for (CFIndex i = 0; i < as->nruns; i++) {
    const struct asRun *r = &as->runs[i];
    if (loc >= r->start && loc < r->start + r->len) {
      if (eff) {
        CFIndex lo = i, hi = i;
        while (lo > 0 && CFEqual(as->runs[lo - 1].attrs, r->attrs)) lo--;
        while (hi + 1 < as->nruns && CFEqual(as->runs[hi + 1].attrs, r->attrs)) hi++;
        eff->location = as->runs[lo].start;
        eff->length = as->runs[hi].start + as->runs[hi].len - eff->location;
      }
      return r->attrs;
    }
  }
  abort();
}
CFTypeRef CFAttributedStringGetAttribute(CFAttributedStringRef as, CFIndex loc, CFStringRef key, CFRange *eff) {
  CFDictionaryRef d = CFAttributedStringGetAttributes(as, loc, eff);
  return CFDictionaryGetValue(d, key);
}

/* ---- URL: a file path ---- */
struct __CFURL {
  CFRuntimeBase base;
  char *path;
};
static void urlFinalize(CFTypeRef cf) { free(((struct __CFURL *)cf)->path); }
static Boolean urlEqual(CFTypeRef a, CFTypeRef b) { return strcmp(((CFURLRef)a)->path, ((CFURLRef)b)->path) == 0; }
static const CFRuntimeClass urlClass = {"CFURL", urlFinalize, urlEqual, NULL};
CFTypeID CFURLGetTypeID(void) { return urlType; }
CFURLRef CFURLCreateFromFileSystemRepresentation(CFAllocatorRef a, const uint8_t *buf, CFIndex len, Boolean isDir) {
  (void)a; (void)isDir;
  struct __CFURL *u = (struct __CFURL *)_CFRuntimeCreateInstance(NULL, urlType, sizeof(*u) - sizeof(CFRuntimeBase), NULL);
  u->path = xcalloc((size_t)len + 1, 1);
  memcpy(u->path, buf, (size_t)len);
  return u;
}
Boolean CFURLGetFileSystemRepresentation(CFURLRef u, Boolean resolve, uint8_t *buf, CFIndex max) {
  (void)resolve;
  size_t n = strlen(u->path);
  if ((CFIndex)n + 1 > max) return 0;
  memcpy(buf, u->path, n + 1);
  return 1;
}
