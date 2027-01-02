// SPDX-License-Identifier: Apache-2.0
#pragma once
// Match the imported LP64 option sets, including their Clang module identity.
typedef enum __attribute__((flag_enum,enum_extensibility(open))) NSDataReadingOptions : unsigned long {
    NSDataReadingMappedIfSafe = 1,
} NSDataReadingOptions;
typedef enum __attribute__((flag_enum,enum_extensibility(open))) NSDataWritingOptions : unsigned long {
    NSDataWritingAtomic = 1,
    NSDataWritingWithoutOverwriting = 2,
} NSDataWritingOptions;

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

// Swift cannot call variadic open. Keep the flags and mode in the target ABI.
static inline int tirol_data_open(const char *path, int writing, int exclusive) {
    int flags = writing ? O_WRONLY | O_CREAT | (exclusive ? O_EXCL : O_TRUNC) : O_RDONLY;
    int fd;
    do {
        fd = open(path, flags | O_CLOEXEC, 0666);
    } while (fd < 0 && errno == EINTR);
    return fd;
}
static inline int tirol_data_errno(void) { return errno; }
