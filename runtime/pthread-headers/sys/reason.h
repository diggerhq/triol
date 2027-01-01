// SPDX-License-Identifier: Apache-2.0
#pragma once
extern const uint32_t OS_REASON_LIBSYSTEM;
_Noreturn void abort_with_reason(uint32_t, uint64_t, const char *, uint64_t);
