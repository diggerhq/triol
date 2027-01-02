/* Q04 TEST STUB of the CoreFoundation interface ImageIO needs (Tirol original).
 * Declarations follow the public CoreFoundation API (names, types, constant values
 * from public documentation). It exists only so frameworks/ImageIO builds and runs
 * on a Linux host before a Tirol CoreFoundation lands; see README "Stubs". */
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
typedef unsigned long CFOptionFlags;
typedef unsigned char Boolean;
typedef uint32_t UInt32;
typedef int32_t SInt32;
typedef uint8_t UInt8;
typedef const void *CFTypeRef;
typedef const struct __CFAllocator *CFAllocatorRef;
typedef const struct __CFString *CFStringRef;
typedef struct __CFString *CFMutableStringRef;
typedef const struct __CFData *CFDataRef;
typedef struct __CFData *CFMutableDataRef;
typedef const struct __CFDictionary *CFDictionaryRef;
typedef struct __CFDictionary *CFMutableDictionaryRef;
typedef const struct __CFArray *CFArrayRef;
typedef struct __CFArray *CFMutableArrayRef;
typedef const struct __CFNumber *CFNumberRef;
typedef const struct __CFBoolean *CFBooleanRef;
typedef const struct __CFURL *CFURLRef;
typedef struct { CFIndex location, length; } CFRange;
typedef uint32_t CFStringEncoding;
enum { kCFStringEncodingUTF8 = 0x08000100, kCFStringEncodingASCII = 0x0600 };
typedef enum {
  kCFNumberSInt8Type = 1, kCFNumberSInt16Type = 2, kCFNumberSInt32Type = 3,
  kCFNumberSInt64Type = 4, kCFNumberFloat32Type = 5, kCFNumberFloat64Type = 6,
  kCFNumberIntType = 9, kCFNumberLongType = 10, kCFNumberLongLongType = 11, kCFNumberFloatType = 12,
  kCFNumberDoubleType = 13, kCFNumberCFIndexType = 14
} CFNumberType;
typedef enum { kCFCompareLessThan = -1, kCFCompareEqualTo = 0, kCFCompareGreaterThan = 1 } CFComparisonResult;

/* Callback structs are opaque to ImageIO; only their addresses are passed. */
typedef struct { CFIndex version; const void *retain, *release, *copyDescription, *equal, *hash; } CFDictionaryKeyCallBacks;
typedef struct { CFIndex version; const void *retain, *release, *copyDescription, *equal; } CFDictionaryValueCallBacks;
typedef struct { CFIndex version; const void *retain, *release, *copyDescription, *equal; } CFArrayCallBacks;
extern const CFDictionaryKeyCallBacks kCFTypeDictionaryKeyCallBacks;
extern const CFDictionaryValueCallBacks kCFTypeDictionaryValueCallBacks;
extern const CFArrayCallBacks kCFTypeArrayCallBacks;
extern const CFAllocatorRef kCFAllocatorDefault;
extern const CFBooleanRef kCFBooleanTrue;
extern const CFBooleanRef kCFBooleanFalse;

CFTypeRef CFRetain(CFTypeRef cf);
void CFRelease(CFTypeRef cf);
CFIndex CFGetRetainCount(CFTypeRef cf);
CFTypeID CFGetTypeID(CFTypeRef cf);
Boolean CFEqual(CFTypeRef a, CFTypeRef b);

CFTypeID CFStringGetTypeID(void);
CFStringRef __CFStringMakeConstantString(const char *cstr);
#define CFSTR(s) __CFStringMakeConstantString("" s "")
CFStringRef CFStringCreateWithCString(CFAllocatorRef a, const char *s, CFStringEncoding e);
CFStringRef CFStringCreateWithBytes(CFAllocatorRef a, const UInt8 *bytes, CFIndex n, CFStringEncoding e, Boolean ext);
Boolean CFStringGetCString(CFStringRef s, char *buf, CFIndex size, CFStringEncoding e);
const char *CFStringGetCStringPtr(CFStringRef s, CFStringEncoding e);
CFIndex CFStringGetLength(CFStringRef s);

CFTypeID CFDataGetTypeID(void);
CFDataRef CFDataCreate(CFAllocatorRef a, const UInt8 *bytes, CFIndex n);
CFMutableDataRef CFDataCreateMutable(CFAllocatorRef a, CFIndex cap);
const UInt8 *CFDataGetBytePtr(CFDataRef d);
UInt8 *CFDataGetMutableBytePtr(CFMutableDataRef d);
CFIndex CFDataGetLength(CFDataRef d);
void CFDataAppendBytes(CFMutableDataRef d, const UInt8 *bytes, CFIndex n);
void CFDataSetLength(CFMutableDataRef d, CFIndex n);

CFTypeID CFNumberGetTypeID(void);
CFNumberRef CFNumberCreate(CFAllocatorRef a, CFNumberType t, const void *v);
Boolean CFNumberGetValue(CFNumberRef n, CFNumberType t, void *v);
Boolean CFNumberIsFloatType(CFNumberRef n);
CFTypeID CFBooleanGetTypeID(void);
Boolean CFBooleanGetValue(CFBooleanRef b);

CFTypeID CFDictionaryGetTypeID(void);
CFMutableDictionaryRef CFDictionaryCreateMutable(CFAllocatorRef a, CFIndex cap, const CFDictionaryKeyCallBacks *k, const CFDictionaryValueCallBacks *v);
CFDictionaryRef CFDictionaryCreate(CFAllocatorRef a, const void **keys, const void **values, CFIndex n, const CFDictionaryKeyCallBacks *k, const CFDictionaryValueCallBacks *v);
void CFDictionarySetValue(CFMutableDictionaryRef d, const void *key, const void *value);
const void *CFDictionaryGetValue(CFDictionaryRef d, const void *key);
CFIndex CFDictionaryGetCount(CFDictionaryRef d);
void CFDictionaryGetKeysAndValues(CFDictionaryRef d, const void **keys, const void **values);

CFTypeID CFArrayGetTypeID(void);
CFMutableArrayRef CFArrayCreateMutable(CFAllocatorRef a, CFIndex cap, const CFArrayCallBacks *cb);
void CFArrayAppendValue(CFMutableArrayRef a, const void *v);
CFIndex CFArrayGetCount(CFArrayRef a);
const void *CFArrayGetValueAtIndex(CFArrayRef a, CFIndex i);

CFTypeID CFURLGetTypeID(void);
CFURLRef CFURLCreateFromFileSystemRepresentation(CFAllocatorRef a, const UInt8 *path, CFIndex n, Boolean isDir);
Boolean CFURLGetFileSystemRepresentation(CFURLRef u, Boolean resolve, UInt8 *buf, CFIndex max);

/* Stub-only helper for tests: register a CF-style type and allocate an instance. */
typedef struct { const char *name; void (*finalize)(void *obj); } TirolStubClass;
CFTypeID TirolStubRegisterClass(const TirolStubClass *cls);
void *TirolStubCreateInstance(CFTypeID type, size_t size);
long TirolStubLiveObjects(void);

#ifdef __cplusplus
}
#endif
#endif
