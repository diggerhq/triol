// SPDX-License-Identifier: Apache-2.0
#include <AppKit/NSColor.h>
#include <AppKit/NSAppearance.h>
#include <math.h>

static inline BOOL TirolIsDark(NSAppearance *appearance) {
    NSArray *names = @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua];
    return [[appearance bestMatchFromAppearancesWithNames:names] isEqualToString:NSAppearanceNameDarkAqua];
}

// Device RGB is Cocotron's available RGB conversion. Patterns may have none.
static inline BOOL TirolReadRGB(NSColor *color, BOOL dark, double *rgba) {
    NSAppearance *appearance = [NSAppearance appearanceNamed:dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    __block BOOL converted = NO;
    [appearance performAsCurrentDrawingAppearance:^{
        NSColor *rgb = [color colorUsingColorSpaceName:NSDeviceRGBColorSpace];
        if (rgb) {
            [rgb getRed:rgba green:rgba + 1 blue:rgba + 2 alpha:rgba + 3];
            converted = YES;
        }
    }];
    return converted;
}

static inline NSColor *TirolWithOpacity(NSColor *color, double opacity, NSAppearance *appearance) {
    if (opacity == 1) return color;
    __block NSColor *result;
    [appearance performAsCurrentDrawingAppearance:^{
        result = [color colorWithAlphaComponent:color.alphaComponent * opacity];
    }];
    return result;
}
