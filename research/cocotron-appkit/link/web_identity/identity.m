// SPDX-License-Identifier: Apache-2.0
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
#import <objc/runtime.h>

// Private heap-backed surfaces have no system-wide registry. Associate the
// identifier with the object so destruction also releases its storage.
IOSurfaceID IOSurfaceGetID(IOSurfaceRef surface) {
    static char key;
    static uint32_t issued;
    if (!surface) return 0;
    id object = (id)surface;
    @synchronized(object) {
        NSNumber *saved = objc_getAssociatedObject(object, &key);
        if (saved) return [saved unsignedIntValue];

        uint32_t last = __atomic_load_n(&issued, __ATOMIC_RELAXED);
        do {
            if (last == UINT32_MAX) return 0;
        } while (!__atomic_compare_exchange_n(&issued, &last, last + 1, false,
                                               __ATOMIC_RELAXED, __ATOMIC_RELAXED));
        NSNumber *number = [[NSNumber alloc] initWithUnsignedInt:last + 1];
        if (!number) return 0;
        objc_setAssociatedObject(object, &key, number, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        [number release];
        return last + 1;
    }
}
