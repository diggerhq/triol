// SPDX-License-Identifier: Apache-2.0
#import <Foundation/NSObject.h>
#include <cassert>
#include <functional>
#include "metal_completion.hpp"

static int calls, destroyed;
static BOOL outcome;
@interface Receipt : NSObject
@end
@implementation Receipt
- (void)_tirolPresentAfterCompletion:(BOOL)success {
    outcome = success;
    ++calls;
}
- (void)dealloc {
    ++destroyed;
    [super dealloc];
}
@end

int main() {
    @autoreleasepool {
        std::function<void(bool, bool)> pending;
        auto enqueue = [&](auto handler) { pending = handler; };
        NSObject *ordinary = [NSObject new];
        assert(!tirolPresent(ordinary, true, enqueue));
        [ordinary release];
        assert(!tirolPresent(nil, true, enqueue));
        for (int run = 0; run < 4; ++run) {
            @autoreleasepool {
                Receipt *receipt = [[Receipt new] autorelease];
                assert(!tirolPresent(receipt, false, enqueue));
                assert(!pending);
                assert(tirolPresent(receipt, true, enqueue));
            }
            assert(destroyed == run && calls == run);
            // Success, recorded error, missing buffer, discarded before commit.
            if (run != 3) {
                pending(run != 2, run == 1);
                assert(calls == run + 1 && !!outcome == (run == 0));
            }
            pending = nullptr;
            assert(destroyed == run + 1);
        }
        assert(calls == 3);
    }
}
