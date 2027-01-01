// Q01 host-only bridge for this single-context, single-threaded test.
#include <CoreGraphics/CoreGraphics.h>
static CGPoint position;
void __wrap_CGContextSetTextPosition(CGContextRef c, CGFloat x, CGFloat y)
{
    (void)c;
    position = CGPointMake(x, y);
}
CGPoint CGContextGetTextPosition(CGContextRef c)
{
    (void)c;
    return position;
}
CGAffineTransform CGContextGetTextMatrix(CGContextRef c)
{
    (void)c;
    return CGAffineTransformIdentity;
}
