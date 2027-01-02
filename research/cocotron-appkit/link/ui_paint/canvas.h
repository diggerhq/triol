// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "raster.h"
#include <ft2build.h>
#include FT_FREETYPE_H

struct LeafCanvas {
    FT_Library library;
    int width, height;
    unsigned char pixels[]; // top row first, premultiplied RGBA
};
