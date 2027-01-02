// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <stdbool.h>
#include <stdint.h>

@class OS_os_log;
OS_os_log * _Nonnull os_log_create(const char * _Nullable, const char * _Nullable)
    __attribute__((ns_returns_retained));
bool os_log_type_enabled(OS_os_log * _Nullable, uint8_t);
void _os_log_impl(void * _Nullable, OS_os_log * _Nonnull, uint8_t, const char * _Nonnull,
                  const uint8_t * _Nonnull, uint32_t);
