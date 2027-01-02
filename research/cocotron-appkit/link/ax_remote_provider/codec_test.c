// SPDX-License-Identifier: Apache-2.0
// Link directly with the pinned AXCodec and AXUIElement objects.
#include "ElementCodec.h"
#include <assert.h>
#include <stdio.h>

static void reject(const UInt8 *bytes, CFIndex length) {
    CFDataRef data = CFDataCreate(NULL, bytes, length);
    assert(data && !decodeElement(data, 100));
    CFRelease(data);
}

int main(void) {
    const uint64_t id = UINT64_C(0x0123456789abcdef);
    AXUIElementRef element = axElementCreate(321, 149, id);
    assert(element && !encodeElement(element, 322, 149));
    assert(!encodeElement(element, 321, 150));
    CFDataRef data = encodeElement(element, 321, 149);
    assert(data && CFDataGetLength(data) == tokenSize);
    AXUIElementRef decoded = decodeElement(data, 100);
    assert(decoded && CFEqual(decoded, element));
    assert(!decodeElement(data, 321) && !decodeElement(NULL, 100));
    assert(!decodeElement((CFDataRef)element, 100));
    CFRelease(decoded);
    UInt8 bytes[tokenSize + 1] = {0};
    CFDataGetBytes(data, CFRangeMake(0, tokenSize), bytes);
    for (int i = 0; i < tokenSize; ++i) reject(bytes, i);
    reject(bytes, tokenSize + 1);
    for (int i = 0; i < 4; ++i) {
        bytes[i] ^= 1;
        reject(bytes, tokenSize);
        bytes[i] ^= 1;
    }
    bytes[12] = 'a';
    reject(bytes, tokenSize);
    bytes[12] = 'e';
    bytes[20] |= 0x80;
    reject(bytes, tokenSize);
    bytes[20] ^= 0xc0;
    reject(bytes, tokenSize);
    memset(bytes + 13, 0, 8);
    reject(bytes, tokenSize);
    bytes[13] = 1;
    memset(bytes + 8, 0, 4);
    reject(bytes, tokenSize);
    bytes[8] = 1;
    memset(bytes + 4, 0, 4);
    reject(bytes, tokenSize);
    bytes[7] = 0x80;
    reject(bytes, tokenSize);
    AXUIElementRef app = AXUIElementCreateApplication(321);
    assert(app && !encodeElement(app, 321, 149));
    CFRelease(app);
    CFRelease(data);
    CFRelease(element);
    puts("PASS AXCodec identity round trip and malformed inputs");
}
