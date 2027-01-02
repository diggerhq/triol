// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "drag.h"

// Private to the serial event owner. Each gesture uses a distinct session.
typedef struct { CGPoint origin; double width, height; } DragRect;
struct OpaqueCoreDrag {
    CGPoint offset;
    DragRect shape;
    float alpha;
    unsigned width, height, length;
    unsigned char pixels[65536];
};

#ifdef __cplusplus
extern "C" {
#endif
__attribute__((visibility("hidden"))) int tirol_drag_begin(CoreDragRef);
__attribute__((visibility("hidden"))) int tirol_drag_end(CoreDragRef);
#ifdef __cplusplus
}
#endif
