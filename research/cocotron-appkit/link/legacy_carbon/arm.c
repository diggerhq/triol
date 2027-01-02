// SPDX-License-Identifier: Apache-2.0
// Object-level check only. The SDK rebuild uses the complete units.
#include "abi.h"
typedef double CFAbsoluteTime;
typedef CFDictionaryRef TISInputSourceRef;
extern TISInputSourceRef TISCopyCurrentKeyboardLayoutInputSource(void);
extern const CFStringRef kTISPropertyInputSourceCategory, kTISPropertyInputSourceIsEnabled,
    kTISPropertyInputSourceIsASCIICapable, kTISCategoryKeyboardInputSource;
#include "arm.inc"
