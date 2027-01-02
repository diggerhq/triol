// Linux link-time control. Pass through Q03's features and disable OpenType
// kerning last. No changes to font data, attributes or returned positions.
#include <hb.h>
#include <stdlib.h>

void __real_hb_shape(hb_font_t *, hb_buffer_t *, const hb_feature_t *, unsigned);

void __wrap_hb_shape(hb_font_t *font, hb_buffer_t *buffer,
                     const hb_feature_t *features, unsigned count) {
    hb_feature_t list[3]; // Q03 passes at most -liga and -clig.
    if (count > 2) abort();
    for (unsigned i = 0; i < count; ++i) list[i] = features[i];
    if (!hb_feature_from_string("kern=0", -1, &list[count])) abort();
    __real_hb_shape(font, buffer, list, count + 1);
}
