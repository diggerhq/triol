// SPDX-License-Identifier: Apache-2.0
#include "text.h"

static void line(TxLayout *layout, size_t start, size_t end, uint32_t width) {
    layout->lines[layout->count++] = (TxFragment){{start, end - start}, width};
}

bool tx_layout(const TxView *v, TxContainer c, TxLayout *out) {
    out->owner = NULL;
    out->count = 0;
    if (!c.advance || !c.width) return false;
    const TxStorage *s = &v->storage;
    size_t start = 0;
    uint32_t width = 0;
    for (size_t i = 0; i < s->length;) {
        size_t pos = i;
        uint32_t ch = s->data[i++];
        if (ch == '\n') {
            line(out, start, i, width);
            start = i;
            width = 0;
            continue;
        }
        // Storage validates surrogate pairs on every edit.
        if (ch >= 0xd800 && ch <= 0xdbff)
            ch = 0x10000 + ((ch - 0xd800) << 10) + (s->data[i++] - 0xdc00);
        uint32_t advance = c.advance(c.font, ch);
        // An oversized first scalar occupies one line by itself.
        if (!v->field && pos > start &&
            (width > c.width || advance > c.width - width)) {
            line(out, start, pos, width);
            start = pos;
            width = 0;
        }
        if (advance > UINT32_MAX - width) return false;
        width += advance;
    }
    line(out, start, s->length, width);
    out->owner = v;
    out->revision = v->revision;
    return true;
}

const TxFragment *tx_fragment(const TxView *v, const TxLayout *layout, size_t offset) {
    if (layout->owner != v || layout->revision != v->revision ||
        offset > v->storage.length) return NULL;
    // At soft wraps the caret belongs to the following line.
    size_t lo = 0, hi = layout->count;
    while (hi - lo > 1) {
        size_t mid = lo + (hi - lo) / 2;
        if (layout->lines[mid].characters.start <= offset) lo = mid;
        else hi = mid;
    }
    return &layout->lines[lo];
}
