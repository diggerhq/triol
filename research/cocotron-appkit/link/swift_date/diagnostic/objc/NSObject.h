// SPDX-License-Identifier: Apache-2.0
// Declaration-only diagnostic input. Never add to the shared SDK build.
__attribute__((objc_root_class))
@interface NSObject
+ (instancetype)alloc;
- (instancetype)init;
- (oneway void)release;
@end
