/* Scene interpreter for the Q01 visual gate. Original code (Q01).
 *
 * usage: harness SCENES OUTDIR [--swap-fill-rule]
 *
 * Reads the line-based scene file (format in scenes/README.md), renders each
 * scene into an RGBA8 premultiplied-last bitmap context and writes
 * OUTDIR/NAME.rgba: "W H\n" then W*H*4 premultiplied bytes, top row first.
 * --swap-fill-rule exchanges even-odd and winding for fills and clips: the
 * negative control that the grader must reject. */
#include <CoreGraphics/CoreGraphics.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

static int swap_rule;

#define MAXTOK 64

static const char *blend_names[] = {"normal", "multiply", "screen", "overlay", "darken", "lighten", "colordodge",
                                    "colorburn", "softlight", "hardlight", "difference", "exclusion", "hue",
                                    "saturation", "color", "luminosity", "clear", "copy", "sourcein", "sourceout",
                                    "sourceatop", "destover", "destin", "destout", "destatop", "xor", "plusdarker",
                                    "pluslighter"};

static CGImageRef make_image(const char *name) {
    static unsigned char buf[16 * 16 * 4];
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGImageRef im = NULL;
    if (!strcmp(name, "checker")) {
        for (int y = 0; y < 8; y++)
            for (int x = 0; x < 8; x++) {
                unsigned char *p = buf + (y * 8 + x) * 4;
                if (x < 2 && y < 2) { p[0] = 0; p[1] = 128; p[2] = 0; p[3] = 128; }
                else if (((x >> 1) + (y >> 1)) & 1) { p[0] = 220; p[1] = 40; p[2] = 40; p[3] = 255; }
                else { p[0] = 40; p[1] = 40; p[2] = 200; p[3] = 255; }
            }
        CGDataProviderRef d = CGDataProviderCreateWithData(NULL, buf, 8 * 8 * 4, NULL);
        im = CGImageCreate(8, 8, 8, 32, 32, rgb, kCGImageAlphaPremultipliedLast, d, NULL, true, kCGRenderingIntentDefault);
        CGDataProviderRelease(d);
    } else if (!strcmp(name, "ramp")) {
        for (int y = 0; y < 16; y++)
            for (int x = 0; x < 16; x++) {
                unsigned char *p = buf + (y * 16 + x) * 4;
                p[0] = (unsigned char)(x * 16 + 8); p[1] = (unsigned char)(y * 16 + 8); p[2] = 128; p[3] = 255;
            }
        CGDataProviderRef d = CGDataProviderCreateWithData(NULL, buf, 16 * 16 * 4, NULL);
        im = CGImageCreate(16, 16, 8, 32, 64, rgb, kCGImageAlphaNoneSkipLast, d, NULL, true, kCGRenderingIntentDefault);
        CGDataProviderRelease(d);
    } else if (!strcmp(name, "mask")) {
        for (int y = 0; y < 8; y++)
            for (int x = 0; x < 8; x++) buf[y * 8 + x] = (unsigned char)((x + y) * 255 / 14);
        CGDataProviderRef d = CGDataProviderCreateWithData(NULL, buf, 64, NULL);
        im = CGImageMaskCreate(8, 8, 8, 8, 8, d, NULL, true);
        CGDataProviderRelease(d);
    }
    CGColorSpaceRelease(rgb);
    return im;
}

static double num(char **t, int n, int i) {
    if (i >= n) { fprintf(stderr, "harness: missing operand\n"); exit(2); }
    return atof(t[i]);
}

static int op(CGContextRef c, char **t, int n) {
    const char *o = t[0];
#define F(i) num(t, n, i)
    if (!strcmp(o, "ctm")) CGContextConcatCTM(c, CGAffineTransformMake(F(1), F(2), F(3), F(4), F(5), F(6)));
    else if (!strcmp(o, "translate")) CGContextTranslateCTM(c, F(1), F(2));
    else if (!strcmp(o, "scale")) CGContextScaleCTM(c, F(1), F(2));
    else if (!strcmp(o, "rotate")) CGContextRotateCTM(c, F(1) * M_PI / 180);
    else if (!strcmp(o, "save")) CGContextSaveGState(c);
    else if (!strcmp(o, "restore")) CGContextRestoreGState(c);
    else if (!strcmp(o, "fill")) CGContextSetRGBFillColor(c, F(1), F(2), F(3), F(4));
    else if (!strcmp(o, "stroke")) CGContextSetRGBStrokeColor(c, F(1), F(2), F(3), F(4));
    else if (!strcmp(o, "gray")) CGContextSetGrayFillColor(c, F(1), F(2));
    else if (!strcmp(o, "lw")) CGContextSetLineWidth(c, F(1));
    else if (!strcmp(o, "cap")) CGContextSetLineCap(c, !strcmp(t[1], "butt") ? kCGLineCapButt : !strcmp(t[1], "round") ? kCGLineCapRound : kCGLineCapSquare);
    else if (!strcmp(o, "join")) CGContextSetLineJoin(c, !strcmp(t[1], "miter") ? kCGLineJoinMiter : !strcmp(t[1], "round") ? kCGLineJoinRound : kCGLineJoinBevel);
    else if (!strcmp(o, "miter")) CGContextSetMiterLimit(c, F(1));
    else if (!strcmp(o, "dash")) {
        CGFloat l[MAXTOK];
        for (int i = 2; i < n; i++) l[i - 2] = F(i);
        CGContextSetLineDash(c, F(1), n > 2 ? l : NULL, (size_t)(n - 2));
    } else if (!strcmp(o, "alpha")) CGContextSetAlpha(c, F(1));
    else if (!strcmp(o, "blend")) {
        for (int i = 0; i < 28; i++)
            if (!strcmp(t[1], blend_names[i])) { CGContextSetBlendMode(c, (CGBlendMode)i); return 0; }
        fprintf(stderr, "harness: unknown blend %s\n", t[1]);
        return 2;
    } else if (!strcmp(o, "aa")) CGContextSetShouldAntialias(c, F(1) != 0);
    else if (!strcmp(o, "interp")) CGContextSetInterpolationQuality(c, !strcmp(t[1], "none") ? kCGInterpolationNone : kCGInterpolationDefault);
    else if (!strcmp(o, "move")) CGContextMoveToPoint(c, F(1), F(2));
    else if (!strcmp(o, "line")) CGContextAddLineToPoint(c, F(1), F(2));
    else if (!strcmp(o, "quad")) CGContextAddQuadCurveToPoint(c, F(1), F(2), F(3), F(4));
    else if (!strcmp(o, "curve")) CGContextAddCurveToPoint(c, F(1), F(2), F(3), F(4), F(5), F(6));
    else if (!strcmp(o, "close")) CGContextClosePath(c);
    else if (!strcmp(o, "rect")) CGContextAddRect(c, CGRectMake(F(1), F(2), F(3), F(4)));
    else if (!strcmp(o, "ellipse")) CGContextAddEllipseInRect(c, CGRectMake(F(1), F(2), F(3), F(4)));
    else if (!strcmp(o, "arc")) CGContextAddArc(c, F(1), F(2), F(3), F(4) * M_PI / 180, F(5) * M_PI / 180, (int)F(6));
    else if (!strcmp(o, "arcto")) CGContextAddArcToPoint(c, F(1), F(2), F(3), F(4), F(5));
    else if (!strcmp(o, "draw")) {
        const char *m = t[1];
        CGPathDrawingMode d = !strcmp(m, "fill") ? kCGPathFill : !strcmp(m, "eofill") ? kCGPathEOFill
                            : !strcmp(m, "stroke") ? kCGPathStroke : !strcmp(m, "fillstroke") ? kCGPathFillStroke
                            : kCGPathEOFillStroke;
        if (swap_rule) {
            if (d == kCGPathFill) d = kCGPathEOFill;
            else if (d == kCGPathEOFill) d = kCGPathFill;
            else if (d == kCGPathFillStroke) d = kCGPathEOFillStroke;
            else if (d == kCGPathEOFillStroke) d = kCGPathFillStroke;
        }
        CGContextDrawPath(c, d);
    } else if (!strcmp(o, "fillrect")) CGContextFillRect(c, CGRectMake(F(1), F(2), F(3), F(4)));
    else if (!strcmp(o, "strokerect")) CGContextStrokeRect(c, CGRectMake(F(1), F(2), F(3), F(4)));
    else if (!strcmp(o, "clearrect")) CGContextClearRect(c, CGRectMake(F(1), F(2), F(3), F(4)));
    else if (!strcmp(o, "clip")) { if (swap_rule) CGContextEOClip(c); else CGContextClip(c); }
    else if (!strcmp(o, "eoclip")) { if (swap_rule) CGContextClip(c); else CGContextEOClip(c); }
    else if (!strcmp(o, "cliprect")) CGContextClipToRect(c, CGRectMake(F(1), F(2), F(3), F(4)));
    else if (!strcmp(o, "lgrad") || !strcmp(o, "rgrad")) {
        int radial = o[0] == 'r';
        int k = radial ? 7 : 5;
        int opts = (int)F(k), ns = (int)F(k + 1);
        CGFloat loc[16], comp[64];
        for (int i = 0; i < ns && i < 16; i++) {
            loc[i] = F(k + 2 + i * 5);
            for (int j = 0; j < 4; j++) comp[i * 4 + j] = F(k + 3 + i * 5 + j);
        }
        CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
        CGGradientRef g = CGGradientCreateWithColorComponents(rgb, comp, loc, (size_t)ns);
        if (radial) CGContextDrawRadialGradient(c, g, CGPointMake(F(1), F(2)), F(3), CGPointMake(F(4), F(5)), F(6), (CGGradientDrawingOptions)opts);
        else CGContextDrawLinearGradient(c, g, CGPointMake(F(1), F(2)), CGPointMake(F(3), F(4)), (CGGradientDrawingOptions)opts);
        CGGradientRelease(g);
        CGColorSpaceRelease(rgb);
    } else if (!strcmp(o, "image")) {
        CGImageRef im = make_image(t[1]);
        if (!im) { fprintf(stderr, "harness: unknown image %s\n", t[1]); return 2; }
        CGContextDrawImage(c, CGRectMake(F(2), F(3), F(4), F(5)), im);
        CGImageRelease(im);
    } else if (!strcmp(o, "beginlayer")) CGContextBeginTransparencyLayer(c, NULL);
    else if (!strcmp(o, "endlayer")) CGContextEndTransparencyLayer(c);
    else { fprintf(stderr, "harness: unknown op %s\n", o); return 2; }
#undef F
    return 0;
}

static int write_out(const char *dir, const char *name, CGContextRef c) {
    char path[1024];
    snprintf(path, sizeof path, "%s/%s.rgba", dir, name);
    FILE *f = fopen(path, "wb");
    if (!f) { perror(path); return 2; }
    size_t w = CGBitmapContextGetWidth(c), h = CGBitmapContextGetHeight(c), bpr = CGBitmapContextGetBytesPerRow(c);
    const unsigned char *d = CGBitmapContextGetData(c);
    fprintf(f, "%zu %zu\n", w, h);
    for (size_t y = 0; y < h; y++) fwrite(d + y * bpr, 1, w * 4, f);
    fclose(f);
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 3) { fprintf(stderr, "usage: harness SCENES OUTDIR [--swap-fill-rule]\n"); return 2; }
    swap_rule = argc > 3 && !strcmp(argv[3], "--swap-fill-rule");
    FILE *f = fopen(argv[1], "r");
    if (!f) { perror(argv[1]); return 2; }
    char line[4096], name[256] = "";
    CGContextRef c = NULL;
    int count = 0, lineno = 0;
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    while (fgets(line, sizeof line, f)) {
        lineno++;
        char *hash = strchr(line, '#');
        if (hash) *hash = 0;
        char *t[MAXTOK];
        int n = 0;
        for (char *s = strtok(line, " \t\r\n"); s && n < MAXTOK; s = strtok(NULL, " \t\r\n")) t[n++] = s;
        if (!n) continue;
        if (!strcmp(t[0], "scene")) {
            if (c || n < 4) { fprintf(stderr, "line %d: bad scene\n", lineno); return 2; }
            snprintf(name, sizeof name, "%s", t[1]);
            c = CGBitmapContextCreate(NULL, (size_t)atoi(t[2]), (size_t)atoi(t[3]), 8, 0, rgb,
                                      kCGImageAlphaPremultipliedLast);
            if (!c) { fprintf(stderr, "line %d: context\n", lineno); return 2; }
        } else if (!strcmp(t[0], "end")) {
            if (!c) { fprintf(stderr, "line %d: end without scene\n", lineno); return 2; }
            if (write_out(argv[2], name, c)) return 2;
            CGContextRelease(c);
            c = NULL;
            count++;
        } else {
            if (!c) { fprintf(stderr, "line %d: op outside scene\n", lineno); return 2; }
            if (op(c, t, n)) { fprintf(stderr, "line %d\n", lineno); return 2; }
        }
    }
    fclose(f);
    CGColorSpaceRelease(rgb);
    printf("harness: %d scenes\n", count);
    return 0;
}
