/* Minimal CoreFoundation API declarations for the R03 probe.
 * Tirol-original (R03), Apache-2.0, written from the public CF API
 * (function names, argument order, constants); no SDK header is used.
 * Values of constants are public ABI facts listed in PROVENANCE.json. */
#ifndef R03_CF_API_H
#define R03_CF_API_H
typedef unsigned char Boolean;
typedef long CFIndex;
typedef unsigned long CFOptionFlags, CFTypeID, CFHashCode;
typedef unsigned int CFStringEncoding;
typedef double CFTimeInterval, CFAbsoluteTime;
typedef signed long CFComparisonResult;
typedef const void *CFTypeRef;
typedef const struct __CFAllocator *CFAllocatorRef;
typedef const struct __CFString *CFStringRef;
typedef struct __CFString *CFMutableStringRef;
typedef const struct __CFArray *CFArrayRef;
typedef struct __CFArray *CFMutableArrayRef;
typedef const struct __CFDictionary *CFDictionaryRef;
typedef struct __CFDictionary *CFMutableDictionaryRef;
typedef const struct __CFNumber *CFNumberRef;
typedef const struct __CFBoolean *CFBooleanRef;
typedef const struct __CFData *CFDataRef;
typedef const struct __CFError *CFErrorRef;
typedef struct __CFRunLoop *CFRunLoopRef;
typedef struct __CFRunLoopTimer *CFRunLoopTimerRef;
typedef CFTypeRef CFPropertyListRef;
typedef struct { CFIndex location, length; } CFRange;

typedef const void *(*CFArrayRetainCallBack)(CFAllocatorRef, const void *);
typedef struct { CFIndex version; void *retain, *release, *copyDescription, *equal; } CFArrayCallBacks;
typedef struct { CFIndex version; void *retain, *release, *copyDescription, *equal, *hash; } CFDictionaryKeyCallBacks;
typedef struct { CFIndex version; void *retain, *release, *copyDescription, *equal; } CFDictionaryValueCallBacks;
typedef struct { CFIndex version; void *info; void *retain, *release, *copyDescription; } CFRunLoopTimerContext;
typedef void (*CFRunLoopTimerCallBack)(CFRunLoopTimerRef timer, void *info);
typedef CFComparisonResult (*CFComparatorFunction)(const void *a, const void *b, void *ctx);

extern const CFArrayCallBacks kCFTypeArrayCallBacks;
extern const CFDictionaryKeyCallBacks kCFTypeDictionaryKeyCallBacks;
extern const CFDictionaryValueCallBacks kCFTypeDictionaryValueCallBacks;
extern const CFBooleanRef kCFBooleanTrue, kCFBooleanFalse;
extern const CFStringRef kCFRunLoopDefaultMode;

enum { kCFStringEncodingUTF8 = 0x08000100 };
enum { kCFNumberSInt64Type = 4, kCFNumberDoubleType = 13 };
enum { kCFCompareEqualTo = 0, kCFCompareCaseInsensitive = 1 };
enum { kCFPropertyListImmutable = 0 };
enum { kCFPropertyListXMLFormat_v1_0 = 100, kCFPropertyListBinaryFormat_v1_0 = 200 };
enum { kCFRunLoopRunFinished = 1, kCFRunLoopRunStopped = 2, kCFRunLoopRunTimedOut = 3 };

#define CFSTR(s) ((CFStringRef)__builtin___CFStringMakeConstantString("" s ""))

void CFRelease(CFTypeRef);
CFTypeRef CFRetain(CFTypeRef);
Boolean CFEqual(CFTypeRef, CFTypeRef);
CFTypeID CFGetTypeID(CFTypeRef);
CFTypeID CFStringGetTypeID(void);
CFTypeID CFArrayGetTypeID(void);
CFTypeID CFDictionaryGetTypeID(void);
CFIndex CFStringGetLength(CFStringRef);
CFStringRef CFStringCreateWithCString(CFAllocatorRef, const char *, CFStringEncoding);
CFMutableStringRef CFStringCreateMutableCopy(CFAllocatorRef, CFIndex, CFStringRef);
void CFStringAppend(CFMutableStringRef, CFStringRef);
void CFStringUppercase(CFMutableStringRef, const void *locale);
CFStringRef CFStringCreateWithFormat(CFAllocatorRef, CFDictionaryRef, CFStringRef, ...);
CFComparisonResult CFStringCompare(CFStringRef, CFStringRef, CFOptionFlags);
CFRange CFStringFind(CFStringRef, CFStringRef, CFOptionFlags);
Boolean CFStringGetCString(CFStringRef, char *, CFIndex, CFStringEncoding);
CFArrayRef CFStringCreateArrayBySeparatingStrings(CFAllocatorRef, CFStringRef, CFStringRef);
CFStringRef CFStringCreateByCombiningStrings(CFAllocatorRef, CFArrayRef, CFStringRef);
CFMutableArrayRef CFArrayCreateMutable(CFAllocatorRef, CFIndex, const CFArrayCallBacks *);
void CFArrayAppendValue(CFMutableArrayRef, const void *);
CFIndex CFArrayGetCount(CFArrayRef);
const void *CFArrayGetValueAtIndex(CFArrayRef, CFIndex);
void CFArraySortValues(CFMutableArrayRef, CFRange, CFComparatorFunction, void *);
CFMutableDictionaryRef CFDictionaryCreateMutable(CFAllocatorRef, CFIndex, const CFDictionaryKeyCallBacks *, const CFDictionaryValueCallBacks *);
void CFDictionarySetValue(CFMutableDictionaryRef, const void *, const void *);
void CFDictionaryRemoveValue(CFMutableDictionaryRef, const void *);
const void *CFDictionaryGetValue(CFDictionaryRef, const void *);
CFIndex CFDictionaryGetCount(CFDictionaryRef);
CFNumberRef CFNumberCreate(CFAllocatorRef, CFIndex, const void *);
Boolean CFNumberGetValue(CFNumberRef, CFIndex, void *);
CFDataRef CFPropertyListCreateData(CFAllocatorRef, CFPropertyListRef, CFIndex, CFOptionFlags, CFErrorRef *);
CFPropertyListRef CFPropertyListCreateWithData(CFAllocatorRef, CFDataRef, CFOptionFlags, CFIndex *, CFErrorRef *);
CFIndex CFDataGetLength(CFDataRef);
const unsigned char *CFDataGetBytePtr(CFDataRef);
CFRunLoopRef CFRunLoopGetCurrent(void);
void CFRunLoopAddTimer(CFRunLoopRef, CFRunLoopTimerRef, CFStringRef);
int CFRunLoopRunInMode(CFStringRef, CFTimeInterval, Boolean);
void CFRunLoopStop(CFRunLoopRef);
CFRunLoopTimerRef CFRunLoopTimerCreate(CFAllocatorRef, CFAbsoluteTime, CFTimeInterval, CFOptionFlags, CFIndex, CFRunLoopTimerCallBack, CFRunLoopTimerContext *);
void CFRunLoopTimerInvalidate(CFRunLoopTimerRef);
CFAbsoluteTime CFAbsoluteTimeGetCurrent(void);
int printf(const char *, ...);
#endif
