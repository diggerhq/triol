// Tirol AppKit U10-3: dynamic provider colors and drawing appearance scope.
// Original. Single-threaded like the U10 slice: drawing runs on the main
// thread; the cache and the scope are not locked.
//
// Test-only mutants (negative controls, never built by default):
//   U103_MUTANT_NO_RESTORE    scope exit resets to the system appearance
//   U103_MUTANT_NO_FINALLY    scope is not restored when the block raises
//   U103_MUTANT_SHARED_CACHE  cache ignores the appearance
#import "DynamicColor.h"
#include <Block.h>

extern Class objc_getClass(const char *name);

enum { kSlots = 4 }; // U10 has four named appearances

typedef struct {
    NSAppearance *appearance;
    unsigned generation;
    NSColor *resolved; // retained
} Slot;

@interface U103ProviderColor : NSColor {
@public
    NSString *name;
    U103ColorProvider provider; // Block_copy'd
    Slot slots[kSlots];
    unsigned next;
}
@end

// Bumped to invalidate every cached slot at once.
static unsigned generation = 1;
static NSAppearance *lastSystem;

void U103InvalidateDynamicColors(void) { generation++; }

// The effective appearance changed since the last resolution: drop caches.
static void noteSystemAppearance(void) {
    NSAppearance *s = U10SystemAppearance();
    if (s != lastSystem) {
        if (lastSystem) generation++;
        lastSystem = s;
    }
}

BOOL U103ColorIsDynamic(NSColor *c) {
    if (!c) return NO;
    Class k = [c class];
    return k == [U103ProviderColor class] || k == objc_getClass("U10DynamicColor");
}

static BOOL sameAppearance(NSAppearance *x, NSAppearance *y) {
#ifdef U103_MUTANT_SHARED_CACHE
    (void)x;
    (void)y;
    return YES;
#else
    return x == y || (x && y && [[x name] isEqualToString:[y name]]);
#endif
}

NSColor *U103ResolveDynamicColor(NSColor *c, NSAppearance *a) {
    if (!c) return nil;
    if (!a) a = [NSAppearance currentDrawingAppearance];
    if ([c class] != [U103ProviderColor class])
        return U103ColorIsDynamic(c) ? U10ResolvedColor(c, a) : c;

    U103ProviderColor *d = (U103ProviderColor *)c;
    noteSystemAppearance();
    for (int i = 0; i < kSlots; i++) {
        Slot *s = &d->slots[i];
        if (s->resolved && s->generation == generation && sameAppearance(s->appearance, a))
            return s->resolved;
    }
    // Run the provider with `a` as the drawing appearance, so code inside it
    // that asks for the current appearance sees the same one. A raise
    // propagates with the scope restored and nothing cached.
    __block NSColor *r = nil;
    U103ColorProvider p = d->provider;
    [a performAsCurrentDrawingAppearance:^{
        r = p(a);
    }];
    if (!r) U10Unsupported("nscolor_provider_nil");
    // A Mac resolves such chains; this slice does not (and it can loop).
    if (U103ColorIsDynamic(r)) U10Unsupported("nscolor_provider_dynamic");

    // Reuse a stale slot for this appearance, else the next one round-robin.
    Slot *s = NULL;
    for (int i = 0; i < kSlots && !s; i++)
        if (d->slots[i].resolved && sameAppearance(d->slots[i].appearance, a)) s = &d->slots[i];
    if (!s) s = &d->slots[d->next++ % kSlots];
    [r retain];
    if (s->resolved) [s->resolved release];
    s->appearance = a;
    s->generation = generation;
    s->resolved = r;
    return r;
}

@implementation NSColor (U103DynamicProvider)
+ (NSColor *)colorWithName:(NSString *)n dynamicProvider:(U103ColorProvider)provider {
    if (!provider) U10Unsupported("nscolor_provider_nil");
    U103ProviderColor *d = [U103ProviderColor alloc];
    d->name = n;
    d->provider = Block_copy(provider);
    return [d autorelease];
}
@end

@implementation U103ProviderColor
- (void)dealloc {
    for (int i = 0; i < kSlots; i++)
        if (slots[i].resolved) [slots[i].resolved release];
    Block_release(provider);
    [super dealloc];
}
// Not a catalog color; a Mac raises for these on a provider color.
- (NSString *)catalogNameComponent { U10Unsupported("nscolor_name_of_provider"); }
- (NSString *)colorNameComponent { U10Unsupported("nscolor_name_of_provider"); }
// Components need a resolved color, as for U10's roles.
- (CGFloat)redComponent { U10Unsupported("nscolor_components_of_dynamic"); }
- (CGFloat)greenComponent { U10Unsupported("nscolor_components_of_dynamic"); }
- (CGFloat)blueComponent { U10Unsupported("nscolor_components_of_dynamic"); }
- (CGFloat)alphaComponent { return [U103ResolveDynamicColor(self, nil) alphaComponent]; }
- (NSColor *)colorWithAlphaComponent:(CGFloat)alpha {
    U103ColorProvider p = provider;
    return [NSColor colorWithName:name
                  dynamicProvider:^NSColor *(NSAppearance *a) {
                      return [p(a) colorWithAlphaComponent:alpha];
                  }];
}
- (NSColor *)blendedColorWithFraction:(CGFloat)f ofColor:(NSColor *)o {
    return [U103ResolveDynamicColor(self, nil) blendedColorWithFraction:f
                                                                ofColor:U103ResolveDynamicColor(o, nil)];
}
// Setting a dynamic color resolves it for the drawing appearance now.
- (void)set { [self setFill]; }
- (void)setFill { [U103ResolveDynamicColor(self, nil) setFill]; }
- (void)setStroke { [U103ResolveDynamicColor(self, nil) setStroke]; }
@end

// The explicit drawing appearance to restore. Without U10's hook, a current
// appearance equal to the system one is taken as "no override" (nil), so the
// restored scope keeps following system appearance changes.
static NSAppearance *drawingOverride(void) {
    if (U10DrawingAppearanceOverride) return U10DrawingAppearanceOverride();
    NSAppearance *cur = [NSAppearance currentDrawingAppearance];
    return cur == U10SystemAppearance() ? nil : cur;
}

@implementation NSAppearance (U103DrawingScope)
- (void)performAsCurrentDrawingAppearance:(void (^)(void))block {
    NSAppearance *saved = drawingOverride();
#ifdef U103_MUTANT_NO_RESTORE
    saved = nil;
#endif
    [NSAppearance setCurrentAppearance:self];
#ifdef U103_MUTANT_NO_FINALLY
    if (block) block();
    [NSAppearance setCurrentAppearance:saved];
#else
    @try {
        if (block) block();
    } @finally {
        [NSAppearance setCurrentAppearance:saved];
    }
#endif
}
@end
