// SPDX-License-Identifier: Apache-2.0
// Object inspection only. Never include in the shared SDK build.
#pragma once
typedef _Bool BOOL;
__attribute__((objc_root_class))
@interface NSObject
+ (instancetype)alloc;
- (instancetype)init;
- (oneway void)release;
- (BOOL)isEqual:(id)other;
@property(readonly) unsigned long hash;
@end
