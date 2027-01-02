// SPDX-License-Identifier: Apache-2.0
#include "fixture.h"

_Bool CGSRegionIsRectangular(const void *region)
{
    return ((const struct CGSRegionObject *)region)->rectangular;
}

void CGSRegionToRect(const void *region, DragRect *rect)
{
    *rect = ((const struct CGSRegionObject *)region)->rect;
}
