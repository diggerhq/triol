// SPDX-License-Identifier: Apache-2.0
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#include <CoreFoundation/CoreFoundation.h>
#include <unistd.h>

extern const CFStringRef kUTTagClassMIMEType, kUTTagClassNSPboardType, kUTTypeJPEG;

static int failures;
#define VALUE(name, actual, expected) do { \
    NSString *value = (NSString *)(actual); \
    if (!value || ![value isEqualToString:@expected]) { \
        write(2, #name " failed\n", sizeof(#name " failed\n") - 1); \
        ++failures; \
    } \
} while (0)
#define TYPE(name, expected) VALUE(name, [name identifier], expected)

int main(void) {
    @autoreleasepool {
        TYPE(UTTypeData, "public.data");
        TYPE(UTTypeDirectory, "public.directory");
        TYPE(UTTypeFileURL, "public.file-url");
        TYPE(UTTypeFolder, "public.folder");
        TYPE(UTTypeGIF, "com.compuserve.gif");
        TYPE(UTTypeHTML, "public.html");
        TYPE(UTTypeJPEG, "public.jpeg");
        TYPE(UTTypePDF, "com.adobe.pdf");
        TYPE(UTTypePNG, "public.png");
        TYPE(UTTypePackage, "com.apple.package");
        TYPE(UTTypeTIFF, "public.tiff");
        TYPE(UTTypeURL, "public.url");
        TYPE(UTTypeUTF8PlainText, "public.utf8-plain-text");
        TYPE(UTTypeVCard, "public.vcard");
        TYPE(UTTypeWebArchive, "com.apple.webarchive");
        TYPE(UTTypeHEIC, "public.heic");
        VALUE(extension, UTTagClassFilenameExtension, "public.filename-extension");
        VALUE(mime, kUTTagClassMIMEType, "public.mime-type");
        VALUE(pasteboard, kUTTagClassNSPboardType, "com.apple.nspboard-type");
        VALUE(jpeg, kUTTypeJPEG, "public.jpeg");
    }
    if (failures) return 40 + failures;
    write(2, "types passed\n", 13);
    return 37;
}
