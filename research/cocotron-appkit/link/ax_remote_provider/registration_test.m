// SPDX-License-Identifier: Apache-2.0
#import "Registration.h"
#include <assert.h>
#include <stdio.h>

int main(void) {
    @autoreleasepool {
        // Import, register and unregister before the first read.
        id old = importLifetime(71);
        registerProcess(71);
        unregisterProcess(71);
        assert(!lifetimeValid(71, old));
        registerProcess(71);
        assert(!lifetimeValid(71, old));
        id active = importLifetime(71);
        registerProcess(71);
        unregisterProcess(71);
        assert(lifetimeValid(71, active));
        unregisterProcess(71);
        assert(!lifetimeValid(71, active));
        // Old proxy teardown cannot erase a new provisional lifetime.
        id view = importLifetime(71), window = importLifetime(71);
        releaseLifetime(71, old);
        releaseLifetime(71, active);
        unregisterProcess(71);
        assert(lifetimeValid(71, view) && lifetimeValid(71, window));
        releaseLifetime(71, view);
        assert(lifetimeValid(71, window));
        releaseLifetime(71, window);
        assert(![lifetimes count] && ![imports count] && ![registrations count]);
        puts("PASS import before registration, invalidation, PID reuse and unregistered views");
    }
    return 0;
}
