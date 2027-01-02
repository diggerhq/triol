// U10 scene: draws a window's worth of semantic roles and one template
// symbol in a given appearance, then writes the pixels (PPM) and the region
// map (JSON) for grade.py. Usage: scene aqua|darkAqua out.ppm out.json [--untinted]
#import "View.h"
#include <stdio.h>
#include <string.h>

static const char *const swatches[] = {
    "labelColor", "secondaryLabelColor", "tertiaryLabelColor", "quaternaryLabelColor",
    "textColor", "separatorColor", "controlAccentColor", "linkColor",
};
enum { kSwatches = sizeof swatches / sizeof *swatches, kW = 200, kH = 80, kScale = 2 };

@interface SceneView : TestView
@end
@implementation SceneView
- (void)drawRect:(NSRect)dirty {
    [[NSColor windowBackgroundColor] set];
    NSRectFill(dirty);
    for (int i = 0; i < kSwatches; i++) {
        [[NSColor colorWithCatalogName:@"System"
                             colorName:[NSString stringWithUTF8String:swatches[i]]] set];
        NSRectFill(NSMakeRect(10 + 22 * i, 10, 20, 20));
    }
    [[NSColor textBackgroundColor] set];
    NSRectFill(NSMakeRect(60, 40, 30, 30));
}
@end

int main(int argc, char **argv) {
    if (argc < 4) return 2;
    NSAppearance *a = [NSAppearance appearanceNamed:[NSString stringWithUTF8String:
        strcmp(argv[1], "darkAqua") == 0 ? "NSAppearanceNameDarkAqua" : "NSAppearanceNameAqua"]];
    BOOL untinted = argc > 4 && strcmp(argv[4], "--untinted") == 0;
    U10SetSystemAppearance(a);

    SceneView *root = [SceneView alloc];
    root->frame = NSMakeRect(0, 0, kW, kH);
    TestImageView *iv = [TestImageView alloc];
    iv->superview = root;
    iv->frame = NSMakeRect(10, 40, 32, 32);
    iv->image = [NSImage imageWithSystemSymbolName:@"checkmark" accessibilityDescription:@"done"];
    iv->skipTint = untinted;
    if (!iv->image) return 3;

    NSBitmapImageRep *bm = [[NSBitmapImageRep alloc] initWithPixelsWide:kW * kScale pixelsHigh:kH * kScale];
    TestRender(root, bm, kScale);
    TestRender(iv, bm, kScale);

    FILE *f = fopen(argv[2], "wb");
    if (!f) return 4;
    fprintf(f, "P6\n%d %d\n255\n", kW * kScale, kH * kScale);
    unsigned char *d = [bm bitmapData];
    for (int i = 0; i < kW * kScale * kH * kScale; i++) fwrite(d + 4 * i, 1, 3, f);
    fclose(f);

    f = fopen(argv[3], "w");
    if (!f) return 4;
    fprintf(f, "{\"v\":0,\"appearance\":\"%s\",\"scale\":%d,\"regions\":[", argv[1], kScale);
    for (int i = 0; i < kSwatches; i++)
        fprintf(f, "{\"role\":\"%s\",\"rect\":[%d,10,20,20]},", swatches[i], 10 + 22 * i);
    fprintf(f, "{\"role\":\"textBackgroundColor\",\"rect\":[60,40,30,30]},");
    fprintf(f, "{\"role\":\"windowBackgroundColor\",\"rect\":[150,40,40,30]}],");
    fprintf(f, "\"template\":{\"symbol\":\"checkmark\",\"rect\":[10,40,32,32]}}\n");
    fclose(f);
    return 0;
}
