/* Tirol fontconfig-shaped declarations for DarlingDisplay.m (N01-2-3).
 * Original; no fontconfig source text. Names and the numeric values of the
 * FC_SLANT/FC_WEIGHT/FC_WIDTH constants are interface facts from fontconfig's
 * public API documentation (fontconfig-devel), kept so DarlingDisplay's
 * comparisons keep their meaning. Only what DarlingDisplay.m uses is here.
 *
 * No fontconfig exists on Tirol: every function below is defined by
 * stub/font_backend_stub.c and traps UNSUPPORTED. It is a compile seam, not a
 * fontconfig; Q03 is expected to replace DarlingDisplay's family listing with
 * CoreText rather than implement this (see README, proposed children).
 * One declaration per line with a `fc:` marker, read by the tests.
 */
#ifndef TIROL_COMPAT_FONTCONFIG_H
#define TIROL_COMPAT_FONTCONFIG_H
#ifdef __cplusplus
extern "C" {
#endif

typedef unsigned char FcChar8;
typedef int FcBool;
typedef struct _FcPattern FcPattern;
typedef struct _FcConfig FcConfig;
typedef struct _FcObjectSet FcObjectSet;
typedef struct _FcFontSet {
    int nfont;
    int sfont;
    FcPattern **fonts;
} FcFontSet;
typedef enum _FcResult {
    FcResultMatch, FcResultNoMatch, FcResultTypeMismatch, FcResultNoId, FcResultOutOfMemory
} FcResult;
typedef enum _FcMatchKind { FcMatchPattern, FcMatchFont, FcMatchScan } FcMatchKind;

#define FC_FAMILY "family"
#define FC_STYLE "style"
#define FC_SLANT "slant"
#define FC_WEIGHT "weight"
#define FC_WIDTH "width"
#define FC_SLANT_ROMAN 0
#define FC_SLANT_ITALIC 100
#define FC_SLANT_OBLIQUE 110
#define FC_WEIGHT_REGULAR 80
#define FC_WEIGHT_SEMIBOLD 180
#define FC_WEIGHT_BOLD 200
#define FC_WIDTH_SEMICONDENSED 87
#define FC_WIDTH_NORMAL 100
#define FC_WIDTH_SEMIEXPANDED 113

FcPattern *FcPatternCreate(void); /* fc: FcPatternCreate */
void FcPatternDestroy(FcPattern *p); /* fc: FcPatternDestroy */
FcBool FcPatternAddString(FcPattern *p, const char *object, const FcChar8 *s); /* fc: FcPatternAddString */
FcResult FcPatternGetString(const FcPattern *p, const char *object, int n, FcChar8 **s); /* fc: FcPatternGetString */
FcResult FcPatternGetInteger(const FcPattern *p, const char *object, int n, int *i); /* fc: FcPatternGetInteger */
FcObjectSet *FcObjectSetCreate(void); /* fc: FcObjectSetCreate */
FcBool FcObjectSetAdd(FcObjectSet *os, const char *object); /* fc: FcObjectSetAdd */
void FcObjectSetDestroy(FcObjectSet *os); /* fc: FcObjectSetDestroy */
void FcFontSetDestroy(FcFontSet *s); /* fc: FcFontSetDestroy */
FcBool FcConfigSubstitute(FcConfig *config, FcPattern *p, FcMatchKind kind); /* fc: FcConfigSubstitute */
void FcDefaultSubstitute(FcPattern *pattern); /* fc: FcDefaultSubstitute */
FcChar8 *FcNameUnparse(FcPattern *pat); /* fc: FcNameUnparse */
void FcStrFree(FcChar8 *s); /* fc: FcStrFree */

#ifdef __cplusplus
}
#endif
#endif
