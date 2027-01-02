// SPDX-License-Identifier: Apache-2.0
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
#include <unistd.h>
#include "vm.h"

extern int mint(uint32_t, uint32_t *) __asm__("_task_create_identity_token");
extern kern_return_t IOSurfaceSetOwnershipIdentity(IOSurfaceRef, mach_port_t, int, uint32_t);
#define CHECK(x) do { if (!(x)) return __LINE__ + 100; } while (0)

static IOSurfaceRef makeSurface(void) {
    NSDictionary *properties = @{
        (id)kIOSurfaceWidth: @64, (id)kIOSurfaceHeight: @128,
        (id)kIOSurfaceBytesPerElement: @4, (id)kIOSurfaceBytesPerRow: @256
    };
    return IOSurfaceCreate((CFDictionaryRef)properties);
}

int main(void) {
    @autoreleasepool {
        uint32_t task = pixel_self(), token = 0;
        CHECK(task);
        IOSurfaceRef a = makeSurface();
        CHECK(a);
        if ((uintptr_t)IOSurfaceGetBaseAddress(a) != 0x180000000ULL) {
            int kr = IOSurfaceSetOwnershipIdentity(a, task, 4, 0);
            [(id)a release];
            CHECK(!pixel_drop(task, task));
            return kr == 46 ? 46 : 1;
        }
        CHECK(!mint(task, &token) && token);
        CHECK(IOSurfaceSetOwnershipIdentity(NULL, token, 4, 0) == 4);
        IOSurfaceID previous = 0;
        for (unsigned i = 0; i < 3; ++i) {
            IOSurfaceID idA = IOSurfaceGetID(a);
            CHECK(idA && idA != previous && IOSurfaceGetID(a) == idA);
            previous = idA;
            CHECK(IOSurfaceGetAllocSize(a) == 32768);
            volatile unsigned char *base = IOSurfaceGetBaseAddress(a);
            volatile unsigned char *plane = IOSurfaceGetBaseAddressOfPlane(a, 0);
            CHECK(base == (void *)0x180000000ULL && plane == base);
            CHECK(!base[0] && !base[32767]);
            CHECK(!IOSurfaceLock(a, 0, NULL));
            base[0] = 45;
            plane[32767] = 53;
            CHECK(!IOSurfaceUnlock(a, 0, NULL));
            CHECK(IOSurfaceSetOwnershipIdentity(a, 0, 4, 0) == 17);
            CHECK(IOSurfaceSetOwnershipIdentity(a, task, 4, 0) == 17);
            CHECK(IOSurfaceSetOwnershipIdentity(a, token, 3, 0) == 4);
            CHECK(IOSurfaceSetOwnershipIdentity(a, token, 4, 1) == 4);
            CHECK(!IOSurfaceSetOwnershipIdentity(a, token, 4, 0));
            CHECK(plane[0] == 45 && base[32767] == 53);
            // The second live surface must remain usable on heap fallback.
            IOSurfaceRef b = makeSurface();
            CHECK(b && IOSurfaceGetID(b) && IOSurfaceGetID(b) != idA);
            CHECK(IOSurfaceGetBaseAddress(b) && IOSurfaceGetBaseAddress(b) != base);
            CHECK(IOSurfaceSetOwnershipIdentity(b, token, 4, 0) == 46);
            [(id)b release];
            [(id)a release];
            a = makeSurface();
            CHECK(a);
        }
        CHECK(!pixel_drop(task, token));
        CHECK(IOSurfaceSetOwnershipIdentity(a, token, 4, 0) == 17);
        [(id)a release];
        CHECK(!pixel_drop(task, task));
    }
    return write(1, "surface entry\n", 14) == 14 ? 37 : 1;
}
