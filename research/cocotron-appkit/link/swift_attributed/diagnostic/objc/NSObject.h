// SPDX-License-Identifier: Apache-2.0
// Only for the object-only URL dependency check without a Darwin SDK.
#pragma once
typedef _Bool BOOL;
__attribute__((objc_root_class))
@interface NSObject
+ (instancetype)alloc;
- (instancetype)init;
- (BOOL)isEqual:(id)other;
@property(readonly) unsigned long hash;
@end
