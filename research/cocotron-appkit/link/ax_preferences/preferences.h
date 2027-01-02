// SPDX-License-Identifier: Apache-2.0
#pragma once
#ifdef AX_HOST_TEST
#include "test_cf.h"
#else
#include <HIServices/UniversalAccess.h>
#include <CoreFoundation/CFNotificationCenter.h>
#include <CoreFoundation/CFString.h>
#endif

_Static_assert(sizeof(Boolean) == 1 && sizeof(OSStatus) == 4, "ABI");
_Static_assert(sizeof(UAZoomChangeFocusType) == 4 && sizeof(CGRect) == 32, "ARM64");

extern CFStringRef kAXSEnhanceTextLegibilityChangedNotification;
Boolean _AXSEnhanceTextLegibilityEnabled(void);

// Embedder hooks, private to the image linking preferences.o. Main thread only.
// A renderer accepts a source viewport in global user coordinates or returns
// a nonzero status. Passing NULL disables zoom.
typedef OSStatus (*ZoomRenderer)(CGRect viewport, UAZoomChangeFocusType type);
__attribute__((visibility("hidden")))
OSStatus tirolConfigureZoom(double scale, ZoomRenderer render);
__attribute__((visibility("hidden")))
void tirolSetTextLegibility(Boolean enabled);
