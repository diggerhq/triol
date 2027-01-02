// Host research only. Input must be trusted, static SVG with a positive canvas.
#include <darling-native-svg.h>
#include "svg_size.h"
#include <math.h>
#include <stdlib.h>
#include <string.h>
#define NANOSVG_IMPLEMENTATION
#include <nanosvg.h>
#define NANOSVGRAST_IMPLEMENTATION
#include <nanosvgrast.h>

struct DarlingSVGRenderer { NSVGimage *image; };

DarlingSVGRenderer *darling_svg_create(const uint8_t *bytes, uint32_t length) {
    if (!bytes || !length || length > 1024 * 1024 || memchr(bytes, 0, length))
        return NULL;
    char *copy = malloc((size_t)length + 1);
    if (!copy) return NULL;
    memcpy(copy, bytes, length);
    copy[length] = 0;
    NSVGimage *image = nsvgParse(copy, "px", 96);
    free(copy);
    if (!image) return NULL;
    DarlingSVGRenderer *r = NULL;
    if (image->shapes && image->width > 0 && image->height > 0 &&
        isfinite(image->width) && isfinite(image->height))
        r = malloc(sizeof(*r));
    if (r) r->image = image;
    else nsvgDelete(image);
    return r;
}

void darling_svg_destroy(DarlingSVGRenderer *r) {
    if (r) nsvgDelete(r->image);
    free(r);
}

void darling_svg_dimensions(DarlingSVGRenderer *r, DarlingSVGDimensions *d) {
    d->width = r->image->width;
    d->height = r->image->height;
}

int darling_svg_render(DarlingSVGRenderer *r, double cw, double ch,
                       uint32_t w, uint32_t h, uint8_t *rgba, uint32_t length) {
    if (!r || !rgba || !length ||
        length != svg_pixel_bytes(w, h) || cw != r->image->width || ch != r->image->height)
        return 0;
    // NanoSVG supports a uniform raster scale only.
    float scale = w / cw;
    if (!isfinite(scale) || fabs(scale * ch - h) >= 1) return 0;
    NSVGrasterizer *rast = nsvgCreateRasterizer();
    if (!rast) return 0;
    nsvgRasterize(rast, r->image, 0, 0, scale, rgba, w, h, w * 4);
    nsvgDeleteRasterizer(rast);
    for (uint32_t i = 0; i < length; i += 4)
        for (int c = 0; c < 3; ++c)
            rgba[i+c] = (rgba[i+c] * rgba[i+3] + 127) / 255;
    return 1;
}
