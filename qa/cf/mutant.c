// GNU ld --wrap affects only calls from the probe.
#include "cf_api.h"

enum { kCFCompareNumerically = 64 };
CFComparisonResult __real_CFStringCompare(CFStringRef, CFStringRef, CFOptionFlags);

CFComparisonResult __wrap_CFStringCompare(CFStringRef a, CFStringRef b, CFOptionFlags flags) {
    return __real_CFStringCompare(a, b, flags & ~(CFOptionFlags)kCFCompareNumerically);
}
