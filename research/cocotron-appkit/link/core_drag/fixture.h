// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "owner.h"

// C05 test double only. Production uses the SDK's opaque CGS region.
struct CGSRegionObject {
    DragRect rect;
    _Bool rectangular;
};
