// SPDX-License-Identifier: Apache-2.0
#import <Foundation/Foundation.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <ImageIO/ImageIO.h>

extern OSStatus CGImageSourceDisableHardwareDecoding(void);
extern OSStatus CGImageSourceEnableRestrictedDecoding(void);
extern OSStatus CGImageSourceSetAllowableTypes(CFArrayRef);
extern NSString *const kCAContextCIFilterBehavior;

#define CHECK(x) do { if (!(x)) return 100 + __LINE__; } while (0)

int main(void) {
    @autoreleasepool {
        CHECK([kCAContextCIFilterBehavior isEqualToString:@"CIFilterBehavior"]);
        CHECK([UTTypeImage.identifier isEqualToString:@"public.image"]);
        CHECK([UTTypeMovie.identifier isEqualToString:@"public.movie"]);
        CHECK([UTTypeImage conformsToType:UTTypeImage]);
        CHECK([UTTypeMovie conformsToType:UTTypeMovie]);
        CHECK(![UTTypeMovie conformsToType:UTTypeImage]);
#ifdef REGISTRY
        UTType *pngType = [UTType typeWithMIMEType:@"image/png" conformingToType:UTTypeImage];
        CHECK([pngType.identifier isEqualToString:@"public.png"]);
        CHECK([pngType conformsToType:UTTypeImage]);
        CHECK(![pngType conformsToType:UTTypeMovie]);
        UTType *movie = [UTType typeWithFilenameExtension:@"mp4"];
        CHECK([movie conformsToType:UTTypeMovie] && ![movie conformsToType:UTTypeImage]);
#endif
        CHECK(CFEqual(kCGImageSourceCreateThumbnailFromImageIfAbsent, CFSTR("kCGImageSourceCreateThumbnailFromImageIfAbsent")));
        CHECK(CFEqual(kCGImageSourceCreateThumbnailWithTransform, CFSTR("kCGImageSourceCreateThumbnailWithTransform")));
        // Little-endian TIFF, one uncompressed red/green row, EXIF orientation 6.
        static const unsigned char tiff[158] = {
            'I','I',42,0,8,0,0,0,11,0,
            [10]=0,1,4,0,1,0,0,0,2, [22]=1,1,4,0,1,0,0,0,1,
            [34]=2,1,3,0,3,0,0,0,146, [46]=3,1,3,0,1,0,0,0,1,
            [58]=6,1,3,0,1,0,0,0,2, [70]=17,1,4,0,1,0,0,0,152,
            [82]=18,1,3,0,1,0,0,0,6, [94]=21,1,3,0,1,0,0,0,3,
            [106]=22,1,4,0,1,0,0,0,1, [118]=23,1,4,0,1,0,0,0,6,
            [130]=28,1,3,0,1,0,0,0,1, [146]=8,0,8,0,8,0,255,0,0,0,255,0
        };
        CFDataRef raw = CFDataCreate(NULL, tiff, sizeof tiff);
        CGImageSourceRef rotated = CGImageSourceCreateWithData(raw, NULL);
        CHECK(rotated);
        for (int transform = 0; transform <= 1; ++transform) {
            NSDictionary *keys = @{(id)kCGImageSourceCreateThumbnailFromImageIfAbsent:@YES,
                                   (id)kCGImageSourceCreateThumbnailWithTransform:@(transform)};
            CGImageRef thumb = CGImageSourceCreateThumbnailAtIndex(rotated, 0, (CFDictionaryRef)keys);
            CHECK(thumb && CGImageGetWidth(thumb) == 2 - transform && CGImageGetHeight(thumb) == 1 + transform);
            CGImageRelease(thumb);
        }
        CFRelease(rotated);
        CFRelease(raw);
        static const unsigned char bmp[58] = {
            'B','M',58,[10]=54,[14]=40,[18]=1,[22]=1,[26]=1,[28]=24,[34]=4,[56]=255
        };
        static const unsigned char png[] = {
            137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,0,2,0,0,0,1,
            8,6,0,0,0,244,34,127,138,0,0,0,14,73,68,65,84,120,156,99,248,207,
            192,240,31,4,1,16,248,3,253,78,149,193,111,0,0,0,0,73,69,78,68,174,66,96,130
        };
        CFDataRef b = CFDataCreate(NULL, bmp, sizeof bmp);
        CFDataRef p = CFDataCreate(NULL, png, sizeof png);
        NSDictionary *opts = @{(id)kCGImageSourceCreateThumbnailFromImageIfAbsent:@YES,
                               (id)kCGImageSourceCreateThumbnailWithTransform:@YES,
                               (id)kCGImageSourceThumbnailMaxPixelSize:@1,
                               @"kCGImageSourceEnableRestrictedDecoding":@YES};
        CFDictionaryRef restricted = (CFDictionaryRef)opts;
        CHECK(!CGImageSourceDisableHardwareDecoding());
        CHECK(!CGImageSourceDisableHardwareDecoding());
        CHECK(!CGImageSourceCreateWithData(b, restricted));
        CGImageSourceRef old = CGImageSourceCreateWithData(b, NULL);
        CHECK(old);
        CGImageRef image = CGImageSourceCreateImageAtIndex(old, 0, NULL);
        CHECK(image && CGImageGetWidth(image) == 1);
        CGImageRelease(image);
        CHECK(!CGImageSourceCreateThumbnailAtIndex(old, 0, restricted));
        CGImageSourceRef incremental = CGImageSourceCreateIncremental(NULL);
        CHECK(incremental);
        CHECK(!CGImageSourceSetAllowableTypes((CFArrayRef)@[@"public.jpeg"]));
        CHECK(!CGImageSourceEnableRestrictedDecoding());
        CHECK(!CGImageSourceEnableRestrictedDecoding());
        CHECK(!CGImageSourceCreateWithData(p, NULL));
        CHECK(!CGImageSourceSetAllowableTypes(NULL));
        CHECK(!CGImageSourceDisableHardwareDecoding());
        CHECK(!CGImageSourceCreateImageAtIndex(old, 0, NULL));
        CHECK(!CGImageSourceCreateWithData(b, NULL));
        CFMutableDataRef encoded = CFDataCreateMutable(NULL, 0);
        CGImageDestinationRef dst = CGImageDestinationCreateWithData(encoded, CFSTR("public.png"), 1, NULL);
        CHECK(dst);
        CGImageDestinationAddImageFromSource(dst, old, 0, NULL);
        CHECK(!CGImageDestinationFinalize(dst) && !CFDataGetLength(encoded));
        CFRelease(dst);
        CFRelease(encoded);
        CGImageSourceUpdateData(incremental, b, true);
        CHECK(!CGImageSourceGetCount(incremental));
        CGImageSourceRef src = CGImageSourceCreateWithData(p, NULL);
        CHECK(src && !CGImageSourceCreateThumbnailAtIndex(src, 0, NULL));
        image = CGImageSourceCreateThumbnailAtIndex(src, 0, restricted);
        CHECK(image && CGImageGetWidth(image) == 1 && CGImageGetHeight(image) == 1);
        CGImageRelease(image);
        CFRelease(src);
        CFRelease(incremental);
        CFRelease(old);
        CFRelease(p);
        CFRelease(b);
    }
    return 37;
}
