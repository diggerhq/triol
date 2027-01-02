// SPDX-License-Identifier: Apache-2.0
// Declaration-only ARM64 object test. Never link this as a provider.
#pragma once
typedef _Bool BOOL;
__attribute__((objc_root_class)) @interface NSObject
- (BOOL)isEqual:(id _Nullable)other;
@property(readonly) unsigned long hash;
@end
