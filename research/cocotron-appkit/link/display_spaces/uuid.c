// SPDX-License-Identifier: Apache-2.0
#include "display.h"

// ColorSync is already a dependency of CoreGraphics. Publish its provider
// once, without an inverse load edge or an unrestricted symbol lookup.
static DisplayCopy provider;

void TirolInstallDisplayCopy(DisplayCopy copy)
{
    DisplayCopy empty = NULL;
    if (copy)
        __atomic_compare_exchange_n(&provider, &empty, copy, 0, __ATOMIC_RELEASE, __ATOMIC_RELAXED);
}

CFUUIDRef CGDisplayCreateUUIDFromDisplayID(uint32_t display)
{
    DisplayCopy copy = __atomic_load_n(&provider, __ATOMIC_ACQUIRE);
    return copy ? copy(display) : NULL;
}
