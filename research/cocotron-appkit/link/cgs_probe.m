// Exercise CoreGraphics without creating NSApplication or submitting pixels.
#import <CoreGraphics/CGDirectDisplay.h>
#import <CoreGraphics/CGSServerSPI.h>

int main(void) {
    @autoreleasepool {
        CGSConnectionID connection = CGSMainConnectionID();
        if (!connection || connection != CGSMainConnectionID()) return 41;
        CGDirectDisplayID displays[2];
        uint32_t count = 0;
        if (CGGetActiveDisplayList(2, displays, &count) != kCGErrorSuccess ||
            count != 1 || displays[0] != 1 || CGMainDisplayID() != displays[0]) return 42;
        CGRect frame = CGDisplayBounds(displays[0]);
        if (frame.origin.x || frame.origin.y || frame.size.width != 400 ||
            frame.size.height != 300) return 43;
        CGDisplayModeRef mode = CGDisplayCopyDisplayMode(displays[0]);
        if (!mode) return 44;
        int ok = CGDisplayModeGetWidth(mode) == 400 && CGDisplayModeGetHeight(mode) == 300 &&
                 CGDisplayModeGetPixelWidth(mode) == 800 && CGDisplayModeGetPixelHeight(mode) == 600;
        CGDisplayModeRelease(mode);
        if (!ok) return 45;
    }
    return 37;
}
