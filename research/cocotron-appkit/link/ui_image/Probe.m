// SPDX-License-Identifier: Apache-2.0
#import "Bridge.h"
#include <unistd.h>
#define MARK(s) write(2, s "\n", sizeof(s))
extern int render_title(unsigned char *, int *, int *);
static void emit(const char *tag, const unsigned char *bytes, int w, int h) {
    static const char digits[] = "0123456789abcdef";
    char row[132*8+1];
    for (int y = 0; y < h; y++) {
        int n = 0;
        for (int i = 0; i < w*4; i++) {
            unsigned char value = bytes[y*w*4+i];
            row[n++] = digits[value >> 4];
            row[n++] = digits[value & 15];
        }
        row[n++] = '\n';
        write(2, tag, strlen(tag));
        write(2, row, n);
    }
}
int main(void) {
    @autoreleasepool {
        unsigned char src[] = {255,0,0,255, 0,255,0,128, 0,0,255,255, 12,57,98,255};
        NSImage *image = TirolImage(src,2,2);
        if (!image) return 1;
        NSBitmapImageRep *rep = TirolRep(image);
        if (!rep) return 2;
        unsigned char dst[16];
        if (!TirolRGBA(rep,dst,2,2)) return 3;
        if (memcmp(src,dst,16)) return 4;
        if (TirolRGBA(rep,dst,1,2)) return 5;
        MARK("bitmap round trip");
        NSBitmapImageRep *premul = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
            pixelsWide:1 pixelsHigh:1 bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
            colorSpaceName:NSDeviceRGBColorSpace bitmapFormat:0 bytesPerRow:4 bitsPerPixel:32];
        if (!premul.bitmapData) return 17;
        unsigned char encoded[] = {68,34,17,85}, straight[] = {204,102,51,85};
        memcpy(premul.bitmapData,encoded,4);
        CGImageRef cg = premul.CGImage;
        if (!cg) return 18;
        NSBitmapImageRep *derived = [[NSBitmapImageRep alloc] initWithCGImage:cg];
        if (!derived || !TirolRGBA(derived,dst,1,1)) return 19;
        emit("ALPHA ",dst,1,1);
        if (memcmp(dst,straight,4)) return 20;
        [derived release];
        [premul release];
        MARK("straight alpha checked");
        if (TirolLookup("tirol.nonexistent.735",nil,1)) return 6;
        if (TirolLookup("tirol.nonexistent.735",nil,0)) return 7;
        MARK("missing images rejected");
        NSImage *plus = TirolLookup("plus", nil, 1);
        if (!plus) return 8;
        MARK("system plus resolved");
        NSBitmapImageRep *symbol = TirolRep(plus);
        if (!symbol || symbol.pixelsWide < 1 || symbol.pixelsWide > 64 || symbol.pixelsHigh < 1 || symbol.pixelsHigh > 64) return 9;
        unsigned char pixels[64*64*4];
        if (!TirolRGBA(symbol,pixels,(int)symbol.pixelsWide,(int)symbol.pixelsHigh)) return 10;
        int ink=0,clear=0;
        for (int i=0; i<symbol.pixelsWide*symbol.pixelsHigh; i++) {
            if (pixels[4*i+3]) ink++; else clear++;
        }
        if (!ink || !clear) return 11;
        MARK("symbol coverage");
        int iw = (int)symbol.pixelsWide, ih = (int)symbol.pixelsHigh;
        emit("RGBA ", pixels, iw, ih);
        static unsigned char title[64*64*4], label[132*64*4], check[132*64*4];
        int tw = 0, th = 0;
        int error = render_title(title, &tw, &th);
        if (error) return error;
        MARK("regular, bold and missing font checked");
        int w = iw + 4 + tw, h = ih > th ? ih : th;
        for (int j=0; j<ih; ++j)
            memcpy(label + ((j+(h-ih)/2)*w)*4, pixels+j*iw*4, iw*4);
        for (int j=0; j<th; ++j)
            memcpy(label + ((j+(h-th)/2)*w+iw+4)*4, title+j*tw*4, tw*4);
        NSImage *composed = TirolImage(label, w, h);
        if (!composed) return 14;
        NSBitmapImageRep *readback = TirolRep(composed);
        if (!readback || !TirolRGBA(readback,check,w,h)) return 15;
        if (memcmp(label,check,w*h*4)) return 16;
        MARK("label round trip");
        emit("LABEL ", check, w, h);
        return 0;
    }
}
