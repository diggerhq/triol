// U10 test stub of the NSView host (U01/U03 own the real NSView and controls).
#import "../Appearance.h"

@interface TestView : NSObject {
@public
    TestView *superview;
    NSAppearance *appearance;
    NSRect frame;
}
- (NSAppearance *)effectiveAppearance;
- (void)drawRect:(NSRect)dirty;
@end

// Stand-in for an image view or button cell drawing template content.
@interface TestImageView : TestView {
@public
    NSImage *image;
    NSColor *contentTintColor;
    BOOL skipTint; // negative control: draw the template raw
}
@end

// Draws `view` into `bitmap` the way a window's display pass would: the
// view's effective appearance becomes the drawing appearance for the call.
void TestRender(TestView *view, NSBitmapImageRep *bitmap, CGFloat scale);
