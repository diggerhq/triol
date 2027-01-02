// SPDX-License-Identifier: Apache-2.0
#include <CoreGraphics/CGGeometry.h>
_Static_assert(sizeof(CGFloat) == 8 && _Alignof(CGFloat) == 8, "Darwin arm64 CGFloat");
_Static_assert(sizeof(CGRect) == 32 && sizeof(CGSize) == 16, "geometry layout");
