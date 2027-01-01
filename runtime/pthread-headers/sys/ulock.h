// SPDX-License-Identifier: Apache-2.0
#pragma once
int __ulock_wait(uint32_t, void *, uint64_t, uint32_t);
int __ulock_wake(uint32_t, void *, uint64_t);
#define UL_UNFAIR_LOCK 2
#define ULF_NO_ERRNO 0x01000000
#define UL_COMPARE_AND_WAIT 1
#define ULF_WAKE_ALL 0x100
extern const int ULF_WAIT_CANCEL_POINT;
