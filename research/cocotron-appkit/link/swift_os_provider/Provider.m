// SPDX-License-Identifier: Apache-2.0
#include "Private.h"
#undef os_log_create
#undef os_log_type_enabled
#undef _os_log_impl
#include "Provider.h"

// Both R01 and GNUstep Base supply NSObject. Use the non-fragile ABI.
__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
}
+ (instancetype)new;
@end

@interface OS_os_log : NSObject {
@package
    os_log_t handle;
}
@end
@implementation OS_os_log
@end

OS_os_log *os_log_create(const char *subsystem, const char *category) {
    // L10 owns the label storage for the lifetime of the process.
    OS_os_log *log = [OS_os_log new];
    if (!log) __builtin_trap();
    log->handle = l10_create(subsystem, category);
    if (!log->handle) log->handle = &_os_log_disabled;
    return log;
}

bool os_log_type_enabled(OS_os_log *log, uint8_t type) {
    return log && l10_enabled(log->handle, type);
}

void _os_log_impl(void *dso, OS_os_log *log, uint8_t type, const char *format,
                  const uint8_t *buffer, uint32_t size) {
    if (!log) __builtin_trap();
    l10_impl(dso, log->handle, type, format, buffer, size);
}
