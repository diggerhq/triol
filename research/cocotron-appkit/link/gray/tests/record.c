#include <CoreGraphics/CGColor.h>

const char *const kCGColorSpaceGenericGrayGamma2_2 = "GenericGrayGamma2_2";
static struct Space { int refs; } space;
static struct Color { CGColorSpaceRef profile; double gray, alpha; } color;
static int fail_space, fail_color, opens, creates, releases, invalid;

CGColorSpaceRef CGColorSpaceCreateWithName(const char *name)
{
    ++opens;
    if (name != kCGColorSpaceGenericGrayGamma2_2 || space.refs)
        invalid = 1;
    if (fail_space)
        return 0;
    ++space.refs;
    return &space;
}

CGColorRef CGColorCreate(CGColorSpaceRef profile, const CGFloat *components)
{
    ++creates;
    if (profile != &space || space.refs != 1 || !components) {
        invalid = 1;
        return 0;
    }
    if (fail_color)
        return 0;
    ++space.refs;
    color = (struct Color){profile, components[0], components[1]};
    return &color;
}

void CGColorSpaceRelease(CGColorSpaceRef profile)
{
    ++releases;
    if (profile != &space || --space.refs < 0)
        invalid = 1;
}

static int vector(double gray, double alpha)
{
    CGColorRef result = CGColorCreateGenericGrayGamma2_2(gray, alpha);
    if (result != &color || result->profile != &space || space.refs != 1 ||
        result->gray != gray || result->alpha != alpha || invalid)
        return 0;
    // Model destruction of the returned color by its owner.
    CGColorSpaceRelease(result->profile);
    return space.refs == 0;
}

int main(void)
{
    if (!vector(0.95, 1.0) || !vector(0.0, 0.45))
        return 1;
    fail_color = 1;
    if (CGColorCreateGenericGrayGamma2_2(0.95, 1.0) || space.refs || releases != 5)
        return 2;
    fail_space = 1;
    if (CGColorCreateGenericGrayGamma2_2(0.0, 0.45) || creates != 3 ||
        opens != 4 || releases != 5 || space.refs || invalid)
        return 3;
    return 0;
}
