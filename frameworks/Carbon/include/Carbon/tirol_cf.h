/* The CoreFoundation surface U18 consumes. Carbon does not implement CF:
 * these are declarations of what the Tirol CF owner must provide, plus one
 * adapter (tirol_cf_static_object) for immortal framework-owned objects.
 * Host tests satisfy it with tests/cf_stub.c. */
#ifndef TIROL_CARBON_CF_H
#define TIROL_CARBON_CF_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef const void *CFTypeRef;
typedef const struct __CFString *CFStringRef;
typedef const struct __CFBoolean *CFBooleanRef;
typedef const struct __CFArray *CFArrayRef;
typedef const struct __CFDictionary *CFDictionaryRef;
typedef const struct __CFAllocator *CFAllocatorRef;
typedef uint32_t CFStringEncoding;
typedef long CFIndex;
typedef unsigned long CFTypeID;
#define kCFStringEncodingUTF8 0x08000100u

extern const CFBooleanRef kCFBooleanTrue;
extern const CFBooleanRef kCFBooleanFalse;
CFTypeRef CFRetain(CFTypeRef cf);
void CFRelease(CFTypeRef cf);
CFStringRef CFStringCreateWithCString(CFAllocatorRef alloc, const char *s, CFStringEncoding enc);
unsigned char CFStringGetCString(CFStringRef s, char *buf, CFIndex size, CFStringEncoding enc);
unsigned char CFEqual(CFTypeRef a, CFTypeRef b);

/* Adapter (not a CF API): an object CFRetain/CFRelease accept and never
 * free, tagged with a class name for diagnostics. */
CFTypeRef tirol_cf_static_object(const char *class_name, const void *payload);
const void *tirol_cf_static_payload(CFTypeRef obj, const char *class_name);

#ifdef __cplusplus
}
#endif
#endif
