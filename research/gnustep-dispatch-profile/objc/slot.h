// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <objc/runtime.h>
#include <stdint.h>

// Only this TU's opaque round trip to Method is supported. No slot layout,
// global epoch or cache validity is implied. The patch bypasses both caches.
struct objc_slot2;
static inline struct objc_slot2 *
objc_get_slot2(Class cls, SEL sel, uint64_t *version)
{
  *version = 0;
  return (struct objc_slot2 *)class_getInstanceMethod(cls, sel);
}
