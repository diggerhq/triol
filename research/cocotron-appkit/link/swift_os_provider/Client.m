// SPDX-License-Identifier: Apache-2.0
#include "Provider.h"
#include <assert.h>
#include <string.h>
#include <stdio.h>

static void checkDisabled(const char *subsystem, const char *category) {
    __weak OS_os_log *observer;
    @autoreleasepool {
        OS_os_log *log = os_log_create(subsystem, category);
        assert(log);
        observer = log;
        assert(observer != 0);
        assert(!os_log_type_enabled(log, 1));
        const uint8_t empty[] = {0, 0};
        _os_log_impl(0, log, 1, "must not appear", empty, sizeof empty);
        log = 0;
    }
    assert(!observer);
}

int main(int argc, char **argv) {
    int hold = argc == 2 && !strcmp(argv[1], "hold");
    @autoreleasepool {
        char longLabel[129];
        memset(longLabel, 'x', 128);
        longLabel[128] = 0;
        checkDisabled(0, "cat");
        checkDisabled("sub", 0);
        checkDisabled("bad|sub", "cat");
        checkDisabled("sub", "bad\ncat");
        checkDisabled("sub", longLabel);
        assert(!os_log_type_enabled(0, 1));

        OS_os_log *held = 0;
        __weak OS_os_log *observer;
        @autoreleasepool {
            OS_os_log *owner = os_log_create("dev.tirol", "startup");
            assert(owner);
            observer = owner;
            OS_os_log *copy = owner;
            if (hold) held = owner;
            owner = 0;
            assert(observer == copy);
            assert(os_log_type_enabled(copy, 1));
            assert(!os_log_type_enabled(copy, 3));
            const uint8_t empty[] = {0, 0};
            _os_log_impl(0, copy, 1, "startup complete", empty, sizeof empty);
            copy = 0;
        }
        if (observer) return held == observer ? 71 : 72;
        // Releasing a wrapper does not reclaim an L10 slot. Invalid labels
        // above must not have consumed any of the 64 slots.
        for (int i = 1; i < 64; ++i) {
            char label[16];
            snprintf(label, sizeof label, "other-%d", i);
            assert(os_log_type_enabled(os_log_create("dev.tirol", label), 1));
        }
        checkDisabled("dev.tirol", "full");
#ifdef SHARED_LABELS
        // Identical labels stay enabled even when no new pair will fit.
        for (int i = 0; i < 100; ++i) {
            OS_os_log *again = os_log_create("dev.tirol", "startup");
            assert(os_log_type_enabled(again, 1));
        }
#endif
    }
}
