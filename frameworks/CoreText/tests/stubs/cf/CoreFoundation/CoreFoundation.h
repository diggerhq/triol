/*
 * TEST STUB, not Tirol's CoreFoundation (ticket R03 owns frameworks/CoreFoundation).
 * The smallest CoreFoundation subset Q03's CoreText needs, with Apple's public
 * type names so the same CoreText sources build against the real CF later.
 * Original code; API shape from Apple's public documentation only.
 */
#ifndef TIROL_STUB_COREFOUNDATION_H
#define TIROL_STUB_COREFOUNDATION_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef long CFIndex;
typedef unsigned long CFTypeID;
typedef unsigned long CFHashCode;
typedef unsigned long CFOptionFlags;
typedef unsigned char Boolean;
typedef unsigned char UInt8;
typedef uint16_t UniChar;
typedef uint32_t UTF32Char;
typedef const void *CFTypeRef;
typedef const struct __CFAllocator *CFAllocatorRef;
typedef const struct __CFString *CFStringRef;
typedef struct __CFString *CFMutableStringRef;
typedef const struct __CFDictionary *CFDictionaryRef;
typedef struct __CFDictionary *CFMutableDictionaryRef;
typedef const struct __CFArray *CFArrayRef;
typedef struct __CFArray *CFMutableArrayRef;
typedef const struct __CFNumber *CFNumberRef;
typedef const struct __CFBoolean *CFBooleanRef;
typedef const struct __CFAttributedString *CFAttributedStringRef;
typedef struct __CFAttributedString *CFMutableAttributedStringRef;
typedef const struct __CFURL *CFURLRef;
typedef struct __CFError *CFErrorRef;
typedef const struct __CFCharacterSet *CFCharacterSetRef;
typedef const struct __CFData *CFDataRef;
typedef const struct __CFSet *CFSetRef;

typedef struct {
  CFIndex location;
  CFIndex length;
} CFRange;

static inline CFRange CFRangeMake(CFIndex loc, CFIndex len) {
  CFRange r = {loc, len};
  return r;
}

enum { kCFNotFound = -1 };
typedef enum { kCFCompareLessThan = -1, kCFCompareEqualTo = 0, kCFCompareGreaterThan = 1 } CFComparisonResult;

extern const CFAllocatorRef kCFAllocatorDefault;
extern const CFBooleanRef kCFBooleanTrue;
extern const CFBooleanRef kCFBooleanFalse;

CFTypeRef CFRetain(CFTypeRef cf);
void CFRelease(CFTypeRef cf);
CFIndex CFGetRetainCount(CFTypeRef cf);
CFTypeID CFGetTypeID(CFTypeRef cf);
Boolean CFEqual(CFTypeRef a, CFTypeRef b);
CFHashCode CFHash(CFTypeRef cf);

/* Runtime class registration, the shape of CF's CFRuntime.h (original code). */
typedef struct {
  CFTypeID _type;
  int32_t _rc;
} CFRuntimeBase;
typedef struct {
  const char *className;
  void (*finalize)(CFTypeRef cf);
  Boolean (*equal)(CFTypeRef a, CFTypeRef b);
  CFHashCode (*hash)(CFTypeRef cf);
} CFRuntimeClass;
CFTypeID _CFRuntimeRegisterClass(const CFRuntimeClass *cls);
/* Returns zeroed storage of sizeof(CFRuntimeBase) + extraBytes, retain count 1. */
CFTypeRef _CFRuntimeCreateInstance(CFAllocatorRef a, CFTypeID type, CFIndex extraBytes, unsigned char *category);

/* CFString: UTF-16 storage. */
typedef uint32_t CFStringEncoding;
enum { kCFStringEncodingUTF8 = 0x08000100, kCFStringEncodingASCII = 0x0600 };
CFTypeID CFStringGetTypeID(void);
CFStringRef CFStringCreateWithCString(CFAllocatorRef a, const char *s, CFStringEncoding enc);
CFStringRef CFStringCreateWithCharacters(CFAllocatorRef a, const UniChar *chars, CFIndex n);
CFStringRef CFStringCreateWithSubstring(CFAllocatorRef a, CFStringRef s, CFRange r);
CFIndex CFStringGetLength(CFStringRef s);
UniChar CFStringGetCharacterAtIndex(CFStringRef s, CFIndex i);
void CFStringGetCharacters(CFStringRef s, CFRange r, UniChar *buf);
const UniChar *CFStringGetCharactersPtr(CFStringRef s);
Boolean CFStringGetCString(CFStringRef s, char *buf, CFIndex size, CFStringEncoding enc);
CFComparisonResult CFStringCompare(CFStringRef a, CFStringRef b, CFOptionFlags opts);
enum { kCFCompareCaseInsensitive = 1 };
CFStringRef __CFStringMakeConstantString(const char *s);
#define CFSTR(s) __CFStringMakeConstantString("" s "")

/* CFDictionary / CFArray with CFType callbacks only. */
typedef struct { CFIndex version; } CFDictionaryKeyCallBacks;
typedef struct { CFIndex version; } CFDictionaryValueCallBacks;
typedef struct { CFIndex version; } CFArrayCallBacks;
extern const CFDictionaryKeyCallBacks kCFTypeDictionaryKeyCallBacks;
extern const CFDictionaryValueCallBacks kCFTypeDictionaryValueCallBacks;
extern const CFArrayCallBacks kCFTypeArrayCallBacks;
CFTypeID CFDictionaryGetTypeID(void);
CFDictionaryRef CFDictionaryCreate(CFAllocatorRef a, const void **keys, const void **values, CFIndex n,
                                   const CFDictionaryKeyCallBacks *kcb, const CFDictionaryValueCallBacks *vcb);
CFMutableDictionaryRef CFDictionaryCreateMutable(CFAllocatorRef a, CFIndex cap, const CFDictionaryKeyCallBacks *kcb,
                                                 const CFDictionaryValueCallBacks *vcb);
CFMutableDictionaryRef CFDictionaryCreateMutableCopy(CFAllocatorRef a, CFIndex cap, CFDictionaryRef d);
void CFDictionarySetValue(CFMutableDictionaryRef d, const void *key, const void *value);
const void *CFDictionaryGetValue(CFDictionaryRef d, const void *key);
CFIndex CFDictionaryGetCount(CFDictionaryRef d);
void CFDictionaryGetKeysAndValues(CFDictionaryRef d, const void **keys, const void **values);

CFTypeID CFArrayGetTypeID(void);
CFArrayRef CFArrayCreate(CFAllocatorRef a, const void **values, CFIndex n, const CFArrayCallBacks *cb);
CFMutableArrayRef CFArrayCreateMutable(CFAllocatorRef a, CFIndex cap, const CFArrayCallBacks *cb);
void CFArrayAppendValue(CFMutableArrayRef arr, const void *value);
CFIndex CFArrayGetCount(CFArrayRef arr);
const void *CFArrayGetValueAtIndex(CFArrayRef arr, CFIndex i);

/* CFNumber. */
typedef enum {
  kCFNumberSInt32Type = 3,
  kCFNumberSInt64Type = 4,
  kCFNumberFloat64Type = 6,
  kCFNumberIntType = 9,
  kCFNumberDoubleType = 13,
  kCFNumberCGFloatType = 16
} CFNumberType;
CFTypeID CFNumberGetTypeID(void);
CFNumberRef CFNumberCreate(CFAllocatorRef a, CFNumberType t, const void *value);
Boolean CFNumberGetValue(CFNumberRef n, CFNumberType t, void *value);

/* CFAttributedString. */
CFTypeID CFAttributedStringGetTypeID(void);
CFAttributedStringRef CFAttributedStringCreate(CFAllocatorRef a, CFStringRef s, CFDictionaryRef attrs);
CFMutableAttributedStringRef CFAttributedStringCreateMutable(CFAllocatorRef a, CFIndex maxLength);
void CFAttributedStringReplaceString(CFMutableAttributedStringRef as, CFRange r, CFStringRef replacement);
void CFAttributedStringSetAttribute(CFMutableAttributedStringRef as, CFRange r, CFStringRef key, CFTypeRef value);
CFStringRef CFAttributedStringGetString(CFAttributedStringRef as);
CFIndex CFAttributedStringGetLength(CFAttributedStringRef as);
CFDictionaryRef CFAttributedStringGetAttributes(CFAttributedStringRef as, CFIndex loc, CFRange *effective);
CFTypeRef CFAttributedStringGetAttribute(CFAttributedStringRef as, CFIndex loc, CFStringRef key, CFRange *effective);

/* CFURL: file paths only. */
CFURLRef CFURLCreateFromFileSystemRepresentation(CFAllocatorRef a, const uint8_t *buf, CFIndex len, Boolean isDir);
Boolean CFURLGetFileSystemRepresentation(CFURLRef u, Boolean resolve, uint8_t *buf, CFIndex max);
CFTypeID CFURLGetTypeID(void);

#ifdef __cplusplus
}
#endif
#endif
