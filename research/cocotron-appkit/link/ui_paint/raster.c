// SPDX-License-Identifier: Apache-2.0
#include "canvas.h"
#include <stdlib.h>

LeafCanvas *leaf_create(int width, int height) {
    if (width < 1 || height < 1 || width > 4096 || height > 4096) return NULL;
    LeafCanvas *c = calloc(1, sizeof(*c) + 4 * width * height);
    if (!c) return NULL;
    if (FT_Init_FreeType(&c->library)) {
        free(c);
        return NULL;
    }
    c->width = width;
    c->height = height;
    return c;
}

void leaf_free(LeafCanvas *c) {
    FT_Done_FreeType(c->library);
    free(c);
}

const unsigned char *leaf_pixels(const LeafCanvas *c) { return c->pixels; }

static void blend(LeafCanvas *c, long x, long y, LeafColor color, int mask) {
    if (x < 0 || y < 0 || x >= c->width || y >= c->height) return;
    unsigned char *p = c->pixels + (y * c->width + x) * 4;
    int a = (color.a * mask + 127) / 255;
    int inv = 255 - a;
    p[0] = (color.r * a + p[0] * inv + 127) / 255;
    p[1] = (color.g * a + p[1] * inv + 127) / 255;
    p[2] = (color.b * a + p[2] * inv + 127) / 255;
    p[3] = a + (p[3] * inv + 127) / 255;
}

void leaf_fill(LeafCanvas *c, int x, int y, int right, int bottom, LeafColor color) {
    if (right > c->width) right = c->width;
    if (bottom > c->height) bottom = c->height;
    for (int j = y < 0 ? 0 : y; j < bottom; ++j)
        for (int i = x < 0 ? 0 : x; i < right; ++i)
            blend(c, i, j, color, 255);
}

int leaf_run(LeafCanvas *c, const char *path, int size,
             const unsigned *text, int count, int x, int baseline,
             const LeafColor *color, LeafMetrics *result) {
    FT_Face face;
    if (size < 1 || size > 512 || count < 0 || count > 65536 ||
        FT_New_Face(c->library, path, 0, &face)) return 0;
    int ok = 0;
    if (FT_Select_Charmap(face, FT_ENCODING_UNICODE) ||
        FT_Set_Pixel_Sizes(face, 0, size)) goto done;
    long pen = 0;
    FT_UInt previous = 0;
    for (int i = 0; i < count; ++i) {
        FT_UInt glyph = FT_Get_Char_Index(face, text[i]);
        if (!glyph) goto done;
        if (previous && FT_HAS_KERNING(face)) {
            FT_Vector delta;
            if (FT_Get_Kerning(face, previous, glyph, FT_KERNING_DEFAULT, &delta)) goto done;
            pen += delta.x;
        }
        if (FT_Load_Glyph(face, glyph, FT_LOAD_RENDER | FT_LOAD_NO_BITMAP)) goto done;
        FT_GlyphSlot slot = face->glyph;
        const FT_Bitmap *b = &slot->bitmap;
        if (b->pixel_mode != FT_PIXEL_MODE_GRAY || b->num_grays != 256 || b->pitch < 0) goto done;
        if (color) {
            long left = (long)x + (pen + 32) / 64 + slot->bitmap_left;
            long top = (long)baseline - slot->bitmap_top;
            for (unsigned j = 0; j < b->rows; ++j)
                for (unsigned k = 0; k < b->width; ++k)
                    blend(c, left + k, top + j, *color, b->buffer[(size_t)j * b->pitch + k]);
        }
        pen += slot->advance.x;
        if (pen < 0 || pen > 0x7fffffffL) goto done;
        previous = glyph;
    }
    result->width = (int)((pen + 32) / 64);
    result->ascent = (int)(face->size->metrics.ascender / 64);
    result->descent = (int)(-face->size->metrics.descender / 64);
    ok = 1;
done:
    FT_Done_Face(face);
    return ok;
}
