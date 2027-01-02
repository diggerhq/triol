// SPDX-License-Identifier: Apache-2.0
#import <objc/NSObject.h>
#import <objc/runtime.h>

static inline const void *_Nonnull registerSelector(const char *_Nonnull name) {
  return (const void *)sel_registerName(name);
}
