// Tirol AppKit U10-3: block-based dynamic colors and the drawing appearance
// scope. Original code written from public interface facts (class and
// selector names). No SDK headers.
//
// Built over U10's appearance interface (Appearance.h). U10 consumes this
// module for NSColor resolution; U03 controls draw through it.
#import "Appearance.h"

typedef NSColor *(^U103ColorProvider)(NSAppearance *appearance);

@interface NSColor (U103DynamicProvider)
// A color whose value is the provider's result for the appearance it is
// drawn in. The provider runs at most once per appearance until the cache is
// invalidated; it must return a static (non-dynamic) color.
+ (NSColor *)colorWithName:(NSString *)name dynamicProvider:(U103ColorProvider)provider;
@end

@interface NSAppearance (U103DrawingScope)
// Runs block with the receiver as the current drawing appearance, then
// restores the previous one, also when the block raises. Nests.
- (void)performAsCurrentDrawingAppearance:(void (^)(void))block;
@end

// Host hooks (not Apple API).
// YES for provider colors and U10's semantic roles.
BOOL U103ColorIsDynamic(NSColor *c);
// Resolves c for appearance a (nil: the current drawing appearance) into a
// static color. Static colors come back unchanged. U10's NSColor resolution
// calls this for provider colors.
NSColor *U103ResolveDynamicColor(NSColor *c, NSAppearance *a);
// Drops every cached provider result (system colors changed). The cache is
// also dropped when U10's system appearance changes.
void U103InvalidateDynamicColors(void);

// Optional U10 hook (weak): the explicit drawing appearance set with
// +setCurrentAppearance:, nil when it falls back to the system appearance.
// Absent at worker/U10 be094f3; see README "Restore without the hook".
NSAppearance *U10DrawingAppearanceOverride(void) __attribute__((weak));
