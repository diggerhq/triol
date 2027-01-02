// SPDX-License-Identifier: Apache-2.0
// arm64 declarations used to compile the original gray constructor and client.
#pragma once
typedef double CGFloat;
typedef struct CGColor *CGColorRef;
typedef struct CGColorSpace *CGColorSpaceRef;
extern const void *const kCGColorSpaceGenericGrayGamma2_2;
CGColorSpaceRef CGColorSpaceCreateWithName(const void *);
void CGColorSpaceRelease(CGColorSpaceRef);
CGColorRef CGColorCreate(CGColorSpaceRef, const CGFloat *);
CGColorRef CGColorCreateGenericGrayGamma2_2(CGFloat, CGFloat);
void CGColorRelease(CGColorRef);
unsigned long CGColorGetNumberOfComponents(CGColorRef);
const CGFloat *CGColorGetComponents(CGColorRef);
