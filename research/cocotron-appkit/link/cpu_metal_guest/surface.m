#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
#include <unistd.h>
#include "pixels.h"

// Independent control. The CPU layer uses an MTLBuffer, not an IOSurface.
static int probe(IOSurfaceRef surface) {
    const size_t row = IOSurfaceGetBytesPerRow(surface);
    const size_t length = IOSurfaceGetAllocSize(surface);
    if (row != 16 || IOSurfaceGetWidth(surface) != Width ||
        IOSurfaceGetHeight(surface) != Height) return 72;
    if (IOSurfaceLock(surface, 0, NULL)) return 73;
    bool written = paint(IOSurfaceGetBaseAddress(surface), length, row);
    if (IOSurfaceUnlock(surface, 0, NULL) || !written) return 74;
    if (IOSurfaceLock(surface, kIOSurfaceLockReadOnly, NULL)) return 75;
    bool exact = matches(IOSurfaceGetBaseAddress(surface), length, row);
    if (IOSurfaceUnlock(surface, kIOSurfaceLockReadOnly, NULL) || !exact) return 76;
    return 0;
}

int main(void) {
    @autoreleasepool {
        (void)write(2, "surface\n", 8);
        IOSurfaceRef surface = IOSurfaceCreate((CFDictionaryRef)@{
            (id)kIOSurfaceWidth: @(Width), (id)kIOSurfaceHeight: @(Height),
            (id)kIOSurfaceBytesPerElement: @4, (id)kIOSurfaceBytesPerRow: @16
        });
        if (!surface) return 71;
        int result = probe(surface);
        CFRelease(surface);
        return result;
    }
}
