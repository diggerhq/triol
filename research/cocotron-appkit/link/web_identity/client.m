// SPDX-License-Identifier: Apache-2.0
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
#include <CarbonCore/TextEncodingConverter.h>
#include <CarbonCore/MacErrors.h>
#include <unistd.h>

static IOSurfaceRef makeSurface(void) {
    NSDictionary *properties = @{
        (id)kIOSurfaceWidth: @8, (id)kIOSurfaceHeight: @4,
        (id)kIOSurfaceBytesPerElement: @4
    };
    return IOSurfaceCreate((CFDictionaryRef)properties);
}

int main(void) {
    ItemCount count = 99;
    TextEncoding enc[2] = {0, 123};
    if (TECGetWebTextEncodings(0, NULL, 0, &count) || count != 1) return 1;
    if (TECGetWebTextEncodings(2, enc, 1, &count) || count != 1 ||
        enc[0] != 0x0500 || enc[1] != 123) return 2;
    if (TECGetWebTextEncodings(14, enc, 2, &count) || count != 1 ||
        enc[0] != 0x0a01 || enc[1] != 123) return 3;
    if (TECGetWebTextEncodings(-1, enc, 1, &count) != -8745 ||
        count || enc[0] != 0x0a01) return 4;
    if (TECGetWebTextEncodings(0, NULL, 1, &count) != paramErr || count ||
        TECGetWebTextEncodings(0, enc, 1, NULL) != paramErr) return 5;
    @autoreleasepool {
        IOSurfaceRef a = makeSurface(), b = makeSurface();
        if (!a || !b || !IOSurfaceGetBaseAddress(a)) return 6;
        IOSurfaceID x = IOSurfaceGetID(a), y = IOSurfaceGetID(b);
        if (!x || !y || x == y || IOSurfaceGetID(a) != x) return 7;
        [(id)a release];
        IOSurfaceRef c = makeSurface();
        IOSurfaceID z = IOSurfaceGetID(c);
        if (!z || z == x || z == y || IOSurfaceGetID(b) != y) return 8;
        [(id)c release];
        [(id)b release];
    }
    return write(1, "identity+tec\n", 13) == 13 ? 37 : 9;
}
