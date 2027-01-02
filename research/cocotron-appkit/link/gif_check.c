// Native, in-memory check for the four decoder calls used by Onyx2D.
#include <gif_lib.h>
#include <string.h>

// 2x1, red and green palette, 5-centisecond delay, transparent index 0.
// LZW codes (clear, red, green, end) are packed little-endian in 3 bits each.
static const unsigned char gif[] = {
    'G','I','F','8','9','a', 2,0,1,0, 0x80,0,0, 255,0,0, 0,255,0,
    0x21,0xf9,4,1,5,0,0,0,
    0x2c,0,0,0,0,2,0,1,0,0, 2,2,0x44,0x0a,0,0x3b
};

struct stream {
    size_t pos, length;
};

static int read_bytes(GifFileType *file, GifByteType *dst, int count) {
    struct stream *s = file->UserData;
    if (count <= 0 || (size_t)count > s->length - s->pos) return 0;
    memcpy(dst, gif + s->pos, count);
    s->pos += count;
    return count;
}

int main(void) {
    struct stream s = {0, sizeof(gif)};
    GifFileType *f = DGifOpen(&s, read_bytes, NULL);
    if (!f) return 1;
    GraphicsControlBlock gcb;
    int ok = DGifSlurp(f) == GIF_OK && f->ImageCount == 1 &&
             f->SavedImages[0].ImageDesc.Width == 2 &&
             f->SavedImages[0].ImageDesc.Height == 1 &&
             f->SavedImages[0].RasterBits[0] == 0 &&
             f->SavedImages[0].RasterBits[1] == 1 &&
             DGifSavedExtensionToGCB(f, 0, &gcb) == GIF_OK &&
             gcb.DelayTime == 5 && gcb.TransparentColor == 0;
    if (DGifCloseFile(f, NULL) != GIF_OK || !ok) return 2;
    s = (struct stream){0, 5}; // truncated signature must fail
    f = DGifOpen(&s, read_bytes, NULL);
    if (!f) return 0;
    DGifCloseFile(f, NULL);
    return 3;
}
