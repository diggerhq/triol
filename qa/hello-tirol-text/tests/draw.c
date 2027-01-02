#include <stdlib.h>
#include <CoreText/CoreText.h>
#include <hb.h>
#include <stdio.h>
#include <string.h>

static int shift, disable_kern;
CGAffineTransform CGContextGetTextMatrix(CGContextRef c) {
    (void)c;
    return CGAffineTransformIdentity;
}
CGPoint CGContextGetTextPosition(CGContextRef c) {
    (void)c;
    return CGPointMake(48, 64 + shift);
}

// Q03's kern attribute adds tracking. Inject the actual feature at hb_shape.
void __real_hb_shape(hb_font_t *, hb_buffer_t *, const hb_feature_t *, unsigned);
void __wrap_hb_shape(hb_font_t *font, hb_buffer_t *buf, const hb_feature_t *features, unsigned n) {
    if (disable_kern) {
        hb_feature_t off = {HB_TAG('k','e','r','n'), 0, 0, HB_FEATURE_GLOBAL_END};
        if (n) abort();
        __real_hb_shape(font, buf, &off, 1);
    } else {
        __real_hb_shape(font, buf, features, n);
    }
}

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    shift = !strcmp(argv[1], "shift");
    disable_kern = !strcmp(argv[1], "unkerned");
    CTFontRef font = CTFontCreateWithName(CFSTR("DejaVuSans"), 48, NULL);
    if (!font) return 2;
    const void *keys[] = {kCTFontAttributeName}, *values[] = {font};
    CFDictionaryRef attrs = CFDictionaryCreate(NULL, keys, values, 1,
        &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    CFAttributedStringRef text = CFAttributedStringCreate(NULL, CFSTR("Hello, Tirol"), attrs);
    CTLineRef line = CTLineCreateWithAttributedString(text);
    CFArrayRef runs = CTLineGetGlyphRuns(line);
    if (CFArrayGetCount(runs) != 1) return 2;
    CTRunRef run = CFArrayGetValueAtIndex(runs, 0);
    CTFontRef actual = CFDictionaryGetValue(CTRunGetAttributes(run), kCTFontAttributeName);
    CFStringRef ps = CTFontCopyPostScriptName(actual);
    char name[128];
    if (!CFStringGetCString(ps, name, sizeof name, kCFStringEncodingUTF8)) return 2;
    puts(name);
    for (CFIndex i = 0; i < CTRunGetGlyphCount(run); ++i) {
        CGGlyph id;
        CGPoint p;
        CTRunGetGlyphs(run, CFRangeMake(i, 1), &id);
        CTRunGetPositions(run, CFRangeMake(i, 1), &p);
        printf("%u %.17g %.17g\n", (unsigned)id, p.x, p.y);
    }

    static unsigned char rgba[160][640][4];
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGContextRef c = CGBitmapContextCreate(rgba, 640, 160, 8, 640*4, rgb,
                                         kCGImageAlphaPremultipliedLast);
    if (!c) return 2;
    CGContextSetRGBFillColor(c, 1, 1, 1, 1);
    CGContextFillRect(c, CGRectMake(0, 0, 640, 160));
    CGContextSetRGBFillColor(c, 0, 0, 0, 1);
    CTLineDraw(line, c);
    CGContextRelease(c);
    CGColorSpaceRelease(rgb);
    CFRelease(ps);
    CFRelease(line);
    CFRelease(text);
    CFRelease(attrs);
    CFRelease(font);
    FILE *out = fopen(argv[2], "wb");
    return !out || fwrite(rgba, sizeof rgba, 1, out) != 1 || fclose(out);
}
