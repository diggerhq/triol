// SPDX-License-Identifier: Apache-2.0
#pragma once
#import <AppKit/NSView.h>
@protocol OrientationInput
@property(nonatomic) BOOL topDown;
@end
int CheckOrientation(NSView * _Nonnull view, int flipped);
