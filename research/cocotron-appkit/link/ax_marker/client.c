// SPDX-License-Identifier: Apache-2.0
#include <HIServices/AXTextMarker.h>
#include <string.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) return __LINE__ + 40; } while (0)
int main(void) {
    UInt8 bytes[] = {0x80, 0, 0x17, 0xff};
    AXTextMarkerRef left = AXTextMarkerCreate(NULL, bytes, sizeof(bytes));
    AXTextMarkerRef equal = AXTextMarkerCreate(NULL, bytes, sizeof(bytes));
    bytes[2] = 0x18;
    AXTextMarkerRef right = AXTextMarkerCreate(NULL, bytes, sizeof(bytes));
    CHECK(left && right && equal);
    CHECK(CFGetTypeID(left) == AXTextMarkerGetTypeID());
    CHECK(AXTextMarkerGetLength(left) == 4 && AXTextMarkerGetBytePtr(left)[2] == 0x17);
    CHECK(CFEqual(left, equal) && CFHash(left) == CFHash(equal));
    CHECK(!CFEqual(left, right));
    CHECK(!AXTextMarkerCreate(NULL, NULL, 1));
    CHECK(!AXTextMarkerCreate(NULL, bytes, -1));
    CHECK(!AXTextMarkerGetBytePtr(NULL) && !AXTextMarkerGetLength(NULL));
    CHECK(!AXTextMarkerRangeCreate(NULL, NULL, left));
    CHECK(!AXTextMarkerRangeCreate(NULL, right, NULL));
    AXTextMarkerRangeRef pair = AXTextMarkerRangeCreate(NULL, left, right);
    AXTextMarkerRangeRef copy = AXTextMarkerRangeCreate(NULL, equal, right);
    AXTextMarkerRangeRef reverse = AXTextMarkerRangeCreate(NULL, right, left);
    CHECK(pair && copy && reverse);
    CHECK(CFGetTypeID(pair) == AXTextMarkerRangeGetTypeID());
    CHECK(CFGetTypeID(pair) != CFGetTypeID(left));
    CHECK(CFEqual(pair, copy) && CFHash(pair) == CFHash(copy));
    CHECK(!CFEqual(pair, reverse));
    CFRelease(copy);
    CFRelease(reverse);
    CFRelease(equal);
    CFRelease(left);
    CFRelease(right);
    AXTextMarkerRef start = AXTextMarkerRangeCopyStartMarker(pair);
    AXTextMarkerRef end = AXTextMarkerRangeCopyEndMarker(pair);
    CHECK(start && end);
    CFRelease(pair);
    CHECK(AXTextMarkerGetBytePtr(start)[2] == 0x17);
    CHECK(AXTextMarkerGetLength(end) == 4);
    CHECK(!memcmp(AXTextMarkerGetBytePtr(end), bytes, sizeof(bytes)));
    CFRelease(start);
    CFRelease(end);
    write(2, "markers passed\n", 15);
    return 37;
}
