/* Q04 TEST STUB: a minimal CoreFoundation for host tests (Tirol original, not CF).
 * Single-threaded, refcounted, linear-search dictionaries; enough for ImageIO tests. */
#include <CoreFoundation/CoreFoundation.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { CFTypeID type; long rc; } Hdr;
#define MAXCLS 32
static TirolStubClass classes[MAXCLS];
static CFTypeID nclasses = 1; /* 0 is invalid */
static long live;

CFTypeID TirolStubRegisterClass(const TirolStubClass *cls) {
  if (nclasses >= MAXCLS) abort();
  classes[nclasses] = *cls;
  return nclasses++;
}
void *TirolStubCreateInstance(CFTypeID type, size_t size) {
  Hdr *h = calloc(1, size < sizeof(Hdr) ? sizeof(Hdr) : size);
  if (!h) abort();
  h->type = type; h->rc = 1; live++;
  return h;
}
long TirolStubLiveObjects(void) { return live; }

CFTypeRef CFRetain(CFTypeRef cf) {
  if (!cf) abort();
  Hdr *h = (Hdr *)cf;
  if (h->rc > 0) h->rc++;
  return cf;
}
void CFRelease(CFTypeRef cf) {
  if (!cf) abort();
  Hdr *h = (Hdr *)cf;
  if (h->rc <= 0) return; /* immortal constants */
  if (--h->rc == 0) {
    if (classes[h->type].finalize) classes[h->type].finalize(h);
    live--;
    free(h);
  }
}
CFIndex CFGetRetainCount(CFTypeRef cf) { return ((const Hdr *)cf)->rc; }
CFTypeID CFGetTypeID(CFTypeRef cf) { return ((const Hdr *)cf)->type; }

/* ---- classes */
static CFTypeID tString, tData, tNumber, tBoolean, tDict, tArray, tURL;
struct __CFString { Hdr h; size_t n; char *s; };
struct __CFData { Hdr h; size_t n, cap; UInt8 *p; };
struct __CFNumber { Hdr h; int isfloat; long long i; double d; };
struct __CFBoolean { Hdr h; int v; };
struct __CFDictionary { Hdr h; CFIndex n, cap; const void **k, **v; };
struct __CFArray { Hdr h; CFIndex n, cap; const void **v; };
struct __CFURL { Hdr h; char *path; };

static void fin_string(void *o) { free(((struct __CFString *)o)->s); }
static void fin_data(void *o) { free(((struct __CFData *)o)->p); }
static void fin_dict(void *o) {
  struct __CFDictionary *d = o;
  for (CFIndex i = 0; i < d->n; i++) { CFRelease(d->k[i]); CFRelease(d->v[i]); }
  free(d->k); free(d->v);
}
static void fin_array(void *o) {
  struct __CFArray *a = o;
  for (CFIndex i = 0; i < a->n; i++) CFRelease(a->v[i]);
  free(a->v);
}
static void fin_url(void *o) { free(((struct __CFURL *)o)->path); }

static struct __CFBoolean trueObj, falseObj;
const CFBooleanRef kCFBooleanTrue = &trueObj;
const CFBooleanRef kCFBooleanFalse = &falseObj;
const CFAllocatorRef kCFAllocatorDefault = NULL;
const CFDictionaryKeyCallBacks kCFTypeDictionaryKeyCallBacks = {0};
const CFDictionaryValueCallBacks kCFTypeDictionaryValueCallBacks = {0};
const CFArrayCallBacks kCFTypeArrayCallBacks = {0};

__attribute__((constructor(101))) static void init_classes(void) {
  static const TirolStubClass s = {"CFString", fin_string}, d = {"CFData", fin_data},
      n = {"CFNumber", NULL}, b = {"CFBoolean", NULL}, di = {"CFDictionary", fin_dict},
      a = {"CFArray", fin_array}, u = {"CFURL", fin_url};
  tString = TirolStubRegisterClass(&s); tData = TirolStubRegisterClass(&d);
  tNumber = TirolStubRegisterClass(&n); tBoolean = TirolStubRegisterClass(&b);
  tDict = TirolStubRegisterClass(&di); tArray = TirolStubRegisterClass(&a);
  tURL = TirolStubRegisterClass(&u);
  trueObj.h.type = falseObj.h.type = tBoolean; trueObj.v = 1;
}
CFTypeID CFStringGetTypeID(void) { return tString; }
CFTypeID CFDataGetTypeID(void) { return tData; }
CFTypeID CFNumberGetTypeID(void) { return tNumber; }
CFTypeID CFBooleanGetTypeID(void) { return tBoolean; }
CFTypeID CFDictionaryGetTypeID(void) { return tDict; }
CFTypeID CFArrayGetTypeID(void) { return tArray; }
CFTypeID CFURLGetTypeID(void) { return tURL; }

/* ---- strings */
static struct __CFString *mkstr(const char *s, size_t n) {
  struct __CFString *o = TirolStubCreateInstance(tString, sizeof *o);
  o->s = malloc(n + 1); memcpy(o->s, s, n); o->s[n] = 0; o->n = n;
  return o;
}
CFStringRef __CFStringMakeConstantString(const char *cstr) {
  static struct __CFString *pool[512]; static int np;
  for (int i = 0; i < np; i++) if (!strcmp(pool[i]->s, cstr)) return pool[i];
  if (np == 512) abort();
  struct __CFString *o = mkstr(cstr, strlen(cstr));
  o->h.rc = 0; live--; /* immortal, not counted */
  return pool[np++] = o;
}
CFStringRef CFStringCreateWithCString(CFAllocatorRef a, const char *s, CFStringEncoding e) {
  (void)a; (void)e; return mkstr(s, strlen(s));
}
CFStringRef CFStringCreateWithBytes(CFAllocatorRef a, const UInt8 *b, CFIndex n, CFStringEncoding e, Boolean x) {
  (void)a; (void)e; (void)x; return mkstr((const char *)b, (size_t)n);
}
Boolean CFStringGetCString(CFStringRef s, char *buf, CFIndex size, CFStringEncoding e) {
  (void)e;
  if ((CFIndex)s->n + 1 > size) return 0;
  memcpy(buf, s->s, s->n + 1); return 1;
}
const char *CFStringGetCStringPtr(CFStringRef s, CFStringEncoding e) { (void)e; return s->s; }
CFIndex CFStringGetLength(CFStringRef s) { return (CFIndex)s->n; }

/* ---- data */
CFMutableDataRef CFDataCreateMutable(CFAllocatorRef a, CFIndex cap) {
  (void)a; (void)cap; return TirolStubCreateInstance(tData, sizeof(struct __CFData));
}
void CFDataAppendBytes(CFMutableDataRef d, const UInt8 *b, CFIndex n) {
  if (n <= 0) return;
  if (d->n + (size_t)n > d->cap) {
    size_t c = d->cap ? d->cap : 64;
    while (c < d->n + (size_t)n) c *= 2;
    d->p = realloc(d->p, c); if (!d->p) abort(); d->cap = c;
  }
  memcpy(d->p + d->n, b, (size_t)n); d->n += (size_t)n;
}
void CFDataSetLength(CFMutableDataRef d, CFIndex n) {
  if ((size_t)n > d->n) { size_t old = d->n; UInt8 z = 0; for (size_t i = old; i < (size_t)n; i++) CFDataAppendBytes(d, &z, 1); }
  else d->n = (size_t)n;
}
CFDataRef CFDataCreate(CFAllocatorRef a, const UInt8 *b, CFIndex n) {
  CFMutableDataRef d = CFDataCreateMutable(a, n); CFDataAppendBytes(d, b, n); return d;
}
const UInt8 *CFDataGetBytePtr(CFDataRef d) { return d->p; }
UInt8 *CFDataGetMutableBytePtr(CFMutableDataRef d) { return d->p; }
CFIndex CFDataGetLength(CFDataRef d) { return (CFIndex)d->n; }

/* ---- numbers */
CFNumberRef CFNumberCreate(CFAllocatorRef a, CFNumberType t, const void *v) {
  (void)a;
  struct __CFNumber *o = TirolStubCreateInstance(tNumber, sizeof *o);
  switch (t) {
  case kCFNumberSInt8Type: o->i = *(const int8_t *)v; break;
  case kCFNumberSInt16Type: o->i = *(const int16_t *)v; break;
  case kCFNumberSInt32Type: case kCFNumberIntType: o->i = *(const int32_t *)v; break;
  case kCFNumberSInt64Type: case kCFNumberLongType: case kCFNumberLongLongType: case kCFNumberCFIndexType: o->i = *(const int64_t *)v; break;
  case kCFNumberFloat32Type: case kCFNumberFloatType: o->isfloat = 1; o->d = *(const float *)v; break;
  case kCFNumberFloat64Type: case kCFNumberDoubleType: o->isfloat = 1; o->d = *(const double *)v; break;
  default: abort();
  }
  if (!o->isfloat) o->d = (double)o->i; else o->i = (long long)o->d;
  return o;
}
Boolean CFNumberIsFloatType(CFNumberRef n) { return (Boolean)n->isfloat; }
Boolean CFNumberGetValue(CFNumberRef n, CFNumberType t, void *v) {
  switch (t) {
  case kCFNumberSInt8Type: *(int8_t *)v = (int8_t)n->i; break;
  case kCFNumberSInt16Type: *(int16_t *)v = (int16_t)n->i; break;
  case kCFNumberSInt32Type: case kCFNumberIntType: *(int32_t *)v = (int32_t)n->i; break;
  case kCFNumberSInt64Type: case kCFNumberLongType: case kCFNumberLongLongType: case kCFNumberCFIndexType: *(int64_t *)v = n->i; break;
  case kCFNumberFloat32Type: case kCFNumberFloatType: *(float *)v = (float)n->d; break;
  case kCFNumberFloat64Type: case kCFNumberDoubleType: *(double *)v = n->d; break;
  default: return 0;
  }
  return 1;
}
Boolean CFBooleanGetValue(CFBooleanRef b) { return (Boolean)b->v; }

/* ---- equality */
Boolean CFEqual(CFTypeRef a, CFTypeRef b) {
  if (a == b) return 1;
  if (!a || !b || CFGetTypeID(a) != CFGetTypeID(b)) return 0;
  CFTypeID t = CFGetTypeID(a);
  if (t == tString) { CFStringRef x = a, y = b; return x->n == y->n && !memcmp(x->s, y->s, x->n); }
  if (t == tData) { CFDataRef x = a, y = b; return x->n == y->n && (!x->n || !memcmp(x->p, y->p, x->n)); }
  if (t == tNumber) { CFNumberRef x = a, y = b; return x->isfloat || y->isfloat ? x->d == y->d : x->i == y->i; }
  return 0;
}

/* ---- dictionaries */
CFMutableDictionaryRef CFDictionaryCreateMutable(CFAllocatorRef a, CFIndex cap, const CFDictionaryKeyCallBacks *k, const CFDictionaryValueCallBacks *v) {
  (void)a; (void)cap; (void)k; (void)v;
  return TirolStubCreateInstance(tDict, sizeof(struct __CFDictionary));
}
static CFIndex dfind(CFDictionaryRef d, const void *key) {
  for (CFIndex i = 0; i < d->n; i++) if (CFEqual(d->k[i], key)) return i;
  return -1;
}
void CFDictionarySetValue(CFMutableDictionaryRef d, const void *key, const void *value) {
  CFRetain(value);
  CFIndex i = dfind(d, key);
  if (i >= 0) { CFRelease(d->v[i]); d->v[i] = value; return; }
  if (d->n == d->cap) {
    d->cap = d->cap ? d->cap * 2 : 8;
    d->k = realloc(d->k, sizeof(void *) * (size_t)d->cap); d->v = realloc(d->v, sizeof(void *) * (size_t)d->cap);
    if (!d->k || !d->v) abort();
  }
  d->k[d->n] = CFRetain(key); d->v[d->n++] = value;
}
CFDictionaryRef CFDictionaryCreate(CFAllocatorRef a, const void **keys, const void **values, CFIndex n, const CFDictionaryKeyCallBacks *k, const CFDictionaryValueCallBacks *v) {
  CFMutableDictionaryRef d = CFDictionaryCreateMutable(a, n, k, v);
  for (CFIndex i = 0; i < n; i++) CFDictionarySetValue(d, keys[i], values[i]);
  return d;
}
const void *CFDictionaryGetValue(CFDictionaryRef d, const void *key) {
  CFIndex i = dfind(d, key); return i < 0 ? NULL : d->v[i];
}
CFIndex CFDictionaryGetCount(CFDictionaryRef d) { return d->n; }
void CFDictionaryGetKeysAndValues(CFDictionaryRef d, const void **keys, const void **values) {
  for (CFIndex i = 0; i < d->n; i++) { if (keys) keys[i] = d->k[i]; if (values) values[i] = d->v[i]; }
}

/* ---- arrays */
CFMutableArrayRef CFArrayCreateMutable(CFAllocatorRef a, CFIndex cap, const CFArrayCallBacks *cb) {
  (void)a; (void)cap; (void)cb; return TirolStubCreateInstance(tArray, sizeof(struct __CFArray));
}
void CFArrayAppendValue(CFMutableArrayRef a, const void *v) {
  if (a->n == a->cap) { a->cap = a->cap ? a->cap * 2 : 8; a->v = realloc(a->v, sizeof(void *) * (size_t)a->cap); if (!a->v) abort(); }
  a->v[a->n++] = CFRetain(v);
}
CFIndex CFArrayGetCount(CFArrayRef a) { return a->n; }
const void *CFArrayGetValueAtIndex(CFArrayRef a, CFIndex i) { return (i < 0 || i >= a->n) ? NULL : a->v[i]; }

/* ---- URLs (file paths only) */
CFURLRef CFURLCreateFromFileSystemRepresentation(CFAllocatorRef a, const UInt8 *path, CFIndex n, Boolean isDir) {
  (void)a; (void)isDir;
  struct __CFURL *u = TirolStubCreateInstance(tURL, sizeof *u);
  u->path = malloc((size_t)n + 1); memcpy(u->path, path, (size_t)n); u->path[n] = 0;
  return u;
}
Boolean CFURLGetFileSystemRepresentation(CFURLRef u, Boolean resolve, UInt8 *buf, CFIndex max) {
  (void)resolve;
  size_t n = strlen(u->path);
  if ((CFIndex)n + 1 > max) return 0;
  memcpy(buf, u->path, n + 1); return 1;
}
