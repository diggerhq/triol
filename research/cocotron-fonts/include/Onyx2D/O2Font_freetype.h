/* Tirol replacement for Cocotron's <Onyx2D/O2Font_freetype.h> (N01-2-3).
 * Original; no upstream text. Found ahead of Cocotron's header by putting
 * research/cocotron-fonts/include first on the include path.
 *
 * Cocotron's header declares the FreeType-backed O2Font_freetype class and
 * pulls in <ft2build.h> and fontconfig. The five AppKit TUs that import it
 * (NSFont.m, NSFontDescriptor.m, NSFontFamily.m, NSFontManager.m,
 * DarlingDisplay.m) use none of the class and only the functions below, so
 * this header declares just those, each forwarding to the FreeType-free
 * backend interface in <tirol/font_backend.h>. The class itself is Onyx2D's
 * and out of scope. Measured per TU: results/fonts-files.tsv (backend_undefined).
 */
#ifndef TIROL_O2FONT_FREETYPE_H
#define TIROL_O2FONT_FREETYPE_H
#import <Onyx2D/O2Font.h>
#import <Foundation/NSArray.h>
#import <Foundation/NSString.h>
#include <tirol/font_backend.h>
#include <fontconfig/fontconfig.h>

static inline NSArray *O2FontCopyInstalledFaces(NSString *family, NSString *postScriptName, NSString *style, NSString *fullName) {
    return (NSArray *) TirolFontBackendCopyInstalledFaces(family, postScriptName, style, fullName);
}
static inline NSUInteger O2FontRegistryGeneration(void) {
    return (NSUInteger) TirolFontBackendRegistryGeneration();
}
static inline BOOL O2FontHasFaceForName(NSString *name) {
    return TirolFontBackendHasFaceForName(name) ? YES : NO;
}
static inline NSString *O2FontCopyInstalledFamilyForStandardFamily(NSString *family) {
    return (NSString *) TirolFontBackendCopyFamilyForStandardFamily(family);
}
static inline NSArray *O2FontCopyStandardFamilyNamesWithStandIn(void) {
    return (NSArray *) TirolFontBackendCopyStandardFamilyNamesWithStandIn();
}
static inline BOOL O2FontIsEmojiStandIn(O2FontRef font) {
    return TirolFontBackendIsEmojiStandIn(font) ? YES : NO;
}
static inline FcConfig *O2FontSharedFontConfig(void) {
    return (FcConfig *) TirolFontBackendSharedMatchConfig();
}
static inline FcFontSet *O2FontListFonts(FcPattern *pattern, FcObjectSet *objects) {
    return (FcFontSet *) TirolFontBackendListFonts(pattern, objects);
}
static inline FcPattern *O2FontMatchFont(FcPattern *pattern, FcResult *result) {
    int r = FcResultNoMatch;
    FcPattern *p = (FcPattern *) TirolFontBackendMatchFont(pattern, &r);
    if (result)
        *result = (FcResult) r;
    return p;
}
#endif
