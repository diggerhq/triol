// SPDX-License-Identifier: Apache-2.0
#import "Bridge.h"
#include <unistd.h>
#define MARK(s) write(2, s "\n", sizeof(s))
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
        static const char digits[] = "0123456789abcdef";
        static char row[64*8+1];
        for (int y = 0; y < symbol.pixelsHigh; y++) {
            int n = 0;
            for (int i = 0; i < symbol.pixelsWide*4; i++) {
                unsigned char value = pixels[y*symbol.pixelsWide*4+i];
                row[n++] = digits[value >> 4];
                row[n++] = digits[value & 15];
            }
            row[n++] = '\n';
            write(2, "RGBA ", 5);
            write(2, row, n);
        }
        return 0;
    }
}
