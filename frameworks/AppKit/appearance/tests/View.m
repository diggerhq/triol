#import "View.h"

@implementation TestView
- (NSAppearance *)effectiveAppearance {
    for (TestView *v = self; v; v = v->superview)
        if (v->appearance) return v->appearance;
    return U10SystemAppearance();
}
- (void)drawRect:(NSRect)dirty { (void)dirty; }
@end

@implementation TestImageView
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    if ([image isTemplate] && !skipTint)
        U10DrawImageTinted(image, frame, contentTintColor ? contentTintColor : [NSColor labelColor]);
    else
        [image drawInRect:frame];
}
@end

void TestRender(TestView *view, NSBitmapImageRep *bitmap, CGFloat scale) {
    NSAppearance *saved = [NSAppearance currentDrawingAppearance];
    [NSAppearance setCurrentAppearance:[view effectiveAppearance]];
    U10SetDrawingTarget(bitmap, scale);
    [view drawRect:view->frame];
    U10SetDrawingTarget(nil, 1);
    [NSAppearance setCurrentAppearance:saved == U10SystemAppearance() ? nil : saved];
}
