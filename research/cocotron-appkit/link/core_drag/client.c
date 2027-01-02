// SPDX-License-Identifier: Apache-2.0
#include "fixture.h"

extern long write(int, const void *, unsigned long);
extern int update(CoreDragImageSpec *, CGSRegionObj, CGPoint);
#define CHECK(expr) do { if (!(expr)) return 100 + __LINE__; } while (0)
static struct OpaqueCoreDrag first, next;

int main(void)
{
    unsigned char pixels[] = {1,2,3,4, 5,6,7,8, 99,99,99,99, 9,10,11,12, 13,14,15,16};
    CoreDragImageSpec image = {1, 2, 2, 8, 4, 32, 12, 0, 1, {pixels}};
    struct CGSRegionObject shape = {{{0, 0}, 1, 1}, 1};
    CGPoint offset = {-3, -7};
    CHECK(!CoreDragGetCurrentDrag());
    CHECK(update(&image, &shape, offset) == -1850);
    CHECK(tirol_drag_begin(0) && tirol_drag_end(0));
    CHECK(!tirol_drag_begin(&first) && !first.length);
    CHECK(tirol_drag_begin(&next) && tirol_drag_end(&next));
    CHECK(CoreDragGetCurrentDrag() == &first);
    CHECK(!update(&image, &shape, offset));
    pixels[0] = 42;
    shape.rect.width = 2;
    image.pixelsWide = 1;
    CHECK(first.length == 16 && first.width == 2 && first.height == 2);
    CHECK(first.shape.width == 1 && first.shape.height == 1 && first.alpha == 1);
    CHECK(first.offset.x == -3 && first.offset.y == -7);
    for (unsigned i = 0; i < 16; ++i)
        CHECK(first.pixels[i] == i + 1);

    CHECK(update(0, &shape, offset) == -1861);
    CHECK(update(&image, 0, offset) == -1860);
    shape.rectangular = 0;
    CHECK(update(&image, &shape, offset) == -1860);
    shape.rectangular = 1;
    shape.rect.height = 0;
    CHECK(update(&image, &shape, offset) == -1860);
    shape.rect.height = 2;
    CHECK(CoreDragSetImage(&first, offset, &image, &shape, __builtin_nanf("")) == -50);
    CHECK(CoreDragSetImage(&first, offset, &image, &shape, 1.1f) == -50);
    CHECK(update(&image, &shape, (CGPoint){__builtin_inf(), 0}) == -50);
#define REJECT(field, value) do { \
    CoreDragImageSpec bad = image; \
    bad.field = value; \
    CHECK(update(&bad, &shape, offset) == -1861); \
} while (0)
    REJECT(version, 2);
    REJECT(isPlanar, 1);
    REJECT(hasAlpha, 0);
    REJECT(data[0], 0);
    REJECT(bitsPerSample, 16);
    REJECT(samplesPerPixel, 3);
    REJECT(bitsPerPixel, 24);
    REJECT(pixelsWide, 0);
    REJECT(pixelsHigh, -1);
    REJECT(bytesPerRow, 3);
    REJECT(bytesPerRow, 0x7fffffff);
    REJECT(pixelsHigh, 0x7fffffff);
    REJECT(pixelsWide, 0x7fffffff);
    CHECK(first.length == 16 && first.pixels[0] == 1 && first.shape.width == 1);
    CHECK(!CoreDragSetImage(&first, offset, &image, &shape, 0.5f));
    CHECK(first.length == 8 && first.pixels[0] == 42 && first.pixels[4] == 9);
    CHECK(first.alpha == 0.5f && first.shape.width == 2);

    CHECK(!tirol_drag_end(&first) && !first.length && !CoreDragGetCurrentDrag());
    CHECK(tirol_drag_end(&first));
    CHECK(!tirol_drag_begin(&next));
    CHECK(CoreDragSetImage(&first, offset, &image, &shape, 1) == -1850);
    CHECK(!next.length && CoreDragGetCurrentDrag() == &next);
    CHECK(!tirol_drag_end(&next));
    CHECK(write(1, "drag passed\n", 12) == 12);
    return 37;
}
