// SPDX-License-Identifier: Apache-2.0
// Test only. Build the bridge inside HI so its hidden codec resolves locally.
#include <HIServices/AXTextMarker.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#ifdef HI_BRIDGE
#include "AXCodec.h"

CFTypeRef TirolTestCopyRoundTrip(CFTypeRef value, UInt8 tag, AXError *error) {
    AXWriter writer = {0};
    *error = axWriteValue(&writer, value);
    CFTypeRef result = NULL;
    if (*error == kAXErrorSuccess && writer.length > 1 && writer.bytes[0] == tag) {
        AXReader input = {.next = writer.bytes, .end = writer.bytes + writer.length};
        AXReader truncated = input;
        --truncated.end;
        CFTypeRef invalid = axReadValue(&truncated);
        if (invalid)
            CFRelease(invalid);
        else {
            result = axReadValue(&input);
            if (result && input.next != input.end) {
                CFRelease(result);
                result = NULL;
            }
        }
    }
    free(writer.bytes);
    return result;
}
#else
extern CFTypeRef TirolTestCopyRoundTrip(CFTypeRef, UInt8, AXError *);
#define CHECK(x) do { if (!(x)) return 100 + __LINE__; } while (0)

int main(void) {
    const UInt8 a[] = {0, 0x80, 0x42}, b[] = {7, 0, 0xff, 9};
    AXTextMarkerRef start = AXTextMarkerCreate(NULL, a, sizeof(a));
    AXTextMarkerRef end = AXTextMarkerCreate(NULL, b, sizeof(b));
    CHECK(start && end);
    AXTextMarkerRangeRef range = AXTextMarkerRangeCreate(NULL, start, end);
    CHECK(range);
    AXError m = 0, r = 0;
    CFTypeRef markerCopy = TirolTestCopyRoundTrip(start, 'k', &m);
    CFTypeRef rangeCopy = TirolTestCopyRoundTrip(range, 'r', &r);
    if (!markerCopy && !rangeCopy && m == kAXErrorIllegalArgument && r == m) {
        CFRelease(start);
        CFRelease(end);
        CFRelease(range);
        return 91;
    }
    CHECK(!m && !r && markerCopy && rangeCopy);
    CHECK(CFGetTypeID(markerCopy) == AXTextMarkerGetTypeID() && CFEqual(start, markerCopy));
    CHECK(CFGetTypeID(rangeCopy) == AXTextMarkerRangeGetTypeID() && CFEqual(range, rangeCopy));
    CFRelease(start);
    CFRelease(end);
    CFRelease(range);
    CFRelease(markerCopy);
    start = AXTextMarkerRangeCopyStartMarker((AXTextMarkerRangeRef)rangeCopy);
    end = AXTextMarkerRangeCopyEndMarker((AXTextMarkerRangeRef)rangeCopy);
    CFRelease(rangeCopy);
    CHECK(start && end);
    CHECK(AXTextMarkerGetLength(start) == sizeof(a) && !memcmp(AXTextMarkerGetBytePtr(start), a, sizeof(a)));
    CHECK(AXTextMarkerGetLength(end) == sizeof(b) && !memcmp(AXTextMarkerGetBytePtr(end), b, sizeof(b)));
    CFRelease(start);
    CFRelease(end);
    static const char ok[] = "marker codec passed\n";
    CHECK(write(2, ok, sizeof(ok)-1) == sizeof(ok)-1);
    return 37;
}
#endif
