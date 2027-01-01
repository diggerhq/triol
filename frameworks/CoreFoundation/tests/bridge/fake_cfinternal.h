/* Test configuration only (R03): the few CFInternal.h names CFTirolBridge.h
 * uses, shaped after the pinned upstream header. Not part of the build. */
#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
typedef unsigned char Boolean;
typedef unsigned long CFTypeID;
typedef long CFIndex;
typedef uint32_t CFStringEncoding;
typedef double CFTimeInterval;
typedef const struct __CFString *CFStringRef;
typedef const struct __CFArray *CFArrayRef;
typedef uint16_t UniChar;
#define CF_INLINE static __inline__ __attribute__((always_inline))
#define CF_PRIVATE __attribute__((visibility("hidden")))
typedef struct __CFRuntimeBase { uintptr_t _cfisa; uint64_t _cfinfoa; } CFRuntimeBase;
#define __CFRuntimeClassTableSize 1024
extern uintptr_t test_objc_class_table[__CFRuntimeClassTableSize];
CF_INLINE uintptr_t __CFISAForTypeID(CFTypeID t) { return t < __CFRuntimeClassTableSize ? test_objc_class_table[t] : 0; }
enum { _kCFRuntimeIDCFString = 7, _kCFRuntimeIDCFArray = 19 };
