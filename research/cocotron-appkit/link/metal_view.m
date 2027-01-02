// Import both class and metaclass by subclassing the real view.
#import <MetalKit/MTKView.h>

@interface ProbeView : MTKView
@end
@implementation ProbeView
@end

int main(void) {
    @autoreleasepool {
        ProbeView *view = [[ProbeView alloc] initWithFrame:CGRectMake(0, 0, 48, 32) device:nil];
        if (!view) return 81;
        view.paused = YES;
        view.preferredFramesPerSecond = 24;
        if (!view.paused || view.preferredFramesPerSecond != 24) return 82;
        if (!view.layer || view.device) return 83;
        [view releaseDrawables];
        [view release];
    }
    return 37;
}
