/* Test-only CoreFoundation stand-in for U21 host checks (stub, not a CF
 * implementation). Only the calls HIServices needs. Original code. */
#ifndef U21_TEST_COREFOUNDATION_H
#define U21_TEST_COREFOUNDATION_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef long CFIndex;
typedef unsigned long CFTypeID;
typedef unsigned char Boolean;
typedef uint32_t CFStringEncoding;
typedef const void *CFTypeRef;
typedef const struct __CFString *CFStringRef;
typedef const struct __CFArray *CFArrayRef;
typedef const struct __CFBoolean *CFBooleanRef;
typedef const struct __CFDictionary *CFDictionaryRef;
typedef const struct __CFAllocator *CFAllocatorRef;
typedef struct __CFMachPort *CFMachPortRef;
typedef struct __CFRunLoopSource *CFRunLoopSourceRef;

enum { kCFStringEncodingUTF8 = 0x08000100 };
#define kCFAllocatorDefault ((CFAllocatorRef)0)

extern const CFBooleanRef kCFBooleanTrue;
extern const CFBooleanRef kCFBooleanFalse;

CFTypeRef CFRetain(CFTypeRef cf);
void CFRelease(CFTypeRef cf);
CFTypeID CFGetTypeID(CFTypeRef cf);
Boolean CFEqual(CFTypeRef a, CFTypeRef b);

CFTypeID CFStringGetTypeID(void);
CFStringRef CFStringCreateWithBytes(CFAllocatorRef a, const uint8_t *bytes,
                                    CFIndex n, CFStringEncoding e, Boolean ext);
CFIndex CFStringGetLength(CFStringRef s);
Boolean CFStringGetCString(CFStringRef s, char *buf, CFIndex size,
                           CFStringEncoding e);

CFTypeID CFArrayGetTypeID(void);
CFArrayRef CFArrayCreate(CFAllocatorRef a, const void **values, CFIndex n,
                         const void *callbacks);
CFIndex CFArrayGetCount(CFArrayRef a);
const void *CFArrayGetValueAtIndex(CFArrayRef a, CFIndex i);
extern const int kCFTypeArrayCallBacks;

CFTypeID CFBooleanGetTypeID(void);
Boolean CFBooleanGetValue(CFBooleanRef b);

/* Constant strings, interned for the life of the process. */
CFStringRef __U21ConstantString(const char *cstr);
#define CFSTR(s) __U21ConstantString("" s "")

/* Runtime hook used by HIServices for its own CF types (AXUIElement,
 * AXObserver, CGEvent, CFMachPort). Stand-in for CF's private runtime. */
CFTypeID __U21RegisterType(const char *name, void (*finalize)(CFTypeRef));
CFTypeRef __U21CreateInstance(CFTypeID type, CFIndex extra);
void *__U21InstanceData(CFTypeRef instance); /* the extra bytes, zeroed */

#endif
