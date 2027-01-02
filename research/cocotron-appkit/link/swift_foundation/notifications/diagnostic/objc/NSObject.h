// SPDX-License-Identifier: Apache-2.0
// For the object-only diagnostic. Never include in the SDK build.
#pragma once
__attribute__((objc_root_class))
@interface NSObject
+ (instancetype)alloc;
- (instancetype)init;
+ (Class)class;
- (signed char)respondsToSelector:(SEL)selector;
@end
