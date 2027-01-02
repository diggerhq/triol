// U10 unit tests. Usage: units RESOURCES_DIR [trap-case]
#import "View.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;
#define CHECK(cond)                                                    \
    do {                                                               \
        if (!(cond)) {                                                 \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); \
            failures++;                                                \
        }                                                              \
    } while (0)

static NSString *S(const char *s) { return [NSString stringWithUTF8String:s]; }

static void resolve(NSColor *c, const char *app, CGFloat v[4]) {
    U10ResolveColor(c, [NSAppearance appearanceNamed:S(app)], v);
}

static void appearance(void) {
    NSAppearance *aqua = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
    NSAppearance *dark = [NSAppearance appearanceNamed:S("NSAppearanceNameDarkAqua")];
    CHECK(aqua && dark && aqua != dark);
    CHECK([[dark name] isEqualToString:NSAppearanceNameDarkAqua]);
    CHECK(!U10AppearanceIsDark(aqua) && U10AppearanceIsDark(dark));
    CHECK([NSAppearance appearanceNamed:S("NSAppearanceNameNope")] == nil);
    CHECK([NSAppearance appearanceNamed:NSAppearanceNameAccessibilityHighContrastAqua] == nil);
    CHECK([[NSAppearance appearanceNamed:NSAppearanceNameVibrantDark] allowsVibrancy]);
    CHECK(![aqua allowsVibrancy]);
    // Default is the system choice, Aqua until the host sets another.
    CHECK([NSAppearance currentDrawingAppearance] == aqua);
    U10SetSystemAppearance(dark);
    CHECK([NSAppearance currentDrawingAppearance] == dark);
    [NSAppearance setCurrentAppearance:aqua];
    CHECK([NSAppearance currentAppearance] == aqua);
    [NSAppearance setCurrentAppearance:nil];
    CHECK([NSAppearance currentDrawingAppearance] == dark);
    U10SetSystemAppearance(nil);

    id both[] = {NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
    NSArray *names = [NSArray arrayWithObjects:both count:2];
    CHECK([[dark bestMatchFromAppearancesWithNames:names] isEqualToString:NSAppearanceNameDarkAqua]);
    CHECK([[[NSAppearance appearanceNamed:NSAppearanceNameVibrantLight]
        bestMatchFromAppearancesWithNames:names] isEqualToString:NSAppearanceNameAqua]);
    id lightOnly[] = {NSAppearanceNameAqua};
    CHECK([dark bestMatchFromAppearancesWithNames:[NSArray arrayWithObjects:lightOnly count:1]] == nil);

    // A view's own appearance beats its superview's and the system's.
    TestView *root = [TestView alloc], *child = [TestView alloc];
    child->superview = root;
    CHECK([child effectiveAppearance] == aqua);
    root->appearance = dark;
    CHECK([child effectiveAppearance] == dark);
    child->appearance = aqua;
    CHECK([child effectiveAppearance] == aqua);
}

static void colors(void) {
    CGFloat l[4], d[4], v[4];
    NSColor *label = [NSColor labelColor];
    CHECK(label == [NSColor labelColor]);
    CHECK([[label catalogNameComponent] isEqualToString:@"System"]);
    CHECK([[label colorNameComponent] isEqualToString:@"labelColor"]);
    CHECK([NSColor colorWithCatalogName:@"System" colorName:@"labelColor"] == label);
    CHECK([NSColor colorWithCatalogName:@"System" colorName:@"noSuchColor"] == nil);
    CHECK([NSColor colorWithCatalogName:@"Other" colorName:@"labelColor"] == nil);
    resolve(label, "NSAppearanceNameAqua", l);
    resolve(label, "NSAppearanceNameDarkAqua", d);
    CHECK(l[0] < 0.5 && d[0] > 0.5);
    // Same role resolves differently as the drawing appearance changes.
    U10SetSystemAppearance([NSAppearance appearanceNamed:NSAppearanceNameDarkAqua]);
    U10ResolveColor([NSColor windowBackgroundColor], nil, v);
    CHECK(v[0] < 0.3);
    U10SetSystemAppearance(nil);
    U10ResolveColor([NSColor windowBackgroundColor], nil, v);
    CHECK(v[0] > 0.7);

    NSColor *half = [label colorWithAlphaComponent:0.5];
    resolve(half, "NSAppearanceNameDarkAqua", v);
    CHECK(fabs(v[3] - d[3] * 0.5) < 1e-6 && [[half colorNameComponent] isEqualToString:@"labelColor"]);
    NSColor *fixed = U10ResolvedColor(label, [NSAppearance appearanceNamed:NSAppearanceNameAqua]);
    CHECK(fabs([fixed redComponent] - l[0]) < 1e-6 && fabs([fixed alphaComponent] - l[3]) < 1e-6);

    NSColor *c = [NSColor colorWithSRGBRed:1.5 green:0.25 blue:-1 alpha:1];
    CHECK([c redComponent] == 1 && [c greenComponent] == 0.25 && [c blueComponent] == 0);
    CHECK([[NSColor colorWithWhite:0.5 alpha:1] isEqual:[NSColor grayColor]]);
    NSColor *mid = [[NSColor blackColor] blendedColorWithFraction:0.25 ofColor:[NSColor whiteColor]];
    CHECK(fabs([mid redComponent] - 0.25) < 1e-9);
    CHECK([[NSColor clearColor] alphaComponent] == 0);
}

static void fonts(void) {
    CHECK([NSFont systemFontSize] == 13 && [NSFont smallSystemFontSize] == 11 && [NSFont labelFontSize] == 10);
    NSFont *f = [NSFont systemFontOfSize:0];
    CHECK([f pointSize] == 13);
    f = [NSFont boldSystemFontOfSize:20];
    CHECK([f pointSize] == 20 && ![f isFixedPitch]);
    CHECK([f ascender] > 0 && [f descender] < 0 && [f capHeight] < [f ascender] && [f xHeight] < [f capHeight]);
    CHECK([[NSFont monospacedSystemFontOfSize:12 weight:NSFontWeightRegular] isFixedPitch]);
    CHECK([NSFont fontWithName:@"TirolSans" size:12] != nil);
    CHECK([NSFont fontWithName:@"Helvetica" size:12] == nil);
}

static int sameBytes(NSBitmapImageRep *rep, const char *dir, const char *file, int channels) {
    char path[4096];
    snprintf(path, sizeof path, "%s/%s", dir, file);
    FILE *f = fopen(path, "rb");
    if (!f) return 0;
    long n = [rep pixelsWide] * [rep pixelsHigh];
    unsigned char *want = malloc(n * channels);
    int ok = fread(want, 1, n * channels, f) == (size_t)(n * channels);
    fclose(f);
    unsigned char *got = [rep bitmapData];
    for (long i = 0; ok && i < n; i++)
        for (int k = 0; k < 3; k++)
            if (got[i * 4 + k] != want[i * channels + (channels >= 3 ? k : 0)]) ok = 0;
    if (ok && channels == 4)
        for (long i = 0; i < n; i++)
            if (got[i * 4 + 3] != want[i * 4 + 3]) ok = 0;
    free(want);
    return ok;
}

static NSImage *fileImage(const char *dir, const char *name) {
    char path[4096];
    snprintf(path, sizeof path, "%s/%s", dir, name);
    return [[NSImage alloc] initWithContentsOfFile:S(path)];
}

static void images(const char *dir) {
    [NSBundle setMainResourcePath:dir];
    NSImage *pair = [NSImage imageNamed:@"pair"];
    CHECK(pair && [NSImage imageNamed:@"pair"] == pair && [[NSImage imageNamed:@"pair.png"] size].width == 8);
    CHECK([pair size].width == 8 && [pair size].height == 8 && ![pair isTemplate]);
    NSArray *reps = [pair representations];
    CHECK([reps count] == 2);
    NSImageRep *r1 = [pair bestRepresentationForScale:1], *r2 = [pair bestRepresentationForScale:2];
    CHECK([r1 pixelsWide] == 8 && [r2 pixelsWide] == 16 && [r2 size].width == 8);
    CHECK([pair bestRepresentationForScale:3] == r2);
    CHECK(sameBytes((NSBitmapImageRep *)r1, dir, "pair.rgba", 4));
    CHECK(sameBytes((NSBitmapImageRep *)r2, dir, "pair@2x.rgba", 4));
    CHECK([NSImage imageNamed:@"missing"] == nil);
    CHECK([NSImage imageNamed:@""] == nil);
    CHECK([[NSImage imageNamed:@"dotTemplate"] isTemplate]);

    NSImage *mine = [[NSImage alloc] initWithSize:NSMakeSize(4, 4)];
    CHECK([mine setName:@"mine"] && [NSImage imageNamed:@"mine"] == mine);
    CHECK(![[[NSImage alloc] initWithSize:NSMakeSize(1, 1)] setName:@"mine"]);

    const char *rgbFiles[] = {"rgb0.png", "rgb1.png", "rgb9.png"};
    for (int i = 0; i < 3; i++) {
        NSImage *im = fileImage(dir, rgbFiles[i]);
        CHECK(im && [im size].width == 33 && [im size].height == 17);
        if (im) CHECK(sameBytes((NSBitmapImageRep *)[im bestRepresentationForScale:1], dir, "rgb.rgb", 3));
    }
    NSImage *g = fileImage(dir, "grey.png");
    CHECK(g && sameBytes((NSBitmapImageRep *)[g bestRepresentationForScale:1], dir, "grey.raw", 1));
    NSImage *ga = fileImage(dir, "ga.png");
    NSBitmapImageRep *gar = (NSBitmapImageRep *)[ga bestRepresentationForScale:1];
    CHECK(ga && [gar bitmapData][4] == 50 && [gar bitmapData][7] == 205);
    NSImage *pal = fileImage(dir, "pal2.png");
    unsigned char *pp = [(NSBitmapImageRep *)[pal bestRepresentationForScale:1] bitmapData];
    CHECK(pal && pp[0] == 255 && pp[3] == 255 && pp[5] == 255 && pp[7] == 0 && pp[10] == 255 &&
          pp[12] == 10 && pp[14] == 30);
    const char *broken[] = {"badcrc.png", "truncated.png", "badfilter.png", "badadler.png", "absent.png"};
    for (int i = 0; i < 5; i++) CHECK(fileImage(dir, broken[i]) == nil);

    // Symbols: original glyphs, templates with 1x and 2x reps.
    NSImage *sym = [NSImage imageWithSystemSymbolName:@"trash" accessibilityDescription:@"Delete"];
    CHECK(sym && [sym isTemplate] && [[sym representations] count] == 2 && [sym size].width == 16);
    CHECK([[sym accessibilityDescription] isEqualToString:@"Delete"]);
    CHECK([NSImage imageWithSystemSymbolName:@"no.such.symbol" accessibilityDescription:nil] == nil);
    CHECK([NSImage imageNamed:@"trash"] == nil); // symbols are not bundle names
    CHECK([[NSImage imageNamed:@"NSAddTemplate"] isTemplate]);
    const char *all[] = {"checkmark", "xmark", "plus", "minus", "chevron.left", "chevron.right", "chevron.up",
                         "chevron.down", "circle", "circle.fill", "square", "square.fill", "magnifyingglass",
                         "info.circle", "exclamationmark.triangle", "folder", "doc", "star.fill", "trash",
                         "gearshape"};
    for (int i = 0; i < 20; i++) {
        NSImage *s = [NSImage imageWithSystemSymbolName:S(all[i]) accessibilityDescription:nil];
        NSBitmapImageRep *r = (NSBitmapImageRep *)[s bestRepresentationForScale:2];
        int ink = 0;
        for (long p = 0; r && p < 32 * 32; p++) ink += [r bitmapData][p * 4 + 3] > 128;
        CHECK(s && ink > 20 && ink < 32 * 32 * 3 / 4);
    }

    // Drawing: raw template pixels vs tinted by role.
    NSBitmapImageRep *bm = [[NSBitmapImageRep alloc] initWithPixelsWide:8 pixelsHigh:8];
    NSImage *dot = [NSImage imageNamed:@"dotTemplate"];
    U10SetSystemAppearance([NSAppearance appearanceNamed:NSAppearanceNameDarkAqua]);
    U10SetDrawingTarget(bm, 1);
    [dot drawInRect:NSMakeRect(0, 0, 8, 8)];
    CHECK([bm bitmapData][(3 * 8 + 3) * 4] == 0 && [bm bitmapData][(3 * 8 + 3) * 4 + 3] == 255);
    U10DrawImageTinted(dot, NSMakeRect(0, 0, 8, 8), [NSColor controlAccentColor]);
    CGFloat acc[4];
    resolve([NSColor controlAccentColor], "NSAppearanceNameDarkAqua", acc);
    CHECK([bm bitmapData][(3 * 8 + 3) * 4 + 2] == (unsigned char)lround(acc[2] * 255));
    CHECK([bm bitmapData][3] == 0); // outside the mask stays clear
    U10SetDrawingTarget(nil, 1);
    U10SetSystemAppearance(nil);
}

static int trap(const char *dir, const char *which) {
    [NSBundle setMainResourcePath:dir];
    if (!strcmp(which, "interlaced")) fileImage(dir, "interlaced.png");
    if (!strcmp(which, "deep")) fileImage(dir, "deep.png");
    if (!strcmp(which, "tiff")) [NSImage imageNamed:@"photo"];
    if (!strcmp(which, "car")) [NSImage imageNamed:@"AppIcon"];
    if (!strcmp(which, "system")) [NSImage imageNamed:@"NSUserGuest"];
    if (!strcmp(which, "components")) [[NSColor labelColor] redComponent];
    if (!strcmp(which, "nocontext")) NSRectFill(NSMakeRect(0, 0, 1, 1));
    fprintf(stderr, "no trap for %s\n", which);
    return 1;
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    if (argc > 2) return trap(argv[1], argv[2]);
    appearance();
    colors();
    fonts();
    images(argv[1]);
    if (failures) {
        fprintf(stderr, "%d failures\n", failures);
        return 1;
    }
    printf("units ok\n");
    return 0;
}
