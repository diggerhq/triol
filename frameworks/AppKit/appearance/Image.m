// Tirol AppKit U10: NSImageRep, NSBitmapImageRep, NSImage, named images and
// Tirol's original symbol set. Original code; no Apple artwork is used or
// reproduced. Symbol glyphs are Tirol's own geometry for the public names.
#import "Appearance.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <sys/stat.h>

void U10BlendPixel(unsigned char *p, const CGFloat src[4]);
BOOL U10TargetSpan(NSRect r, long span[4], CGFloat *scale);
unsigned char *U10TargetPixel(long x, long y);

@implementation NSImageRep
- (NSSize)size { return size; }
- (void)setSize:(NSSize)s { size = s; }
- (NSInteger)pixelsWide { return pixelsWide; }
- (NSInteger)pixelsHigh { return pixelsHigh; }
@end

@implementation NSBitmapImageRep
- (id)initWithPixelsWide:(NSInteger)w pixelsHigh:(NSInteger)h {
    if (w <= 0 || h <= 0 || w > 16384 || h > 16384) U10Unsupported("bitmap_size");
    pixelsWide = w;
    pixelsHigh = h;
    size = NSMakeSize((CGFloat)w, (CGFloat)h);
    data = calloc((size_t)w * (size_t)h, 4);
    if (!data) U10Unsupported("bitmap_alloc");
    return self;
}
- (void)dealloc {
    free(data);
    [super dealloc];
}
- (unsigned char *)bitmapData { return data; }
- (NSInteger)bytesPerRow { return pixelsWide * 4; }
- (NSInteger)samplesPerPixel { return 4; }
- (NSColor *)colorAtX:(NSInteger)x y:(NSInteger)y {
    if (x < 0 || y < 0 || x >= pixelsWide || y >= pixelsHigh) return nil;
    unsigned char *p = data + (y * pixelsWide + x) * 4;
    return [NSColor colorWithSRGBRed:p[0] / 255.0 green:p[1] / 255.0 blue:p[2] / 255.0 alpha:p[3] / 255.0];
}
@end

// ---- Named image registry -------------------------------------------------

enum { kMaxNamed = 256 };
static NSImage *named[kMaxNamed];
static NSUInteger namedCount;

static NSImage *lookupNamed(NSString *n) {
    for (NSUInteger i = 0; i < namedCount; i++)
        if ([[named[i] name] isEqualToString:n]) return named[i];
    return nil;
}

static BOOL fileExists(const char *path) {
    struct stat st;
    return stat(path, &st) == 0 && S_ISREG(st.st_mode);
}

static NSBitmapImageRep *loadPNGFile(const char *path) {
    FILE *f = fopen(path, "rb");
    if (!f) return nil;
    unsigned char *buf = NULL;
    size_t len = 0, cap = 0;
    for (;;) {
        if (len == cap) {
            cap = cap ? cap * 2 : 65536;
            if (cap > (64u << 20)) break;
            unsigned char *p = realloc(buf, cap);
            if (!p) break;
            buf = p;
        }
        size_t got = fread(buf + len, 1, cap - len, f);
        if (!got) break;
        len += got;
    }
    fclose(f);
    NSBitmapImageRep *rep = buf ? U10DecodePNG(buf, len) : nil;
    free(buf);
    return rep;
}

static const char *extensionOf(const char *path) {
    const char *slash = strrchr(path, '/'), *dot = strrchr(path, '.');
    return dot && (!slash || dot > slash) ? dot + 1 : NULL;
}

// Other image formats are not decoded in this slice.
static void trapFormat(const char *ext) {
    char what[33];
    snprintf(what, sizeof what, "image_decode_%s", ext);
    for (char *c = what; *c; c++)
        if (!((*c >= 'a' && *c <= 'z') || (*c >= '0' && *c <= '9') || *c == '_')) *c = '_';
    U10Unsupported(what);
}

static const char *const otherFormats[] = {"tiff", "tif", "jpg", "jpeg", "pdf", "icns", "heic", "gif", "bmp"};

NSImage *U10SymbolImage(const char *symbol, BOOL strict);

@implementation NSImage
- (id)initWithSize:(NSSize)s {
    size = s;
    return self;
}

- (id)initWithContentsOfFile:(NSString *)path {
    const char *p = [path UTF8String];
    const char *ext = extensionOf(p);
    if (!fileExists(p)) {
        [self release];
        return nil;
    }
    if (ext && strcmp(ext, "png") != 0) trapFormat(ext);
    NSBitmapImageRep *rep = loadPNGFile(p);
    if (!rep) {
        [self release];
        return nil;
    }
    size = [rep size];
    [self addRepresentation:rep];
    [rep release];
    return self;
}

- (void)dealloc {
    for (NSUInteger i = 0; i < repCount; i++) [reps[i] release];
    free(reps);
    [super dealloc];
}

// Search order: registered names, the app bundle's loose files (name.png and
// name@2x.png as reps of one image), the bundle's asset catalog, then the
// system names and symbol aliases.
+ (NSImage *)imageNamed:(NSString *)n {
    if (!n || ![n length]) return nil;
    NSImage *img = lookupNamed(n);
    if (img) return img;
    const char *cn = [n UTF8String];
    if (strchr(cn, '/')) return nil;
    NSString *res = [[NSBundle mainBundle] resourcePath];
    if (res) {
        const char *dir = [res UTF8String];
        char path[4096];
        const char *ext = extensionOf(cn);
        size_t base = ext ? (size_t)(ext - cn - 1) : strlen(cn);
        if (ext && strcmp(ext, "png") != 0) {
            snprintf(path, sizeof path, "%s/%s", dir, cn);
            if (fileExists(path)) trapFormat(ext);
        } else {
            NSBitmapImageRep *one = nil, *two = nil;
            snprintf(path, sizeof path, "%s/%.*s.png", dir, (int)base, cn);
            if (fileExists(path)) one = loadPNGFile(path);
            snprintf(path, sizeof path, "%s/%.*s@2x.png", dir, (int)base, cn);
            if (fileExists(path)) two = loadPNGFile(path);
            if (one || two) {
                img = [NSImage alloc];
                NSSize pts = one ? [one size]
                                 : NSMakeSize([two pixelsWide] / 2.0, [two pixelsHigh] / 2.0);
                [img initWithSize:pts];
                if (one) {
                    [img addRepresentation:one];
                    [one release];
                }
                if (two) {
                    [two setSize:pts];
                    [img addRepresentation:two];
                    [two release];
                }
                // Loose files whose name ends in "Template" are templates.
                size_t tl = strlen("Template");
                if (base >= tl && strncmp(cn + base - tl, "Template", tl) == 0) [img setTemplate:YES];
                [img setName:n];
                return img;
            }
            for (size_t i = 0; i < sizeof otherFormats / sizeof *otherFormats; i++) {
                snprintf(path, sizeof path, "%s/%.*s.%s", dir, (int)base, cn, otherFormats[i]);
                if (fileExists(path)) trapFormat(otherFormats[i]);
            }
        }
        snprintf(path, sizeof path, "%s/Assets.car", dir);
        if (fileExists(path)) U10Unsupported("asset_catalog_car");
    }
    img = U10SymbolImage(cn, NO);
    if (img) {
        [img setName:n];
        return img;
    }
    if (strncmp(cn, "NS", 2) == 0) U10Unsupported("named_system_image");
    return nil;
}

+ (NSImage *)imageWithSystemSymbolName:(NSString *)s accessibilityDescription:(NSString *)d {
    NSImage *img = U10SymbolImage([s UTF8String], YES);
    if (img) img->accessibilityDescription = d;
    return [img autorelease];
}

- (NSSize)size { return size; }
- (void)setSize:(NSSize)s { size = s; }
- (void)addRepresentation:(NSImageRep *)rep {
    NSImageRep **p = realloc(reps, sizeof *reps * (repCount + 1));
    if (!p) U10Unsupported("image_alloc");
    reps = p;
    reps[repCount++] = [rep retain];
    if (size.width == 0 && size.height == 0) size = [rep size];
}
- (NSArray *)representations { return [NSArray arrayWithObjects:reps count:repCount]; }
- (BOOL)isTemplate { return isTemplate; }
- (void)setTemplate:(BOOL)t { isTemplate = t; }
- (NSString *)name { return name; }
- (BOOL)setName:(NSString *)n {
    if (n && lookupNamed(n) && lookupNamed(n) != self) return NO;
    if (name) {
        for (NSUInteger i = 0; i < namedCount; i++)
            if (named[i] == self) {
                named[i] = named[--namedCount];
                [self release];
                break;
            }
    }
    name = n;
    if (n) {
        if (namedCount == kMaxNamed) U10Unsupported("named_image_table_full");
        named[namedCount++] = [self retain];
    }
    return YES;
}
- (NSString *)accessibilityDescription { return accessibilityDescription; }

// Smallest rep whose pixel density covers the scale, else the densest.
- (NSImageRep *)bestRepresentationForScale:(CGFloat)scale {
    NSImageRep *best = nil;
    CGFloat bestDensity = 0;
    for (NSUInteger i = 0; i < repCount; i++) {
        NSImageRep *r = reps[i];
        CGFloat dens = [r size].width > 0 ? [r pixelsWide] / [r size].width : 1;
        BOOL covers = dens >= scale - 1e-9, bestCovers = best && bestDensity >= scale - 1e-9;
        if (!best || (covers && (!bestCovers || dens < bestDensity)) || (!covers && !bestCovers && dens > bestDensity)) {
            best = r;
            bestDensity = dens;
        }
    }
    return best;
}

- (void)drawInRect:(NSRect)r { U10DrawImageTinted(self, r, nil); }
@end

void U10DrawImageTinted(NSImage *img, NSRect r, NSColor *tint) {
    long s[4];
    CGFloat scale;
    if (!img || !U10TargetSpan(r, s, &scale)) return;
    NSImageRep *rep = [img bestRepresentationForScale:scale];
    if (!rep) return;
    if ([rep class] != [NSBitmapImageRep class]) U10Unsupported("image_rep_kind");
    NSBitmapImageRep *b = (NSBitmapImageRep *)rep;
    CGFloat tc[4];
    BOOL tinted = [img isTemplate] && tint;
    if (tinted) U10ResolveColor(tint, nil, tc);
    long pw = [b pixelsWide], ph = [b pixelsHigh];
    CGFloat x0 = r.origin.x * scale, y0 = r.origin.y * scale;
    CGFloat w = r.size.width * scale, h = r.size.height * scale;
    const unsigned char *src = [b bitmapData];
    for (long y = s[1]; y < s[3]; y++) {
        long sy = (long)floor((y + 0.5 - y0) / h * ph);
        if (sy < 0 || sy >= ph) continue;
        for (long x = s[0]; x < s[2]; x++) {
            long sx = (long)floor((x + 0.5 - x0) / w * pw);
            if (sx < 0 || sx >= pw) continue;
            const unsigned char *p = src + (sy * pw + sx) * 4;
            CGFloat c[4];
            if (tinted) {
                // Template: only the alpha channel carries the shape.
                c[0] = tc[0];
                c[1] = tc[1];
                c[2] = tc[2];
                c[3] = tc[3] * p[3] / 255.0;
            } else {
                for (int k = 0; k < 4; k++) c[k] = p[k] / 255.0;
            }
            if (c[3] > 0) U10BlendPixel(U10TargetPixel(x, y), c);
        }
    }
}

// ---- Tirol symbol set -----------------------------------------------------
// Each glyph is a short list of primitives on a 16x16 unit grid (y down).
// Shapes are Tirol's own, drawn for legibility at 16 and 32 pixels.

typedef enum { kEnd, kLine, kRing, kDisc, kBox, kFrame, kPoly } Op;
typedef struct {
    Op op;
    float a[10]; // line: x0 y0 x1 y1 width; ring: cx cy r width; disc: cx cy r;
                 // box/frame: x0 y0 x1 y1 [width]; poly: n then up to 4 points
} Prim;
typedef struct {
    const char *name;
    Prim p[6];
} Glyph;

static const Glyph glyphs[] = {
    {"checkmark", {{kLine, {2.5, 8.5, 6.5, 12.5, 1.8}}, {kLine, {6.5, 12.5, 13.5, 3.5, 1.8}}}},
    {"xmark", {{kLine, {3.5, 3.5, 12.5, 12.5, 1.8}}, {kLine, {12.5, 3.5, 3.5, 12.5, 1.8}}}},
    {"plus", {{kLine, {8, 2.5, 8, 13.5, 1.8}}, {kLine, {2.5, 8, 13.5, 8, 1.8}}}},
    {"minus", {{kLine, {2.5, 8, 13.5, 8, 1.8}}}},
    {"chevron.left", {{kLine, {10.5, 2.5, 5, 8, 1.8}}, {kLine, {5, 8, 10.5, 13.5, 1.8}}}},
    {"chevron.right", {{kLine, {5.5, 2.5, 11, 8, 1.8}}, {kLine, {11, 8, 5.5, 13.5, 1.8}}}},
    {"chevron.up", {{kLine, {2.5, 10.5, 8, 5, 1.8}}, {kLine, {8, 5, 13.5, 10.5, 1.8}}}},
    {"chevron.down", {{kLine, {2.5, 5.5, 8, 11, 1.8}}, {kLine, {8, 11, 13.5, 5.5, 1.8}}}},
    {"circle", {{kRing, {8, 8, 6, 1.5}}}},
    {"circle.fill", {{kDisc, {8, 8, 6.75}}}},
    {"square", {{kFrame, {2, 2, 14, 14, 1.5}}}},
    {"square.fill", {{kBox, {1.5, 1.5, 14.5, 14.5}}}},
    {"magnifyingglass", {{kRing, {6.5, 6.5, 4.5, 1.6}}, {kLine, {9.8, 9.8, 14, 14, 2.0}}}},
    {"info.circle", {{kRing, {8, 8, 6.5, 1.3}}, {kDisc, {8, 4.9, 1.0}}, {kLine, {8, 7.3, 8, 11.8, 1.6}}}},
    {"exclamationmark.triangle",
     {{kPoly, {3, 8, 1.5, 15, 14, 1, 14}}, {kLine, {8, 6, 8, 9.8, 1.6}}, {kDisc, {8, 12, 0.9}}}},
    {"folder", {{kPoly, {4, 1, 3, 6, 3, 7.5, 4.5, 1, 4.5}}, {kBox, {1, 4.5, 15, 13.5}}}},
    {"doc", {{kFrame, {3, 1.5, 13, 14.5, 1.4}}, {kLine, {5.5, 6, 10.5, 6, 1.2}}, {kLine, {5.5, 9, 10.5, 9, 1.2}}}},
    {"star.fill", {{kPoly, {3, 8, 1, 10.2, 7, 5.8, 7}}, {kPoly, {3, 1.5, 6.4, 14.5, 6.4, 8, 11}},
                   {kPoly, {3, 8, 10, 3.8, 14.8, 5.6, 8}}, {kPoly, {3, 8, 10, 12.2, 14.8, 10.4, 8}}}},
    {"trash", {{kLine, {2, 4, 14, 4, 1.4}}, {kBox, {6, 1.5, 10, 3}}, {kFrame, {3.5, 4, 12.5, 14.5, 1.4}},
               {kLine, {8, 6.5, 8, 12, 1.2}}}},
    {"gearshape", {{kRing, {8, 8, 4, 2.4}}, {kLine, {8, 1, 8, 15, 2.2}}, {kLine, {1, 8, 15, 8, 2.2}},
                   {kLine, {3, 3, 13, 13, 2.2}}, {kLine, {13, 3, 3, 13, 2.2}}, {kDisc, {8, 8, 5}}}},
};

// System names that resolve to a symbol (NSImageName constants' values).
static const char *const aliases[][2] = {
    {"NSAddTemplate", "plus"},          {"NSRemoveTemplate", "minus"},
    {"NSStopProgressTemplate", "xmark"}, {"NSMenuOnStateTemplate", "checkmark"},
    {"NSGoLeftTemplate", "chevron.left"}, {"NSGoRightTemplate", "chevron.right"},
    {"NSInfo", "info.circle"},           {"NSCaution", "exclamationmark.triangle"},
    {"NSFolder", "folder"},              {"NSActionTemplate", "gearshape"},
};

static float segDist(float px, float py, float x0, float y0, float x1, float y1) {
    float dx = x1 - x0, dy = y1 - y0, l = dx * dx + dy * dy;
    float t = l > 0 ? ((px - x0) * dx + (py - y0) * dy) / l : 0;
    t = t < 0 ? 0 : t > 1 ? 1 : t;
    float ex = px - (x0 + t * dx), ey = py - (y0 + t * dy);
    return sqrtf(ex * ex + ey * ey);
}

static int inside(const Prim *p, float x, float y) {
    const float *a = p->a;
    switch (p->op) {
    case kLine: return segDist(x, y, a[0], a[1], a[2], a[3]) <= a[4] / 2;
    case kRing: {
        float d = sqrtf((x - a[0]) * (x - a[0]) + (y - a[1]) * (y - a[1]));
        return fabsf(d - a[2]) <= a[3] / 2;
    }
    case kDisc: return (x - a[0]) * (x - a[0]) + (y - a[1]) * (y - a[1]) <= a[2] * a[2];
    case kBox: return x >= a[0] && x <= a[2] && y >= a[1] && y <= a[3];
    case kFrame: {
        float h = a[4] / 2;
        int outer = x >= a[0] - h && x <= a[2] + h && y >= a[1] - h && y <= a[3] + h;
        int inner = x > a[0] + h && x < a[2] - h && y > a[1] + h && y < a[3] - h;
        return outer && !inner;
    }
    case kPoly: {
        int n = (int)a[0], in = 0;
        const float *v = a + 1;
        for (int i = 0, j = n - 1; i < n; j = i++)
            if ((v[2 * i + 1] > y) != (v[2 * j + 1] > y) &&
                x < (v[2 * j] - v[2 * i]) * (y - v[2 * i + 1]) / (v[2 * j + 1] - v[2 * i + 1]) + v[2 * i])
                in = !in;
        return in;
    }
    default: return 0;
    }
}

// Rasterise with 4x4 supersampling into an alpha mask (RGB black).
static NSBitmapImageRep *rasterise(const Glyph *g, int px) {
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithPixelsWide:px pixelsHigh:px];
    unsigned char *d = [rep bitmapData];
    float k = 16.0f / px;
    for (int y = 0; y < px; y++)
        for (int x = 0; x < px; x++) {
            int hits = 0;
            for (int sy = 0; sy < 4; sy++)
                for (int sx = 0; sx < 4; sx++) {
                    float ux = (x + (sx + 0.5f) / 4) * k, uy = (y + (sy + 0.5f) / 4) * k;
                    for (int i = 0; i < 6 && g->p[i].op != kEnd; i++)
                        if (inside(&g->p[i], ux, uy)) {
                            hits++;
                            break;
                        }
                }
            d[(y * px + x) * 4 + 3] = (unsigned char)(hits * 255 / 16);
        }
    return rep;
}

NSImage *U10SymbolImage(const char *sym, BOOL strict) {
    // imageNamed: reaches symbols only through system-name aliases.
    if (!strict) {
        const char *alias = NULL;
        for (size_t i = 0; i < sizeof aliases / sizeof *aliases; i++)
            if (strcmp(aliases[i][0], sym) == 0) alias = aliases[i][1];
        if (!alias) return nil;
        sym = alias;
    }
    for (size_t i = 0; i < sizeof glyphs / sizeof *glyphs; i++) {
        if (strcmp(glyphs[i].name, sym) != 0) continue;
        NSImage *img = [[NSImage alloc] initWithSize:NSMakeSize(16, 16)];
        for (int scale = 1; scale <= 2; scale++) {
            NSBitmapImageRep *r = rasterise(&glyphs[i], 16 * scale);
            [r setSize:NSMakeSize(16, 16)];
            [img addRepresentation:r];
            [r release];
        }
        [img setTemplate:YES];
        return img;
    }
    return nil; // unknown symbol name: nil, as on the Mac
}
