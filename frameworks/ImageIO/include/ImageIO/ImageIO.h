/* Tirol ImageIO (ticket Q04): CGImageSource / CGImageDestination.
 * Original declarations written from the public ImageIO interface (function names,
 * argument order, status values and property-key strings as publicly documented).
 * Not derived from Apple SDK headers. */
#ifndef TIROL_IMAGEIO_H
#define TIROL_IMAGEIO_H
#include <CoreFoundation/CoreFoundation.h>
#include <CoreGraphics/CoreGraphics.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct CGImageSource *CGImageSourceRef;
typedef struct CGImageDestination *CGImageDestinationRef;
typedef struct CGImageMetadata *CGImageMetadataRef;

typedef enum {
  kCGImageStatusUnexpectedEOF = -5,
  kCGImageStatusInvalidData = -4,
  kCGImageStatusUnknownType = -3,
  kCGImageStatusReadingHeader = -2,
  kCGImageStatusIncomplete = -1,
  kCGImageStatusComplete = 0
} CGImageSourceStatus;

typedef enum {
  kCGImagePropertyOrientationUp = 1, kCGImagePropertyOrientationUpMirrored,
  kCGImagePropertyOrientationDown, kCGImagePropertyOrientationDownMirrored,
  kCGImagePropertyOrientationLeftMirrored, kCGImagePropertyOrientationRight,
  kCGImagePropertyOrientationRightMirrored, kCGImagePropertyOrientationLeft
} CGImagePropertyOrientation;

/* ---- CGImageSource */
CFTypeID CGImageSourceGetTypeID(void);
CFArrayRef CGImageSourceCopyTypeIdentifiers(void);
CGImageSourceRef CGImageSourceCreateWithData(CFDataRef data, CFDictionaryRef options);
CGImageSourceRef CGImageSourceCreateWithURL(CFURLRef url, CFDictionaryRef options);
CGImageSourceRef CGImageSourceCreateWithDataProvider(CGDataProviderRef provider, CFDictionaryRef options);
CGImageSourceRef CGImageSourceCreateIncremental(CFDictionaryRef options);
void CGImageSourceUpdateData(CGImageSourceRef isrc, CFDataRef data, bool final);
void CGImageSourceUpdateDataProvider(CGImageSourceRef isrc, CGDataProviderRef provider, bool final);
CFStringRef CGImageSourceGetType(CGImageSourceRef isrc);
size_t CGImageSourceGetCount(CGImageSourceRef isrc);
size_t CGImageSourceGetPrimaryImageIndex(CGImageSourceRef isrc);
CGImageSourceStatus CGImageSourceGetStatus(CGImageSourceRef isrc);
CGImageSourceStatus CGImageSourceGetStatusAtIndex(CGImageSourceRef isrc, size_t index);
CFDictionaryRef CGImageSourceCopyProperties(CGImageSourceRef isrc, CFDictionaryRef options);
CFDictionaryRef CGImageSourceCopyPropertiesAtIndex(CGImageSourceRef isrc, size_t index, CFDictionaryRef options);
CGImageRef CGImageSourceCreateImageAtIndex(CGImageSourceRef isrc, size_t index, CFDictionaryRef options);
CGImageRef CGImageSourceCreateThumbnailAtIndex(CGImageSourceRef isrc, size_t index, CFDictionaryRef options);
void CGImageSourceRemoveCacheAtIndex(CGImageSourceRef isrc, size_t index);
CGImageMetadataRef CGImageSourceCopyMetadataAtIndex(CGImageSourceRef isrc, size_t index, CFDictionaryRef options);
CFDictionaryRef CGImageSourceCopyAuxiliaryDataInfoAtIndex(CGImageSourceRef isrc, size_t index, CFStringRef type);

/* ---- CGImageDestination */
CFTypeID CGImageDestinationGetTypeID(void);
CFArrayRef CGImageDestinationCopyTypeIdentifiers(void);
CGImageDestinationRef CGImageDestinationCreateWithData(CFMutableDataRef data, CFStringRef type, size_t count, CFDictionaryRef options);
CGImageDestinationRef CGImageDestinationCreateWithURL(CFURLRef url, CFStringRef type, size_t count, CFDictionaryRef options);
void CGImageDestinationSetProperties(CGImageDestinationRef idst, CFDictionaryRef properties);
void CGImageDestinationAddImage(CGImageDestinationRef idst, CGImageRef image, CFDictionaryRef properties);
void CGImageDestinationAddImageFromSource(CGImageDestinationRef idst, CGImageSourceRef isrc, size_t index, CFDictionaryRef properties);
bool CGImageDestinationFinalize(CGImageDestinationRef idst);

/* ---- Option and property keys (values are the public key strings) */
#define TIROL_IIO_KEYS(X) \
  X(kCGImageSourceTypeIdentifierHint, "kCGImageSourceTypeIdentifierHint") \
  X(kCGImageSourceShouldCache, "kCGImageSourceShouldCache") \
  X(kCGImageSourceShouldAllowFloat, "kCGImageSourceShouldAllowFloat") \
  X(kCGImageSourceCreateThumbnailFromImageIfAbsent, "kCGImageSourceCreateThumbnailFromImageIfAbsent") \
  X(kCGImageSourceCreateThumbnailFromImageAlways, "kCGImageSourceCreateThumbnailFromImageAlways") \
  X(kCGImageSourceThumbnailMaxPixelSize, "kCGImageSourceThumbnailMaxPixelSize") \
  X(kCGImageSourceCreateThumbnailWithTransform, "kCGImageSourceCreateThumbnailWithTransform") \
  X(kCGImageDestinationLossyCompressionQuality, "kCGImageDestinationLossyCompressionQuality") \
  X(kCGImagePropertyFileSize, "FileSize") \
  X(kCGImagePropertyPixelWidth, "PixelWidth") \
  X(kCGImagePropertyPixelHeight, "PixelHeight") \
  X(kCGImagePropertyDPIWidth, "DPIWidth") \
  X(kCGImagePropertyDPIHeight, "DPIHeight") \
  X(kCGImagePropertyDepth, "Depth") \
  X(kCGImagePropertyOrientation, "Orientation") \
  X(kCGImagePropertyIsFloat, "IsFloat") \
  X(kCGImagePropertyIsIndexed, "IsIndexed") \
  X(kCGImagePropertyHasAlpha, "HasAlpha") \
  X(kCGImagePropertyColorModel, "ColorModel") \
  X(kCGImagePropertyProfileName, "ProfileName") \
  X(kCGImagePropertyColorModelRGB, "RGB") \
  X(kCGImagePropertyColorModelGray, "Gray") \
  X(kCGImagePropertyColorModelCMYK, "CMYK") \
  X(kCGImagePropertyTIFFDictionary, "{TIFF}") \
  X(kCGImagePropertyGIFDictionary, "{GIF}") \
  X(kCGImagePropertyJFIFDictionary, "{JFIF}") \
  X(kCGImagePropertyExifDictionary, "{Exif}") \
  X(kCGImagePropertyPNGDictionary, "{PNG}") \
  X(kCGImagePropertyWebPDictionary, "{WebP}") \
  X(kCGImagePropertyTIFFCompression, "Compression") \
  X(kCGImagePropertyTIFFPhotometricInterpretation, "PhotometricInterpretation") \
  X(kCGImagePropertyTIFFMake, "Make") \
  X(kCGImagePropertyTIFFModel, "Model") \
  X(kCGImagePropertyTIFFSoftware, "Software") \
  X(kCGImagePropertyTIFFDateTime, "DateTime") \
  X(kCGImagePropertyTIFFOrientation, "Orientation") \
  X(kCGImagePropertyTIFFXResolution, "XResolution") \
  X(kCGImagePropertyTIFFYResolution, "YResolution") \
  X(kCGImagePropertyTIFFResolutionUnit, "ResolutionUnit") \
  X(kCGImagePropertyExifVersion, "ExifVersion") \
  X(kCGImagePropertyExifDateTimeOriginal, "DateTimeOriginal") \
  X(kCGImagePropertyExifColorSpace, "ColorSpace") \
  X(kCGImagePropertyExifPixelXDimension, "PixelXDimension") \
  X(kCGImagePropertyExifPixelYDimension, "PixelYDimension") \
  X(kCGImagePropertyGIFLoopCount, "LoopCount") \
  X(kCGImagePropertyGIFDelayTime, "DelayTime") \
  X(kCGImagePropertyGIFUnclampedDelayTime, "UnclampedDelayTime") \
  X(kCGImagePropertyGIFHasGlobalColorMap, "HasGlobalColorMap") \
  X(kCGImagePropertyGIFCanvasPixelWidth, "CanvasPixelWidth") \
  X(kCGImagePropertyGIFCanvasPixelHeight, "CanvasPixelHeight") \
  X(kCGImagePropertyPNGInterlaceType, "InterlaceType") \
  X(kCGImagePropertyPNGGamma, "Gamma") \
  X(kCGImagePropertyPNGsRGBIntent, "sRGBIntent") \
  X(kCGImagePropertyPNGXPixelsPerMeter, "XPixelsPerMeter") \
  X(kCGImagePropertyPNGYPixelsPerMeter, "YPixelsPerMeter") \
  X(kCGImagePropertyJFIFVersion, "JFIFVersion") \
  X(kCGImagePropertyJFIFXDensity, "XDensity") \
  X(kCGImagePropertyJFIFYDensity, "YDensity") \
  X(kCGImagePropertyJFIFDensityUnit, "DensityUnit") \
  X(kCGImagePropertyJFIFIsProgressive, "IsProgressive") \
  X(kCGImagePropertyWebPLoopCount, "LoopCount") \
  X(kCGImagePropertyWebPDelayTime, "DelayTime") \
  X(kCGImagePropertyWebPUnclampedDelayTime, "UnclampedDelayTime") \
  X(kCGImagePropertyWebPCanvasPixelWidth, "CanvasPixelWidth") \
  X(kCGImagePropertyWebPCanvasPixelHeight, "CanvasPixelHeight")

#ifndef TIROL_IIO_DEFINING_KEYS /* src/keys.c defines them */
#define TIROL_IIO_DECLARE(name, str) extern const CFStringRef name;
TIROL_IIO_KEYS(TIROL_IIO_DECLARE)
#undef TIROL_IIO_DECLARE
#endif

/* Tirol host hook: every entry point that is not implemented calls this with a
 * `what` matching [0-9a-z_]{1,32} (contracts v0 addendum). The default writes
 * "T0 UNSUPPORTED <launch> <what>\n" to stderr, launch from $TIROL_LAUNCH (default 1). */
typedef void (*TirolImageIOUnsupportedHook)(const char *what);
void TirolImageIOSetUnsupportedHook(TirolImageIOUnsupportedHook hook);

#ifdef __cplusplus
}
#endif
#endif
