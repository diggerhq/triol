#include <CoreGraphics/CGColor.h>

CGColorRef CGColorCreateGenericGrayGamma2_2(CGFloat gray, CGFloat alpha)
{
    CGColorSpaceRef profile = CGColorSpaceCreateWithName(kCGColorSpaceGenericGrayGamma2_2);
    if (!profile)
        return 0;

    CGColorRef result = CGColorCreate(profile, (const CGFloat[]){gray, alpha});
    CGColorSpaceRelease(profile);
    return result;
}
