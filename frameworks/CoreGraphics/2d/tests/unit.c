/* Q01 API unit tests: geometry, affine, paths, bitmap formats, state,
 * clipping, images and the T0 UNSUPPORTED trap. Each check states the
 * expected value; a wrong implementation fails it. Original code (Q01). */
#define _POSIX_C_SOURCE 200809L
#include <CoreGraphics/CoreGraphics.h>
#include <math.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

static int fails, checks, quiet;
#define CHECK(cond) do { checks++; if (!(cond)) { fails++; fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); } } while (0)
#define NEAR(a, b) (fabs((double)(a) - (double)(b)) < 1e-9)
#define NEAR_EPS(a, b, e) (fabs((double)(a) - (double)(b)) < (e))

static bool rect_eq(CGRect r, double x, double y, double w, double h) {
    return NEAR(r.origin.x, x) && NEAR(r.origin.y, y) && NEAR(r.size.width, w) && NEAR(r.size.height, h);
}

static void geometry(void) {
    CGRect a = CGRectMake(0, 0, 10, 10), b = CGRectMake(5, 5, 10, 10);
    CHECK(rect_eq(CGRectIntersection(a, b), 5, 5, 5, 5));
    CHECK(rect_eq(CGRectUnion(a, b), 0, 0, 15, 15));
    CHECK(CGRectIsNull(CGRectIntersection(a, CGRectMake(20, 20, 1, 1))));
    CHECK(rect_eq(CGRectStandardize(CGRectMake(10, 10, -4, -6)), 6, 4, 4, 6));
    CHECK(rect_eq(CGRectInset(a, 2, 3), 2, 3, 6, 4));
    CHECK(rect_eq(CGRectIntegral(CGRectMake(0.5, 0.2, 1.2, 1.9)), 0, 0, 2, 3));
    CHECK(CGRectContainsPoint(a, CGPointMake(0, 0)));
    CHECK(!CGRectContainsPoint(a, CGPointMake(10, 5))); /* max edge excluded */
    CHECK(CGRectIsEmpty(CGRectMake(1, 1, 0, 5)));
    CHECK(CGRectIsInfinite(CGRectInfinite));
    CHECK(CGRectIsNull(CGRectNull) && CGRectIsEmpty(CGRectNull));
    CGRect s, r;
    CGRectDivide(a, &s, &r, 3, CGRectMinXEdge);
    CHECK(rect_eq(s, 0, 0, 3, 10) && rect_eq(r, 3, 0, 7, 10));
    CGRectDivide(a, &s, &r, 4, CGRectMaxYEdge);
    CHECK(rect_eq(s, 0, 6, 10, 4) && rect_eq(r, 0, 0, 10, 6));
    CHECK(CGRectEqualToRect(CGRectUnion(CGRectNull, a), a));
}

static void affine(void) {
    CGAffineTransform t = CGAffineTransformMakeTranslation(10, 20);
    t = CGAffineTransformScale(t, 2, 3); /* scale first, then translate */
    CGPoint p = CGPointApplyAffineTransform(CGPointMake(1, 1), t);
    CHECK(NEAR(p.x, 12) && NEAR(p.y, 23));
    CGAffineTransform inv = CGAffineTransformInvert(t);
    CHECK(CGAffineTransformIsIdentity(CGAffineTransformConcat(t, inv)));
    CGAffineTransform r = CGAffineTransformMakeRotation(M_PI / 2);
    p = CGPointApplyAffineTransform(CGPointMake(1, 0), r);
    CHECK(NEAR_EPS(p.x, 0, 1e-12) && NEAR_EPS(p.y, 1, 1e-12)); /* counterclockwise in y-up */
    /* Concat(t1, t2) applies t1 then t2 */
    CGAffineTransform c = CGAffineTransformConcat(CGAffineTransformMakeScale(2, 2), CGAffineTransformMakeTranslation(5, 0));
    p = CGPointApplyAffineTransform(CGPointMake(1, 1), c);
    CHECK(NEAR(p.x, 7) && NEAR(p.y, 2));
    CGAffineTransform sing = CGAffineTransformMake(1, 2, 2, 4, 0, 0);
    CHECK(CGAffineTransformEqualToTransform(CGAffineTransformInvert(sing), sing)); /* singular: unchanged */
    CGRect br = CGRectApplyAffineTransform(CGRectMake(0, 0, 2, 1), r);
    CHECK(NEAR_EPS(br.origin.x, -1, 1e-12) && NEAR_EPS(br.size.width, 1, 1e-12) && NEAR_EPS(br.size.height, 2, 1e-12));
}

static int napplied;
static CGPathElementType types[16];
static void applier(void *info, const CGPathElement *e) {
    (void)info;
    if (napplied < 16) types[napplied] = e->type;
    napplied++;
}

static void paths(void) {
    CGMutablePathRef p = CGPathCreateMutable();
    CHECK(CGPathIsEmpty(p));
    CGPathAddRect(p, NULL, CGRectMake(1, 2, 3, 4));
    CGRect r;
    CHECK(CGPathIsRect(p, &r) && rect_eq(r, 1, 2, 3, 4));
    napplied = 0;
    CGPathApply(p, NULL, applier);
    CHECK(napplied == 5 && types[0] == kCGPathElementMoveToPoint && types[3] == kCGPathElementAddLineToPoint &&
          types[4] == kCGPathElementCloseSubpath);
    CGPathRelease(p);

    /* winding vs even-odd containment on two nested same-direction rects */
    p = CGPathCreateMutable();
    CGPathAddRect(p, NULL, CGRectMake(0, 0, 10, 10));
    CGPathAddRect(p, NULL, CGRectMake(3, 3, 4, 4));
    CHECK(CGPathContainsPoint(p, NULL, CGPointMake(5, 5), false));
    CHECK(!CGPathContainsPoint(p, NULL, CGPointMake(5, 5), true));
    CHECK(CGPathContainsPoint(p, NULL, CGPointMake(1, 1), true));
    CHECK(!CGPathContainsPoint(p, NULL, CGPointMake(11, 5), false));
    CGPathRelease(p);

    /* curve bounding boxes: control box vs tight box */
    p = CGPathCreateMutable();
    CGPathMoveToPoint(p, NULL, 0, 0);
    CGPathAddCurveToPoint(p, NULL, 0, 10, 10, 10, 10, 0);
    CGRect cb = CGPathGetBoundingBox(p), tb = CGPathGetPathBoundingBox(p);
    CHECK(rect_eq(cb, 0, 0, 10, 10));
    CHECK(NEAR_EPS(tb.size.height, 7.5, 1e-9) && NEAR(tb.size.width, 10));
    CGPoint cp = CGPathGetCurrentPoint(p);
    CHECK(NEAR(cp.x, 10) && NEAR(cp.y, 0));
    CGPathRelease(p);

    /* ellipse starts at (maxX, midY) */
    p = CGPathCreateMutable();
    CGPathAddEllipseInRect(p, NULL, CGRectMake(0, 0, 20, 10));
    CGPathRef q = CGPathCreateWithEllipseInRect(CGRectMake(0, 0, 20, 10), NULL);
    CHECK(CGPathEqualToPath(p, q));
    napplied = 0;
    CGPathApply(p, NULL, applier);
    CHECK(types[0] == kCGPathElementMoveToPoint && types[1] == kCGPathElementAddCurveToPoint && types[napplied - 1] == kCGPathElementCloseSubpath);
    CGRect eb = CGPathGetPathBoundingBox(p);
    CHECK(NEAR_EPS(eb.size.width, 20, 1e-6) && NEAR_EPS(eb.size.height, 10, 1e-6));
    CGPathRelease(p);
    CGPathRelease(q);

    /* line without a current point is ignored */
    p = CGPathCreateMutable();
    CGPathAddLineToPoint(p, NULL, 5, 5);
    CHECK(CGPathIsEmpty(p));
    CGPathRelease(p);

    /* stroking a horizontal segment gives a width x length outline */
    p = CGPathCreateMutable();
    CGPathMoveToPoint(p, NULL, 0, 0);
    CGPathAddLineToPoint(p, NULL, 10, 0);
    q = CGPathCreateCopyByStrokingPath(p, NULL, 4, kCGLineCapButt, kCGLineJoinMiter, 10);
    CGRect sb = CGPathGetBoundingBox(q);
    CHECK(rect_eq(sb, 0, -2, 10, 4));
    CHECK(CGPathContainsPoint(q, NULL, CGPointMake(5, 1.5), false));
    CHECK(!CGPathContainsPoint(q, NULL, CGPointMake(5, 2.5), false));
    CGPathRelease(q);
    q = CGPathCreateCopyByStrokingPath(p, NULL, 4, kCGLineCapSquare, kCGLineJoinMiter, 10);
    CHECK(rect_eq(CGPathGetBoundingBox(q), -2, -2, 14, 4));
    CGPathRelease(q);
    CGFloat dash[2] = {2, 3};
    q = CGPathCreateCopyByDashingPath(p, NULL, 0, dash, 2);
    napplied = 0;
    CGPathApply(q, NULL, applier);
    CHECK(napplied == 4); /* two dashes, 0-2 and 5-7: move+line each */
    CGPathRelease(q);
    CGPathRelease(p);
}

static uint32_t px32(CGContextRef c, int x, int y_top) {
    const uint8_t *d = CGBitmapContextGetData(c);
    const uint8_t *p = d + (size_t)y_top * CGBitmapContextGetBytesPerRow(c) + (size_t)x * 4;
    return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3];
}

static void contexts(void) {
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB(), gray = CGColorSpaceCreateDeviceGray();
    /* unsupported formats are rejected, as on macOS */
    CHECK(CGBitmapContextCreate(NULL, 4, 4, 8, 0, rgb, kCGImageAlphaLast) == NULL);
    CHECK(CGBitmapContextCreate(NULL, 4, 4, 8, 0, rgb, kCGImageAlphaNone) == NULL);
    CHECK(CGBitmapContextCreate(NULL, 4, 4, 8, 8, rgb, kCGImageAlphaPremultipliedLast) == NULL); /* bpr too small */
    CHECK(CGBitmapContextCreate(NULL, 0, 4, 8, 0, rgb, kCGImageAlphaPremultipliedLast) == NULL);

    CGContextRef c = CGBitmapContextCreate(NULL, 4, 4, 8, 0, rgb, kCGImageAlphaPremultipliedLast);
    CHECK(c && CGBitmapContextGetBytesPerRow(c) == 16 && CGBitmapContextGetBitsPerPixel(c) == 32);
    CHECK(CGAffineTransformIsIdentity(CGContextGetCTM(c)));
    CHECK(px32(c, 0, 0) == 0); /* new contexts are cleared */
    /* default fill is opaque black; y-up: rect at y 0..1 is the bottom memory row */
    CGContextFillRect(c, CGRectMake(0, 0, 4, 1));
    CHECK(px32(c, 0, 3) == 0x000000FF && px32(c, 0, 2) == 0);
    CGContextSetRGBFillColor(c, 1, 0, 0, 0.5);
    CGContextFillRect(c, CGRectMake(0, 3, 1, 1));
    CHECK(px32(c, 0, 0) == 0x80000080); /* premultiplied */
    /* save/restore restores colour and CTM */
    CGContextSaveGState(c);
    CGContextTranslateCTM(c, 2, 0);
    CGContextSetRGBFillColor(c, 0, 1, 0, 1);
    CGContextRestoreGState(c);
    CHECK(CGAffineTransformIsIdentity(CGContextGetCTM(c)));
    CGContextFillRect(c, CGRectMake(3, 3, 1, 1));
    CHECK(px32(c, 3, 0) == 0x80000080);
    /* clear */
    CGContextClearRect(c, CGRectMake(0, 0, 4, 4));
    CHECK(px32(c, 0, 3) == 0 && px32(c, 0, 0) == 0);
    /* clip bounding box and clip effect */
    CGContextSaveGState(c);
    CGContextClipToRect(c, CGRectMake(1, 1, 2, 2));
    CGRect cb = CGContextGetClipBoundingBox(c);
    CHECK(rect_eq(cb, 1, 1, 2, 2));
    CGContextSetRGBFillColor(c, 0, 0, 1, 1);
    CGContextFillRect(c, CGRectMake(0, 0, 4, 4));
    CHECK(px32(c, 0, 0) == 0 && px32(c, 1, 1) == 0x0000FFFF && px32(c, 3, 3) == 0);
    CGContextRestoreGState(c);
    CHECK(rect_eq(CGContextGetClipBoundingBox(c), 0, 0, 4, 4));
    /* path queries in user space */
    CGContextTranslateCTM(c, 1, 1);
    CGContextAddRect(c, CGRectMake(0, 0, 2, 2));
    CHECK(CGContextPathContainsPoint(c, CGPointMake(1, 1), kCGPathFill));
    CHECK(!CGContextPathContainsPoint(c, CGPointMake(2.5, 1), kCGPathFill));
    CHECK(rect_eq(CGContextGetPathBoundingBox(c), 0, 0, 2, 2));
    CGPathRef cp = CGContextCopyPath(c);
    CGRect pr;
    CHECK(CGPathIsRect(cp, &pr) && rect_eq(pr, 0, 0, 2, 2));
    CGPathRelease(cp);
    CGContextBeginPath(c);
    CHECK(CGContextIsPathEmpty(c));
    /* image snapshot round trip */
    CGImageRef im = CGBitmapContextCreateImage(c);
    CHECK(im && CGImageGetWidth(im) == 4 && CGImageGetAlphaInfo(im) == kCGImageAlphaPremultipliedLast);
    CGContextRef c2 = CGBitmapContextCreate(NULL, 4, 4, 8, 0, rgb, kCGImageAlphaPremultipliedLast);
    CGContextSetRGBFillColor(c, 0.2, 0.4, 0.6, 1);
    CGContextRelease(c);
    c = CGBitmapContextCreate(NULL, 4, 4, 8, 0, rgb, kCGImageAlphaPremultipliedLast);
    CGContextSetRGBFillColor(c, 0.2, 0.4, 0.6, 1);
    CGContextFillRect(c, CGRectMake(0, 2, 4, 2));
    CGImageRelease(im);
    im = CGBitmapContextCreateImage(c);
    CGContextSetInterpolationQuality(c2, kCGInterpolationNone);
    CGContextDrawImage(c2, CGRectMake(0, 0, 4, 4), im);
    CHECK(px32(c2, 0, 0) == px32(c, 0, 0) && px32(c2, 0, 3) == 0 && px32(c, 0, 0) == 0x336699FF);
    CGImageRef sub = CGImageCreateWithImageInRect(im, CGRectMake(0, 0, 2, 1)); /* image rows are top-down */
    CHECK(sub && CGImageGetWidth(sub) == 2 && CGImageGetHeight(sub) == 1);
    CGImageRelease(sub);
    CGImageRelease(im);
    CGContextRelease(c);
    CGContextRelease(c2);

    /* BGRA little-endian premultiplied-first (the common macOS format) */
    c = CGBitmapContextCreate(NULL, 2, 2, 8, 0, rgb, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little);
    CHECK(c != NULL);
    CGContextSetRGBFillColor(c, 1, 0.5, 0, 1);
    CGContextFillRect(c, CGRectMake(0, 0, 2, 2));
    CHECK(px32(c, 0, 0) == 0x0080FFFF); /* bytes B G R A */
    CGContextRelease(c);
    /* ARGB big-endian, skipped alpha */
    c = CGBitmapContextCreate(NULL, 2, 2, 8, 0, rgb, kCGImageAlphaNoneSkipFirst);
    CGContextSetRGBFillColor(c, 1, 0.5, 0, 1);
    CGContextFillRect(c, CGRectMake(0, 0, 2, 2));
    CHECK((px32(c, 0, 0) & 0x00FFFFFF) == 0x00FF8000);
    CGContextRelease(c);
    /* gray */
    c = CGBitmapContextCreate(NULL, 2, 2, 8, 0, gray, kCGImageAlphaNone);
    CHECK(c != NULL);
    CGContextSetGrayFillColor(c, 0.5, 1);
    CGContextFillRect(c, CGRectMake(0, 0, 2, 2));
    CHECK(((uint8_t *)CGBitmapContextGetData(c))[0] == 128);
    CGContextRelease(c);
    /* alpha only */
    c = CGBitmapContextCreate(NULL, 2, 2, 8, 0, NULL, kCGImageAlphaOnly);
    CHECK(c != NULL);
    CGContextSetRGBFillColor(c, 1, 1, 1, 0.25);
    CGContextFillRect(c, CGRectMake(0, 0, 2, 2));
    CHECK(((uint8_t *)CGBitmapContextGetData(c))[0] == 64);
    CGContextRelease(c);

    /* transparency layer: two overlapping opaque fills at alpha 0.5 composite once */
    c = CGBitmapContextCreate(NULL, 2, 1, 8, 0, rgb, kCGImageAlphaPremultipliedLast);
    CGContextSetAlpha(c, 0.5);
    CGContextBeginTransparencyLayer(c, NULL);
    CGContextSetRGBFillColor(c, 1, 0, 0, 1);
    CGContextFillRect(c, CGRectMake(0, 0, 2, 1));
    CGContextFillRect(c, CGRectMake(0, 0, 1, 1));
    CGContextEndTransparencyLayer(c);
    CHECK(px32(c, 0, 0) == 0x80000080 && px32(c, 1, 0) == 0x80000080);
    /* without the layer the overlap is darker */
    CGContextClearRect(c, CGRectMake(0, 0, 2, 1));
    CGContextFillRect(c, CGRectMake(0, 0, 2, 1));
    CGContextFillRect(c, CGRectMake(0, 0, 1, 1));
    CHECK((px32(c, 0, 0) & 0xFF) == 0xC0 && (px32(c, 1, 0) & 0xFF) == 0x80);
    CGContextRelease(c);

    /* blend: multiply white * colour = colour; difference of equal = black */
    c = CGBitmapContextCreate(NULL, 1, 1, 8, 0, rgb, kCGImageAlphaPremultipliedLast);
    CGContextSetRGBFillColor(c, 1, 1, 1, 1);
    CGContextFillRect(c, CGRectMake(0, 0, 1, 1));
    CGContextSetBlendMode(c, kCGBlendModeMultiply);
    CGContextSetRGBFillColor(c, 0.2, 0.4, 0.6, 1);
    CGContextFillRect(c, CGRectMake(0, 0, 1, 1));
    CHECK(px32(c, 0, 0) == 0x336699FF);
    CGContextSetBlendMode(c, kCGBlendModeDifference);
    CGContextFillRect(c, CGRectMake(0, 0, 1, 1));
    CHECK(px32(c, 0, 0) == 0x000000FF);
    CGContextSetBlendMode(c, kCGBlendModeCopy);
    CGContextSetRGBFillColor(c, 0, 0, 0, 0);
    CGContextFillRect(c, CGRectMake(0, 0, 1, 1));
    CHECK(px32(c, 0, 0) == 0);
    CGContextRelease(c);

    CGColorSpaceRelease(rgb);
    CGColorSpaceRelease(gray);
}

static void gradients(void) {
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGFloat comp[8] = {0, 0, 0, 1, 1, 1, 1, 1};
    CGGradientRef g = CGGradientCreateWithColorComponents(rgb, comp, NULL, 2);
    CGContextRef c = CGBitmapContextCreate(NULL, 4, 1, 8, 0, rgb, kCGImageAlphaPremultipliedLast);
    CGContextDrawLinearGradient(c, g, CGPointMake(0, 0), CGPointMake(4, 0), 0);
    /* pixel centres at t = 0.125, 0.375, 0.625, 0.875 */
    CHECK(px32(c, 0, 0) == 0x202020FF && px32(c, 3, 0) == 0xDFDFDFFF);
    CGContextClearRect(c, CGRectMake(0, 0, 4, 1));
    CGContextDrawLinearGradient(c, g, CGPointMake(1, 0), CGPointMake(3, 0), 0);
    CHECK(px32(c, 0, 0) == 0 && px32(c, 3, 0) == 0); /* no extension */
    CGContextDrawLinearGradient(c, g, CGPointMake(1, 0), CGPointMake(3, 0),
                                kCGGradientDrawsBeforeStartLocation | kCGGradientDrawsAfterEndLocation);
    CHECK(px32(c, 0, 0) == 0x000000FF && px32(c, 3, 0) == 0xFFFFFFFF);
    CGContextRelease(c);
    CGGradientRelease(g);
    CGColorSpaceRelease(rgb);
}

/* Every unimplemented entry point must trap with a contract-valid record. */
typedef void (*thunk)(CGContextRef);
static void t_shadow(CGContextRef c) { CGContextSetShadow(c, CGSizeMake(1, 1), 2); }
static void t_shadow_color(CGContextRef c) { CGContextSetShadowWithColor(c, CGSizeMake(1, 1), 2, NULL); }
static void t_shading(CGContextRef c) { CGContextDrawShading(c, NULL); }
static void t_fpat(CGContextRef c) { CGContextSetFillPattern(c, NULL, NULL); }
static void t_spat(CGContextRef c) { CGContextSetStrokePattern(c, NULL, NULL); }
static void t_font(CGContextRef c) { CGContextSetFont(c, NULL); }
static void t_fsize(CGContextRef c) { CGContextSetFontSize(c, 12); }
static void t_tmode(CGContextRef c) { CGContextSetTextDrawingMode(c, kCGTextFill); }
static void t_tpos(CGContextRef c) { CGContextSetTextPosition(c, 0, 0); }
static void t_glyphs(CGContextRef c) { CGContextShowGlyphsAtPositions(c, NULL, NULL, 0); }
static void t_pdf(CGContextRef c) { CGContextDrawPDFPage(c, NULL); }
static void t_layer(CGContextRef c) { CGContextDrawLayerInRect(c, CGRectMake(0, 0, 1, 1), NULL); }
static void t_mklayer(CGContextRef c) { CGLayerCreateWithContext(c, CGSizeMake(1, 1), NULL); }
static void t_tiled(CGContextRef c) { CGContextDrawTiledImage(c, CGRectMake(0, 0, 1, 1), NULL); }
static void t_cfdata(CGContextRef c) { (void)c; CGDataProviderCreateWithCFData(NULL); }
static void t_file(CGContextRef c) { (void)c; CGDataProviderCreateWithFilename("x"); }
static void t_gcolors(CGContextRef c) { (void)c; CGGradientCreateWithColors(NULL, NULL, NULL); }

static bool token_ok(const char *s) {
    size_t n = strlen(s);
    if (n < 1 || n > 32) return false;
    for (size_t i = 0; i < n; i++)
        if (!((s[i] >= '0' && s[i] <= '9') || (s[i] >= 'a' && s[i] <= 'z') || s[i] == '_')) return false;
    return true;
}

static void trap_case(const char *label, thunk f, const char *want) {
    int fd[2];
    if (pipe(fd)) { perror("pipe"); exit(2); }
    pid_t pid = fork();
    if (pid == 0) {
        dup2(fd[1], 2);
        close(fd[0]);
        CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
        CGContextRef c = CGBitmapContextCreate(NULL, 1, 1, 8, 0, rgb, kCGImageAlphaPremultipliedLast);
        f(c);
        _exit(0); /* reaching here means no trap */
    }
    close(fd[1]);
    char buf[256] = {0};
    size_t got = 0;
    ssize_t k;
    while (got < sizeof buf - 1 && (k = read(fd[0], buf + got, sizeof buf - 1 - got)) > 0) got += (size_t)k;
    close(fd[0]);
    int st;
    waitpid(pid, &st, 0);
    char line[256];
    snprintf(line, sizeof line, "T0 UNSUPPORTED 0 %s\n", want);
    checks++;
    bool sig = WIFSIGNALED(st) && (WTERMSIG(st) == SIGTRAP || WTERMSIG(st) == SIGILL);
    if (!sig || strcmp(buf, line) || !token_ok(want)) {
        fails++;
        if (!quiet) fprintf(stderr, "FAIL trap %s: signaled=%d sig=%d stderr=%s", label, WIFSIGNALED(st),
                WIFSIGNALED(st) ? WTERMSIG(st) : 0, buf);
    }
}

static void traps(void) {
    struct { const char *label; thunk f; const char *want; } cases[] = {
        {"SetShadow", t_shadow, "cg_set_shadow"},
        {"SetShadowWithColor", t_shadow_color, "cg_set_shadow_with_color"},
        {"DrawShading", t_shading, "cg_draw_shading"},
        {"SetFillPattern", t_fpat, "cg_set_fill_pattern"},
        {"SetStrokePattern", t_spat, "cg_set_stroke_pattern"},
        {"SetFont", t_font, "cg_set_font"},
        {"SetFontSize", t_fsize, "cg_set_font_size"},
        {"SetTextDrawingMode", t_tmode, "cg_set_text_drawing_mode"},
        {"SetTextPosition", t_tpos, "cg_set_text_position"},
        {"ShowGlyphsAtPositions", t_glyphs, "cg_show_glyphs_at_positions"},
        {"DrawPDFPage", t_pdf, "cg_draw_pdf_page"},
        {"DrawLayerInRect", t_layer, "cg_draw_layer_in_rect"},
        {"CGLayerCreateWithContext", t_mklayer, "cg_layer_create_with_context"},
        {"DrawTiledImage", t_tiled, "cg_draw_tiled_image"},
        {"CGDataProviderCreateWithCFData", t_cfdata, "cg_data_provider_with_cfdata"},
        {"CGDataProviderCreateWithFilename", t_file, "cg_data_provider_with_filename"},
        {"CGGradientCreateWithColors", t_gcolors, "cg_gradient_create_with_colors"},
    };
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; i++) trap_case(cases[i].label, cases[i].f, cases[i].want);
}

/* Negative control for the trap checker: an implemented call must NOT trap. */
static void t_implemented(CGContextRef c) { CGContextSetAlpha(c, 0.5); }

int main(void) {
    geometry();
    affine();
    paths();
    contexts();
    gradients();
    traps();
    {
        int before = fails;
        quiet = 1;
        trap_case("negative-control", t_implemented, "cg_set_alpha");
        bool caught = fails == before + 1;
        quiet = 0;
        fails = before; /* the expected failure is the pass condition */
        checks++;
        if (!caught) { fails++; fprintf(stderr, "FAIL trap checker accepted a call that does not trap\n"); }
    }
    printf("unit: %d/%d checks pass\n", checks - fails, checks);
    return fails ? 1 : 0;
}
