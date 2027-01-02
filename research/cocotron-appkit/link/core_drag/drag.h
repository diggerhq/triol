// SPDX-License-Identifier: Apache-2.0
#pragma once

// Darwin arm64 SPI layout from the pinned WebCore PAL declarations.
typedef struct OpaqueCoreDrag *CoreDragRef;
typedef struct CGSRegionObject *CGSRegionObj;
typedef struct { double x, y; } CGPoint;
typedef struct {
    unsigned version;
    int pixelsWide, pixelsHigh, bitsPerSample, samplesPerPixel, bitsPerPixel, bytesPerRow;
    unsigned char isPlanar, hasAlpha;
    const unsigned char *data[5];
} CoreDragImageSpec;

#ifndef __cplusplus
#define DRAG_ASSERT _Static_assert
#else
#define DRAG_ASSERT static_assert
#endif
DRAG_ASSERT(sizeof(CGPoint) == 16 && sizeof(float) == 4 && sizeof(int) == 4, "arm64 ABI");
DRAG_ASSERT(sizeof(CoreDragImageSpec) == 72 &&
               __builtin_offsetof(CoreDragImageSpec, isPlanar) == 28 &&
               __builtin_offsetof(CoreDragImageSpec, data) == 32, "bitmap ABI");
#undef DRAG_ASSERT

#ifdef __cplusplus
extern "C" {
#endif
CoreDragRef CoreDragGetCurrentDrag(void);
int CoreDragSetImage(CoreDragRef, CGPoint, CoreDragImageSpec *, CGSRegionObj, float);
#ifdef __cplusplus
}
#endif
