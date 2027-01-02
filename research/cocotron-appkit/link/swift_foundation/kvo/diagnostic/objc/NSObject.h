// SPDX-License-Identifier: Apache-2.0
// Declaration-only ARM64 diagnostic input.
#pragma once
#define nil ((id)0)
__attribute__((objc_root_class))
@interface NSObject
+ (instancetype)new;
+ (instancetype)alloc;
- (instancetype)init;
+ (Class)class;
- (signed char)respondsToSelector:(SEL)selector;
@end
