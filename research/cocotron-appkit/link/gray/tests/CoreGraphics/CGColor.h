// Test-only declarations for the recording provider. Production uses Cocotron.
typedef double CGFloat;
typedef struct Space *CGColorSpaceRef;
typedef struct Color *CGColorRef;
extern const char *const kCGColorSpaceGenericGrayGamma2_2;
CGColorSpaceRef CGColorSpaceCreateWithName(const char *);
void CGColorSpaceRelease(CGColorSpaceRef);
CGColorRef CGColorCreate(CGColorSpaceRef, const CGFloat *);
CGColorRef CGColorCreateGenericGrayGamma2_2(CGFloat, CGFloat);
