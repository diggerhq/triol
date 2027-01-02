// SPDX-License-Identifier: Apache-2.0
#include "policy.h"
#ifndef TEST_DISPATCH
#import <Onyx2D/O2ImageSource_PNG.h>
#import <Onyx2D/O2ImageSource_JPEG.h>
#endif
@interface O2ImageSource_GIF : O2ImageSource
@end

static bool thumbnailOptionIsTrue(CFDictionaryRef, CFStringRef);

static unsigned decodingPolicy(CFDictionaryRef options)
{
    return effectivePolicy(thumbnailOptionIsTrue(options, kCGImageSourceEnableRestrictedDecoding));
}

// Restrict before sniffing, including updates to incremental sources.
// Keep the process type filter independent of the permanent decoder restriction.
#define CODECS(X) \
    X(PNG, "public.png") \
    X(JPEG, "public.jpeg") \
    X(GIF, "com.compuserve.gif")

static O2ImageSourceRef restrictedSource(O2DataProviderRef provider, CFDictionaryRef options)
{
#define TRY_CODEC(name, uti) \
    if (typeIsAllowed(CFSTR(uti))) { \
        [provider rewind]; \
        if ([O2ImageSource_##name isPresentInDataProvider:provider]) { \
            [provider rewind]; \
            return [[O2ImageSource_##name alloc] initWithDataProvider:provider options:(NSDictionary *)options]; \
        } \
    }
    CODECS(TRY_CODEC)
#undef TRY_CODEC
    return nil;
}

static bool mayDecode(O2ImageSource *source, CFDictionaryRef options)
{
    if (!(decodingPolicy(options) & Restricted))
        return true;
    CFStringRef type = [source type];
    if (!type || !typeIsAllowed(type))
        return false;
#define MATCH(name, uti) if (CFEqual(type, CFSTR(uti))) return true;
    CODECS(MATCH)
#undef MATCH
    return false;
}
#undef CODECS
