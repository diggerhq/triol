// SPDX-License-Identifier: Apache-2.0
// Test the same policy and dispatch code with instrumented decoder classes.
#import <Foundation/Foundation.h>
#include <assert.h>
#include <stdbool.h>
typedef NSString *CFStringRef;
typedef NSDictionary *CFDictionaryRef;
#define CFSTR(s) @s
#define CFEqual(a,b) [(a) isEqual:(b)]
static NSString *const kCGImageSourceEnableRestrictedDecoding = @"kCGImageSourceEnableRestrictedDecoding";
static NSString *allow;
static bool typeIsAllowed(NSString *type) { return !allow || [type isEqual:allow]; }
static bool thumbnailOptionIsTrue(NSDictionary *d, NSString *key) { return [[d objectForKey:key] boolValue]; }

@interface Provider : NSObject
- (void)rewind;
@end
@implementation Provider
- (void)rewind {}
@end
typedef Provider *O2DataProviderRef;
@interface O2ImageSource : NSObject
+ (BOOL)isPresentInDataProvider:(Provider *)p;
- (id)initWithDataProvider:(Provider *)p options:(NSDictionary *)options;
- (NSString *)type;
@end
typedef O2ImageSource *O2ImageSourceRef;
static Class match;
static int attempts;
@implementation O2ImageSource
+ (BOOL)isPresentInDataProvider:(Provider *)p { ++attempts; return self == match; }
- (id)initWithDataProvider:(Provider *)p options:(NSDictionary *)options { return [super init]; }
- (NSString *)type { return @"com.microsoft.bmp"; }
@end
@interface O2ImageSource_PNG : O2ImageSource @end
@interface O2ImageSource_JPEG : O2ImageSource @end
#define TEST_DISPATCH
#include "dispatch.inc"

@implementation O2ImageSource_PNG
- (NSString *)type { return @"public.png"; }
@end
@implementation O2ImageSource_JPEG
- (NSString *)type { return @"public.jpeg"; }
@end
@implementation O2ImageSource_GIF
- (NSString *)type { return @"com.compuserve.gif"; }
@end

int main(void) {
    @autoreleasepool {
        NSDictionary *opts = @{kCGImageSourceEnableRestrictedDecoding: @YES};
        O2ImageSource *old = [O2ImageSource new];
        Provider *p = [Provider new];
        assert(decodingPolicy(nil) == 0 && !mayDecode(old, opts));
        assert(mayDecode(old, nil));
        enablePolicy(Software);
        assert(decodingPolicy(nil) == Software && mayDecode(old, nil));
        assert(!restrictedSource(p, opts) && attempts == 3);
        enablePolicy(Restricted | Software);
        enablePolicy(Software);
        assert(!mayDecode(old, nil) && !mayDecode(nil, nil));
        for (Class cls in @[[O2ImageSource_PNG class], [O2ImageSource_JPEG class], [O2ImageSource_GIF class]]) {
            match = cls;
            O2ImageSource *src = restrictedSource(p, nil);
            assert([src class] == cls && mayDecode(src, nil));
            allow = @"public.tiff";
            attempts = 0;
            assert(!restrictedSource(p, nil) && attempts == 0 && !mayDecode(src, nil));
            allow = nil;
            assert(mayDecode(src, nil) && !mayDecode(old, nil));
            [src release];
        }
        [p release];
        [old release];
        puts("PASS restricted dispatch, per-call, prior sources, process policy and independent allowlist");
    }
}
