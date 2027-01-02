// SPDX-License-Identifier: Apache-2.0
#pragma once
#if defined(__APPLE__)
typedef enum __attribute__((flag_enum)) NSKeyValueObservingOptions : unsigned long {
    NSKeyValueObservingOptionNew = 1,
    NSKeyValueObservingOptionInitial = 4,
} NSKeyValueObservingOptions;
#endif

#pragma clang assume_nonnull begin
void *TirolKVOStart(const void *object, const char *key, unsigned long options,
                    void (^callback)(void));
void TirolKVOStop(void *registration);
void TirolKVORelease(void *registration);
#pragma clang assume_nonnull end
