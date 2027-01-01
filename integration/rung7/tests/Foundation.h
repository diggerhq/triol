// SPDX-License-Identifier: Apache-2.0
// Minimal declarations for builds without N02.
@interface NSString
- (unsigned long)length;
@end
@interface NSArray
+ (instancetype)arrayWithObjects:(const id *)items count:(unsigned long)n;
- (unsigned long)count;
- (id)objectAtIndex:(unsigned long)i;
@end
