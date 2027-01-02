// SPDX-License-Identifier: Apache-2.0
#include "owner.h"

// Darling Cocotron's CGSRegionRef is CFTypeRef. Borrow only during this call.
extern _Bool CGSRegionIsRectangular(const void *);
extern void CGSRegionToRect(const void *, DragRect *);

enum { badRef = -1850, badRegion = -1860, badImage = -1861, paramErr = -50 };
static CoreDragRef current;

int tirol_drag_begin(CoreDragRef drag)
{
    if (!drag || current)
        return badRef;
    drag->length = 0;
    current = drag;
    return 0;
}

int tirol_drag_end(CoreDragRef drag)
{
    if (!drag || current != drag)
        return badRef;
    drag->length = 0;
    current = 0;
    return 0;
}

CoreDragRef CoreDragGetCurrentDrag(void)
{
    return current;
}

int CoreDragSetImage(CoreDragRef drag, CGPoint offset, CoreDragImageSpec *spec,
                     CGSRegionObj region, float alpha)
{
    if (!drag || drag != current)
        return badRef;
    if (!__builtin_isfinite(offset.x) || !__builtin_isfinite(offset.y) ||
        !(alpha >= 0 && alpha <= 1))
        return paramErr;
    if (!spec || spec->version != 1 || spec->isPlanar || spec->hasAlpha != 1 ||
        spec->bitsPerSample != 8 || spec->samplesPerPixel != 4 ||
        spec->bitsPerPixel != 32 || !spec->data[0] ||
        spec->pixelsWide <= 0 || spec->pixelsHigh <= 0 || spec->bytesPerRow <= 0)
        return badImage;

    unsigned width = spec->pixelsWide, height = spec->pixelsHigh;
    unsigned stride = spec->bytesPerRow;
    if (width > stride / 4 || stride > sizeof(drag->pixels) / height)
        return badImage;
    if (!region || !CGSRegionIsRectangular(region))
        return badRegion;
    DragRect rect;
    CGSRegionToRect(region, &rect);
    if (rect.origin.x != 0 || rect.origin.y != 0 ||
        !__builtin_isfinite(rect.width) || !__builtin_isfinite(rect.height) ||
        rect.width <= 0 || rect.height <= 0)
        return badRegion;

    // All failure paths precede publication. Copy visible bytes, never padding.
    unsigned row = width * 4;
    for (unsigned y = 0; y < height; ++y) {
        const unsigned char *src = spec->data[0] + (unsigned long)y * stride;
        for (unsigned x = 0; x < row; ++x)
            drag->pixels[y * row + x] = src[x];
    }
    drag->width = width;
    drag->height = height;
    drag->shape = rect;
    drag->offset = offset;
    drag->alpha = alpha;
    drag->length = height * row;
    return 0;
}
