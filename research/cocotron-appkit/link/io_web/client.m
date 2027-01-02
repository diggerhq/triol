// SPDX-License-Identifier: Apache-2.0
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#include <unistd.h>
#include <fcntl.h>

extern CFStringRef CGImageSourceGetTypeWithData(CFDataRef, CFStringRef, bool *);
extern OSStatus CGImageSourceSetAllowableTypes(CFArrayRef);
#define CHECK(x) do { if (!(x)) { write(2, #x "\n", sizeof(#x)); return 40 + __LINE__; } } while (0)
#define KEY(k,v) do { extern const CFStringRef k; CHECK(k && CFEqual(k, CFSTR(v))); } while (0)

static int run(void) {
    // A generated two-pixel RGBA PNG, red and green.
    static const UInt8 png[] = {
        0x89, 0x50, 0x4e, 0x47, 0xd, 0xa, 0x1a, 0xa, 0x0, 0x0, 0x0, 0xd,
        0x49, 0x48, 0x44, 0x52, 0x0, 0x0, 0x0, 0x2, 0x0, 0x0, 0x0, 0x1,
        0x8, 0x6, 0x0, 0x0, 0x0, 0xf4, 0x22, 0x7f, 0x8a, 0x0, 0x0, 0x0,
        0xe, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
        0x1f, 0x4, 0x1, 0x10, 0xf8, 0x3, 0xfd, 0x4e, 0x95, 0xc1, 0x6f, 0x0,
        0x0, 0x0, 0x0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    };
    KEY(kCGImagePropertyExifDictionary, "{Exif}");
    KEY(kCGImagePropertyExifPixelXDimension, "PixelXDimension");
    KEY(kCGImagePropertyExifPixelYDimension, "PixelYDimension");
    KEY(kCGImagePropertyGIFDictionary, "{GIF}");
    KEY(kCGImagePropertyOrientation, "Orientation");
    KEY(kCGImagePropertyPNGDictionary, "{PNG}");
    KEY(kCGImagePropertyPixelHeight, "PixelHeight");
    KEY(kCGImagePropertyPixelWidth, "PixelWidth");
    KEY(kCGImagePropertyTIFFDictionary, "{TIFF}");
    KEY(kCGImagePropertyTIFFResolutionUnit, "ResolutionUnit");
    KEY(kCGImagePropertyWebPDictionary, "{WebP}");
    KEY(kCGImageSourceCreateThumbnailFromImageAlways, "kCGImageSourceCreateThumbnailFromImageAlways");
    KEY(kCGImageSourceShouldCache, "kCGImageSourceShouldCache");
    KEY(kCGImageSourceShouldCacheImmediately, "kCGImageSourceShouldCacheImmediately");
    KEY(kCGImageSourceShouldPreferRGB32, "kCGImageSourceShouldPreferRGB32");
    KEY(kCGImageSourceSkipMetadata, "kCGImageSourceSkipMetadata");
    KEY(kCGImageSourceSubsampleFactor, "kCGImageSourceSubsampleFactor");
    KEY(kCGImageSourceThumbnailMaxPixelSize, "kCGImageSourceThumbnailMaxPixelSize");
    KEY(kCGImageSourceTypeIdentifierHint, "kCGImageSourceTypeIdentifierHint");
    KEY(kCGImageSourceUseHardwareAcceleration, "kCGImageSourceUseHardwareAcceleration");
    CFStringRef type = CFSTR("public.png");
    CFArrayRef sources = CGImageSourceCopyTypeIdentifiers();
    CFArrayRef dests = CGImageDestinationCopyTypeIdentifiers();
    CHECK(sources && dests);
    CHECK([(NSArray *)sources containsObject:(id)type]);
    CHECK([(NSArray *)dests containsObject:(id)type]);
    CHECK(![(NSArray *)sources containsObject:@"public.heic"]);
    CHECK(![(NSArray *)sources containsObject:@"public.avif"]);
    CFRelease(sources);
    CFRelease(dests);
    CFDataRef data = CFDataCreate(NULL, png, sizeof(png));
    CFDataRef bad = CFDataCreate(NULL, (const UInt8 *)"not an image", 12);
    CHECK(!CGImageSourceGetTypeWithData(bad, type, NULL));
    CHECK(CFEqual(CGImageSourceGetTypeWithData(data, NULL, NULL), type));
    CHECK(CGImageSourceSetAllowableTypes((CFArrayRef)@[@"public.jpeg"]) == 0);
    CHECK(!CGImageSourceCreateWithData(data, NULL));
    CHECK(CGImageSourceSetAllowableTypes(NULL) == 0);
    CGImageSourceRef src = CGImageSourceCreateIncremental(NULL);
    CHECK(src && CGImageSourceGetStatus(src) == kCGImageStatusReadingHeader);
    CGImageSourceUpdateData(src, data, false);
    CHECK(CGImageSourceGetStatus(src) == kCGImageStatusIncomplete);
    CGImageSourceUpdateData(src, data, true);
    CGImageSourceUpdateData(src, bad, true);
    CHECK(CGImageSourceGetStatus(src) == kCGImageStatusComplete);
    CHECK(CGImageSourceGetStatusAtIndex(src, 1) == kCGImageStatusInvalidData);
    CHECK(CGImageSourceGetStatusAtIndex(src, 0) == kCGImageStatusComplete);
    CHECK(CGImageSourceGetPrimaryImageIndex(src) == 0 && CGImageSourceGetCount(src) == 1);
    CHECK(CFEqual(CGImageSourceGetType(src), type));
    CFDictionaryRef info = CGImageSourceCopyProperties(src, NULL);
    CHECK(info);
    CHECK([[(NSDictionary *)info objectForKey:(id)kCGImagePropertyPixelWidth] intValue] == 2);
    CHECK([[(NSDictionary *)info objectForKey:(id)kCGImagePropertyPixelHeight] intValue] == 1);
    CFRelease(info);
    CHECK(!CGImageSourceCreateThumbnailAtIndex(src, 0, NULL));
    NSDictionary *opts = @{(id)kCGImageSourceCreateThumbnailFromImageAlways:@YES,
                           (id)kCGImageSourceThumbnailMaxPixelSize:@1};
    CGImageRef thumb = CGImageSourceCreateThumbnailAtIndex(src, 0, (CFDictionaryRef)opts);
    CHECK(thumb && CGImageGetWidth(thumb) == 1 && CGImageGetHeight(thumb) == 1);
    CGImageRelease(thumb);
    CFRelease(src);
    src = CGImageSourceCreateWithData(data, NULL);
    CHECK(src && CGImageSourceGetCount(src) == 1);
    CFMutableDataRef output = CFDataCreateMutable(NULL, 0);
    CGDataConsumerRef consumer = CGDataConsumerCreateWithCFData(output);
    CHECK(consumer);
    CGImageDestinationRef dst = CGImageDestinationCreateWithDataConsumer(consumer, type, 1, NULL);
    CHECK(dst);
    CGImageDestinationAddImageFromSource(dst, src, 0, NULL);
    CHECK(CGImageDestinationFinalize(dst));
    CFRelease(dst);
    CGDataConsumerRelease(consumer);
    CGImageSourceRef decoded = CGImageSourceCreateWithData(output, NULL);
    CHECK(decoded && CFEqual(CGImageSourceGetType(decoded), type));
    CGImageRef image = CGImageSourceCreateImageAtIndex(decoded, 0, NULL);
    CHECK(image && CGImageGetWidth(image) == 2 && CGImageGetHeight(image) == 1);
    CGImageRef original = CGImageSourceCreateImageAtIndex(src, 0, NULL);
    CHECK(original);
    CFDataRef before = CGDataProviderCopyData(CGImageGetDataProvider(original));
    CFDataRef after = CGDataProviderCopyData(CGImageGetDataProvider(image));
    CHECK(before && after && CFDataGetLength(before) >= 8);
    CHECK(CFEqual(before, after));
    CHECK(memcmp(CFDataGetBytePtr(after), CFDataGetBytePtr(after) + 4, 4) != 0);
    CFRelease(before);
    CFRelease(after);
    CGImageRelease(original);
    CGImageRelease(image);
    CFRelease(decoded);
    CFRelease(output);
    CFRelease(src);
    CFRelease(data);
    CFRelease(bad);
    const char *path = "/tmp/io-check.png";
    NSURL *url = [NSURL fileURLWithPath:@"/tmp/io-check.png"];
    CHECK(!CGImageSourceCreateWithURL((CFURLRef)url, NULL));
    int fd = open(path, O_CREAT | O_EXCL | O_RDWR, 0600);
    CHECK(fd >= 0);
    CHECK(write(fd, png, sizeof(png)) == sizeof(png));
    CHECK(close(fd) == 0);
    CGImageSourceRef file = CGImageSourceCreateWithURL((CFURLRef)url, NULL);
    CHECK(file && CFEqual(CGImageSourceGetType(file), type));
    CFRelease(file);
    CHECK(unlink(path) == 0);
    CHECK(!CGImageSourceCreateWithURL((CFURLRef)url, NULL));
    write(2, "images passed\n", 14);
    return 37;
}

int main(void) {
    @autoreleasepool { return run(); }
}
