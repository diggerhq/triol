// U10-3 unit tests. Each check prints "ok NAME" or "FAIL NAME: detail";
// the process exits 1 if any check failed. An argument selects a trap case
// instead (expected to exit 77 with a T0 UNSUPPORTED line).
#import "DynamicColor.h"
#include <stdio.h>
#include <string.h>

#ifdef U103_TEST_OVERRIDE_HOOK
// Stand-in for the U10 hook proposed in the report: wrap U10's
// +setCurrentAppearance: (test-only runtime patch) to track the explicit
// drawing appearance, which U10 keeps private at be094f3.
typedef void *Method;
typedef void (*SetIMP)(id, SEL, NSAppearance *);
extern Method class_getClassMethod(Class, SEL);
extern SetIMP method_setImplementation(Method, SetIMP);
static NSAppearance *explicitDrawing;
static SetIMP originalSet;
static void trackingSet(id self, SEL cmd, NSAppearance *a) {
    explicitDrawing = a;
    originalSet(self, cmd, a);
}
NSAppearance *U10DrawingAppearanceOverride(void) { return explicitDrawing; }
static void installHook(void) {
    Method m = class_getClassMethod([NSAppearance class], @selector(setCurrentAppearance:));
    originalSet = method_setImplementation(m, trackingSet);
}
static void setExplicit(NSAppearance *a) { [NSAppearance setCurrentAppearance:a]; }
#endif

static int failures;
static void check(const char *name, BOOL ok, const char *detail) {
    if (ok) printf("ok %s\n", name);
    else {
        printf("FAIL %s: %s\n", name, detail);
        failures++;
    }
}

static NSAppearance *aqua, *dark;
static int aquaCalls, darkCalls;

// Distinct, easy-to-read test values: red 0.25 in Aqua, 0.75 in DarkAqua.
static NSColor *makeCounted(void) {
    return [NSColor colorWithName:@"testColor"
                  dynamicProvider:^NSColor *(NSAppearance *a) {
                      BOOL isDark = U10AppearanceIsDark(a);
                      if (isDark) darkCalls++;
                      else aquaCalls++;
                      return [NSColor colorWithSRGBRed:isDark ? 0.75 : 0.25 green:0 blue:0 alpha:1];
                  }];
}
static CGFloat red(NSColor *c) { return [U103ResolveDynamicColor(c, nil) redComponent]; }
static BOOL currentIs(NSAppearance *a) { return [NSAppearance currentDrawingAppearance] == a; }

@interface Boom : NSObject
@end
@implementation Boom
@end

static void testResolve(void) {
    NSColor *c = makeCounted();
    check("DYNAMIC", U103ColorIsDynamic(c) && U103ColorIsDynamic([NSColor labelColor]) &&
                         !U103ColorIsDynamic([NSColor colorWithWhite:0.5 alpha:1]),
          "dynamic classification");
    check("RESOLVE_AQUA", [U103ResolveDynamicColor(c, aqua) redComponent] == 0.25, "aqua value");
    check("RESOLVE_DARK", [U103ResolveDynamicColor(c, dark) redComponent] == 0.75, "dark value");
    NSColor *s = [NSColor colorWithWhite:0.5 alpha:1];
    check("STATIC_PASSTHROUGH", U103ResolveDynamicColor(s, dark) == s, "static color changed");
    CGFloat lr = [U103ResolveDynamicColor([NSColor labelColor], dark) redComponent];
    CGFloat v[4];
    U10ResolveColor([NSColor labelColor], dark, v);
    check("U10_ROLE", lr == v[0], "U10 role not resolved through U10");
}

static void testNested(void) {
    NSColor *c = makeCounted();
    __block int steps = 0;
    __block BOOL ok = YES;
    check("SYSTEM_DEFAULT", currentIs(aqua) && red(c) == 0.25, "default is not the system appearance");
    [dark performAsCurrentDrawingAppearance:^{
        ok = ok && currentIs(dark) && red(c) == 0.75;
        steps++;
        [aqua performAsCurrentDrawingAppearance:^{
            ok = ok && currentIs(aqua) && red(c) == 0.25;
            steps++;
            [dark performAsCurrentDrawingAppearance:^{
                ok = ok && currentIs(dark) && red(c) == 0.75;
                steps++;
            }];
            ok = ok && currentIs(aqua) && red(c) == 0.25;
        }];
        check("SCOPE_RESTORE", currentIs(dark) && red(c) == 0.75,
              "outer DarkAqua not restored after a nested Aqua scope");
    }];
    check("NESTED_SCOPE", ok && steps == 3, "wrong value inside nested scopes");
    check("SCOPE_RESTORE_OUTERMOST", currentIs(aqua) && red(c) == 0.25,
          "system appearance not restored after the outermost scope");
    // After the scope the drawing appearance follows the system again.
    U10SetSystemAppearance(dark);
    check("SCOPE_FOLLOWS_SYSTEM", currentIs(dark), "scope exit pinned the system appearance");
    U10SetSystemAppearance(aqua);
}

static void testRaise(void) {
    NSColor *c = makeCounted();
    __block BOOL inner = NO, caught = NO;
    [dark performAsCurrentDrawingAppearance:^{
        @try {
            [aqua performAsCurrentDrawingAppearance:^{
                inner = currentIs(aqua);
                @throw [Boom alloc];
            }];
        } @catch (id e) {
            caught = YES;
        }
        check("SCOPE_RESTORE_ON_RAISE", inner && caught && currentIs(dark) && red(c) == 0.75,
              "outer DarkAqua not restored after the block raised");
    }];

    // A provider that raises once: scope restored, nothing cached.
    __block int calls = 0;
    NSColor *flaky = [NSColor colorWithName:@"flaky"
                            dynamicProvider:^NSColor *(NSAppearance *a) {
                                (void)a;
                                if (calls++ == 0) @throw [Boom alloc];
                                return [NSColor colorWithWhite:0.5 alpha:1];
                            }];
    BOOL raised = NO;
    @try {
        U103ResolveDynamicColor(flaky, dark);
    } @catch (id e) {
        raised = YES;
    }
    BOOL restored = currentIs(aqua);
    CGFloat r = [U103ResolveDynamicColor(flaky, dark) redComponent];
    check("PROVIDER_RAISE", raised && restored && r == 0.5 && calls == 2,
          "raising provider left the scope changed or poisoned the cache");
}

static void testCache(void) {
    NSColor *c = makeCounted();
    aquaCalls = darkCalls = 0;
    BOOL values = YES;
    for (int i = 0; i < 3; i++) {
        values = values && [U103ResolveDynamicColor(c, aqua) redComponent] == 0.25;
        values = values && [U103ResolveDynamicColor(c, dark) redComponent] == 0.75;
        [dark performAsCurrentDrawingAppearance:^{ (void)red(c); }];
        (void)red(c);
    }
    check("CACHE_PER_APPEARANCE", values && darkCalls == 1,
          "a value cached for one appearance was used for another");
    check("CACHE_ONCE", aquaCalls == 1 && darkCalls == 1, "provider ran more than once per appearance");

    U103InvalidateDynamicColors();
    (void)red(c);
    (void)red(c);
    [dark performAsCurrentDrawingAppearance:^{ (void)red(c); }];
    check("INVALIDATE_EXPLICIT", aquaCalls == 2 && darkCalls == 2, "invalidation did not rerun provider");

    U10SetSystemAppearance(dark); // effective appearance changes
    (void)red(c);
    (void)red(c);
    U10SetSystemAppearance(aqua);
    (void)red(c);
    check("INVALIDATE_ON_APPEARANCE_CHANGE", darkCalls == 3 && aquaCalls == 3,
          "cache survived an effective appearance change");
}

static void testProvider(void) {
    __block BOOL argOk = YES;
    __block int n = 0;
    NSColor *c = [NSColor colorWithName:@"probe"
                        dynamicProvider:^NSColor *(NSAppearance *a) {
                            argOk = argOk && currentIs(a);
                            n++;
                            return [NSColor colorWithWhite:0 alpha:1];
                        }];
    (void)U103ResolveDynamicColor(c, dark); // explicit appearance, outside any scope
    [dark performAsCurrentDrawingAppearance:^{
        (void)U103ResolveDynamicColor(c, aqua);
    }];
    check("PROVIDER_SEES_APPEARANCE", argOk && n == 2 && currentIs(aqua),
          "provider ran with a different current drawing appearance");

    NSColor *half = [makeCounted() colorWithAlphaComponent:0.5];
    NSColor *h = U103ResolveDynamicColor(half, dark);
    check("ALPHA", U103ColorIsDynamic(half) && [h redComponent] == 0.75 && [h alphaComponent] == 0.5 &&
                       [U103ResolveDynamicColor(half, aqua) redComponent] == 0.25,
          "colorWithAlphaComponent: lost the dynamic value");
    __block CGFloat alpha = 0;
    [dark performAsCurrentDrawingAppearance:^{ alpha = [half alphaComponent]; }];
    check("ALPHA_COMPONENT", alpha == 0.5, "alphaComponent did not resolve");

    NSColor *b = [makeCounted() blendedColorWithFraction:0.5 ofColor:[NSColor colorWithWhite:1 alpha:1]];
    check("BLEND", [b redComponent] == 0.625, "blend did not resolve the provider color");
}

#ifdef U103_TEST_OVERRIDE_HOOK
static void testOverride(void) {
    setExplicit(aqua); // explicit Aqua, same as the system appearance
    [dark performAsCurrentDrawingAppearance:^{}];
    U10SetSystemAppearance(dark);
    check("OVERRIDE_RESTORE", currentIs(aqua), "explicit Aqua override lost after a scope");
    U10SetSystemAppearance(aqua);
    setExplicit(nil);
}
#endif

#ifdef U103_WITH_U10
// Real U10: -set draws the value for the drawing appearance of the moment.
static void testFill(void) {
    NSColor *c = makeCounted();
    NSBitmapImageRep *bmp = [[NSBitmapImageRep alloc] initWithPixelsWide:2 pixelsHigh:1];
    U10SetDrawingTarget(bmp, 1);
    [dark performAsCurrentDrawingAppearance:^{
        [c set];
        NSRectFill(NSMakeRect(0, 0, 1, 1));
    }];
    [c setFill];
    NSRectFill(NSMakeRect(1, 0, 1, 1));
    unsigned char *p = [bmp bitmapData];
    check("FILL", p[0] == 191 && p[4] == 64, "fill did not use the drawing appearance");
    U10SetDrawingTarget(nil, 1);
}
#else
extern NSColor *U103StubCurrentFill(void);
static void testFill(void) {
    NSColor *c = makeCounted();
    [dark performAsCurrentDrawingAppearance:^{ [c set]; }];
    BOOL d = [U103StubCurrentFill() redComponent] == 0.75;
    [c setFill];
    check("FILL", d && [U103StubCurrentFill() redComponent] == 0.25,
          "fill did not use the drawing appearance");
}
#endif

static int trapCase(const char *what) {
    NSColor *c = nil;
    if (strcmp(what, "nested_role") == 0)
        c = [NSColor colorWithName:@"n" dynamicProvider:^NSColor *(NSAppearance *a) {
            (void)a;
            return [NSColor labelColor];
        }];
    else if (strcmp(what, "nested_provider") == 0)
        c = [NSColor colorWithName:@"n" dynamicProvider:^NSColor *(NSAppearance *a) {
            (void)a;
            return makeCounted();
        }];
    else if (strcmp(what, "nil_result") == 0)
        c = [NSColor colorWithName:@"n" dynamicProvider:^NSColor *(NSAppearance *a) {
            (void)a;
            return (NSColor *)nil;
        }];
    else if (strcmp(what, "components") == 0)
        printf("%f\n", [makeCounted() redComponent]);
    else if (strcmp(what, "name") == 0)
        (void)[makeCounted() colorNameComponent];
    else {
        fprintf(stderr, "unknown trap case %s\n", what);
        return 2;
    }
    U103ResolveDynamicColor(c, dark);
    fprintf(stderr, "no trap for %s\n", what);
    return 1;
}

int main(int argc, char **argv) {
    aqua = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
    dark = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    U10SetSystemAppearance(aqua);
#ifdef U103_TEST_OVERRIDE_HOOK
    installHook();
#endif
    if (argc > 1) return trapCase(argv[1]);
    testResolve();
    testNested();
    testRaise();
    testCache();
    testProvider();
    testFill();
#ifdef U103_TEST_OVERRIDE_HOOK
    testOverride();
#endif
    printf(failures ? "units: %d failed\n" : "units: all passed\n", failures);
    return failures ? 1 : 0;
}
