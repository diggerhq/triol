#include <darling-native-svg.h>
#include <assert.h>
#include "svg_size.h"

int main(void) {
    assert(svg_pixel_bytes(8192, 8192) == 268435456);
    assert(!svg_pixel_bytes(8193, 1));
    assert(!svg_pixel_bytes(1, 8193));
    assert(!svg_pixel_bytes(0, 1));
    assert(!svg_pixel_bytes(1, UINT32_MAX));
    const uint8_t src[] = "<svg width='4' height='2'><rect width='2' height='2' "
                          "fill='#ff8000' fill-opacity='0.5'/></svg>";
    assert(!darling_svg_create(src, sizeof(src)));
    assert(!darling_svg_create((const uint8_t *)"bad", 3));
    DarlingSVGRenderer *r = darling_svg_create(src, sizeof(src)-1);
    assert(r);
    DarlingSVGDimensions d;
    darling_svg_dimensions(r, &d);
    assert(d.width == 4 && d.height == 2);
    uint8_t pixels[128];
    assert(!darling_svg_render(r, 4, 2, 8, 4, pixels, 127));
    assert(!darling_svg_render(r, 4, 2, 8, 2, pixels, 64));
    assert(darling_svg_render(r, 4, 2, 8, 4, pixels, sizeof(pixels)));
    for (int i = 0; i < 32; ++i) {
        uint8_t *p = pixels + i*4;
        if (i%8 < 4) {
            assert(p[3] == 127);
            assert(p[0] == p[3] && p[1] == 63 && !p[2]);
        } else assert(!(p[0] | p[1] | p[2] | p[3]));
    }
    darling_svg_destroy(r);
}
