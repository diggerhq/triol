/* Test configuration only (R03): the CFInternal.h / CFRuntime.h names that
 * Darling's bridge block uses, shaped after the pinned Darling headers
 * (CFRuntime.h:222 CFRuntimeBase). Not part of any build. */
#include <stdint.h>
#include <stddef.h>
typedef unsigned char Boolean;
typedef unsigned long CFTypeID;
typedef long CFIndex;
typedef const struct __CFString *CFStringRef;
typedef const struct __CFArray *CFArrayRef;
typedef uint16_t UniChar;
#define CF_INLINE static __inline__ __attribute__((always_inline))
typedef struct __CFRuntimeBase { uintptr_t _cfisa; uint8_t _cfinfo[4]; uint32_t _rc; } CFRuntimeBase;
#define __CFRuntimeClassTableSize 1024
extern uintptr_t __CFRuntimeObjCClassTable[__CFRuntimeClassTableSize];
extern void *__CFConstantStringClassReferencePtr;
CFTypeID CFStringGetTypeID(void);
