// SPDX-License-Identifier: Apache-2.0
#include "drag.h"

// Strict link probe for the PAL C imports used by PasteboardMac.mm.
extern "C" int update(CoreDragImageSpec *bitmap, CGSRegionObj shape, CGPoint offset)
{
    return CoreDragSetImage(CoreDragGetCurrentDrag(), offset, bitmap, shape, 1.0f);
}
