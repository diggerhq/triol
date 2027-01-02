/*
 * STUB (test configuration): minimal CoreFoundation base types so Q01 builds
 * before N02 (Foundation/CF value types) lands on main. Only opaque pointer
 * typedefs and CFIndex; no CF behaviour. Replace with N02's CFBase.h.
 */
#ifndef TIROL_STUB_CFBASE_H
#define TIROL_STUB_CFBASE_H
#include <stdint.h>
typedef long CFIndex;
typedef const void *CFTypeRef;
typedef const struct __CFString *CFStringRef;
typedef const struct __CFArray *CFArrayRef;
typedef const struct __CFData *CFDataRef;
typedef const struct __CFDictionary *CFDictionaryRef;
#endif
