// SPDX-License-Identifier: Apache-2.0
#pragma once
extern const unsigned OS_ALLOC_ONCE_KEY_LIBSYSTEM_PTHREAD;
void *os_alloc_once(unsigned, size_t, void (*)(void *));
