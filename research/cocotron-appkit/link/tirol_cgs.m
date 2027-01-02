// Built into the scratch CGS translation unit for the C05 capture harness.
#import <CoreGraphics/CGSScreen.h>
#ifdef TIROL_LAUNCHER
#include "launcher.h"
// CGS caches the screen object. Query current policy on every getter.
__attribute__((visibility("hidden")))
@interface TirolLauncherScreen : CGSScreen
@end
@implementation TirolLauncherScreen
- (CGRect)freeArea {
    struct tirol_points area = tirol_work_area(0);
    return CGRectMake(area.x, area.y, area.w, area.h);
}
@end
#endif

__attribute__((visibility("hidden")))
@interface TirolCGSConnection : CGSConnection
@end

@implementation TirolCGSConnection
+ (BOOL)isAvailable { return YES; }
- (NSArray<CGSScreen *> *)buildScreens {
#ifdef TIROL_LAUNCHER
    CGSScreen *screen = [[[TirolLauncherScreen alloc] init] autorelease];
#else
    CGSScreen *screen = [[[CGSScreen alloc] init] autorelease];
#endif
    if (!screen) return nil;
    screen.displayID = 1;
    screen.name = @"Tirol";
    screen.bounds = CGRectMake(0, 0, 400, 300);
    screen.freeArea = screen.bounds;
    screen.backingScale = 2;
    screen.nativeFrame = CGRectMake(0, 0, 800, 600);
    screen.hasNativeFrame = YES;
    screen.modes = @[@{@"Width": @400, @"Height": @300,
                       @"PixelWidth": @800, @"PixelHeight": @600,
                       @"Depth": @24, @"RefreshRate": @0}];
    screen.currentMode = 0;
    return @[screen];
}
// No native window server handle. AppKit owns the one-shot XRGB sender.
- (void *)nativeDisplay { return NULL; }
- (CGSWindow *)newWindow:(CGSRegionRef)region { return nil; }
@end

static void _CGSLoadBackend(void) {
    g_backendClass = [TirolCGSConnection class];
}
