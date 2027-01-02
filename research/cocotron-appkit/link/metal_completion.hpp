// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <memory>

@interface NSObject (TirolPresentation)
- (void)_tirolPresentAfterCompletion:(BOOL)success;
@end

namespace {
// Called only in the non-Indium fallback of _presentDrawable:timing:value:.
// The queue owns the callback. Neither the buffer nor its wrapper is captured.
template<class Enqueue>
bool tirolPresent(id drawable, bool immediate, Enqueue enqueue) {
    if (!immediate || ![drawable respondsToSelector:@selector(_tirolPresentAfterCompletion:)])
        return false;
    auto held = std::shared_ptr<void>((void *)[drawable retain], [](void *p) {
        @autoreleasepool { [(id)p release]; }
    });
    enqueue([held](bool hasBuffer, bool hasError) {
        @autoreleasepool {
            [(NSObject *)held.get() _tirolPresentAfterCompletion:hasBuffer && !hasError];
        }
    });
    return true;
}
}
