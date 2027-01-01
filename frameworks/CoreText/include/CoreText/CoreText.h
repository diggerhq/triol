/*
 * Tirol CoreText (ticket Q03). Original code.
 * Names, types and constant values follow Apple's public CoreText documentation
 * (interface facts only; no SDK header was copied). Entry points listed under
 * "Unsupported" exist so that callers link, and trap with UNSUPPORTED ct_<name>.
 */
#ifndef TIROL_CORETEXT_H
#define TIROL_CORETEXT_H

#include <CoreFoundation/CoreFoundation.h>
#include <CoreGraphics/CoreGraphics.h>

#ifdef __cplusplus
extern "C" {
#endif

#ifndef TIROL_CT_KEY
#define TIROL_CT_KEY const
#endif

typedef const struct __CTFont *CTFontRef;
typedef const struct __CTFontDescriptor *CTFontDescriptorRef;
typedef const struct __CTFontCollection *CTFontCollectionRef;
typedef const struct __CTLine *CTLineRef;
typedef const struct __CTRun *CTRunRef;
typedef const struct __CTTypesetter *CTTypesetterRef;
typedef const struct __CTFramesetter *CTFramesetterRef;
typedef const struct __CTFrame *CTFrameRef;
typedef const struct __CTParagraphStyle *CTParagraphStyleRef;

typedef uint32_t CTFontOrientation;
enum { kCTFontOrientationDefault = 0, kCTFontOrientationHorizontal = 1, kCTFontOrientationVertical = 2 };

typedef uint32_t CTFontSymbolicTraits;
enum {
  kCTFontTraitItalic = (1u << 0),
  kCTFontTraitBold = (1u << 1),
  kCTFontTraitMonoSpace = (1u << 10),
};

typedef uint32_t CTFontUIFontType;
enum {
  kCTFontUIFontUser = 0,
  kCTFontUIFontUserFixedPitch = 1,
  kCTFontUIFontSystem = 2,
  kCTFontUIFontEmphasizedSystem = 3,
};

typedef uint32_t CTRunStatus;
enum {
  kCTRunStatusNoStatus = 0,
  kCTRunStatusRightToLeft = (1u << 0),
  kCTRunStatusNonMonotonic = (1u << 1),
  kCTRunStatusHasNonIdentityMatrix = (1u << 2),
};

typedef uint32_t CTFontManagerScope;
enum { kCTFontManagerScopeNone = 0, kCTFontManagerScopeProcess = 1, kCTFontManagerScopePersistent = 2, kCTFontManagerScopeSession = 3 };

/* String attribute keys. */
extern TIROL_CT_KEY CFStringRef kCTFontAttributeName;
extern TIROL_CT_KEY CFStringRef kCTKernAttributeName;
extern TIROL_CT_KEY CFStringRef kCTLigatureAttributeName;
extern TIROL_CT_KEY CFStringRef kCTForegroundColorAttributeName;
extern TIROL_CT_KEY CFStringRef kCTParagraphStyleAttributeName;
/* Font descriptor attribute keys. */
extern TIROL_CT_KEY CFStringRef kCTFontNameAttribute;
extern TIROL_CT_KEY CFStringRef kCTFontDisplayNameAttribute;
extern TIROL_CT_KEY CFStringRef kCTFontFamilyNameAttribute;
extern TIROL_CT_KEY CFStringRef kCTFontStyleNameAttribute;
extern TIROL_CT_KEY CFStringRef kCTFontSizeAttribute;
extern TIROL_CT_KEY CFStringRef kCTFontURLAttribute;
extern TIROL_CT_KEY CFStringRef kCTFontCascadeListAttribute;
/* Font name keys (CTFontCopyName). */
extern TIROL_CT_KEY CFStringRef kCTFontPostScriptNameKey;
extern TIROL_CT_KEY CFStringRef kCTFontFamilyNameKey;
extern TIROL_CT_KEY CFStringRef kCTFontFullNameKey;
extern TIROL_CT_KEY CFStringRef kCTFontStyleNameKey;

/* CTFontDescriptor */
CFTypeID CTFontDescriptorGetTypeID(void);
CTFontDescriptorRef CTFontDescriptorCreateWithNameAndSize(CFStringRef name, CGFloat size);
CTFontDescriptorRef CTFontDescriptorCreateWithAttributes(CFDictionaryRef attributes);
CTFontDescriptorRef CTFontDescriptorCreateCopyWithAttributes(CTFontDescriptorRef original, CFDictionaryRef attributes);
CFDictionaryRef CTFontDescriptorCopyAttributes(CTFontDescriptorRef descriptor);
CFTypeRef CTFontDescriptorCopyAttribute(CTFontDescriptorRef descriptor, CFStringRef attribute);
CTFontDescriptorRef CTFontDescriptorCreateMatchingFontDescriptor(CTFontDescriptorRef descriptor, CFSetRef mandatory);
CFArrayRef CTFontDescriptorCreateMatchingFontDescriptors(CTFontDescriptorRef descriptor, CFSetRef mandatory);

/* CTFont */
CFTypeID CTFontGetTypeID(void);
CTFontRef CTFontCreateWithName(CFStringRef name, CGFloat size, const CGAffineTransform *matrix);
CTFontRef CTFontCreateWithFontDescriptor(CTFontDescriptorRef descriptor, CGFloat size, const CGAffineTransform *matrix);
CTFontRef CTFontCreateUIFontForLanguage(CTFontUIFontType uiType, CGFloat size, CFStringRef language);
CTFontRef CTFontCreateCopyWithAttributes(CTFontRef font, CGFloat size, const CGAffineTransform *matrix,
                                         CTFontDescriptorRef attributes);
CTFontRef CTFontCreateForString(CTFontRef currentFont, CFStringRef string, CFRange range);
CTFontDescriptorRef CTFontCopyFontDescriptor(CTFontRef font);
CFTypeRef CTFontCopyAttribute(CTFontRef font, CFStringRef attribute);
CGFloat CTFontGetSize(CTFontRef font);
CGAffineTransform CTFontGetMatrix(CTFontRef font);
CTFontSymbolicTraits CTFontGetSymbolicTraits(CTFontRef font);
CFStringRef CTFontCopyPostScriptName(CTFontRef font);
CFStringRef CTFontCopyFamilyName(CTFontRef font);
CFStringRef CTFontCopyFullName(CTFontRef font);
CFStringRef CTFontCopyDisplayName(CTFontRef font);
CFStringRef CTFontCopyName(CTFontRef font, CFStringRef nameKey);
CFArrayRef CTFontCopyDefaultCascadeListForLanguages(CTFontRef font, CFArrayRef languagePrefList);
CGFloat CTFontGetAscent(CTFontRef font);
CGFloat CTFontGetDescent(CTFontRef font);
CGFloat CTFontGetLeading(CTFontRef font);
unsigned CTFontGetUnitsPerEm(CTFontRef font);
CFIndex CTFontGetGlyphCount(CTFontRef font);
CGRect CTFontGetBoundingBox(CTFontRef font);
CGFloat CTFontGetUnderlinePosition(CTFontRef font);
CGFloat CTFontGetUnderlineThickness(CTFontRef font);
CGFloat CTFontGetSlantAngle(CTFontRef font);
CGFloat CTFontGetCapHeight(CTFontRef font);
CGFloat CTFontGetXHeight(CTFontRef font);
CGGlyph CTFontGetGlyphWithName(CTFontRef font, CFStringRef glyphName);
bool CTFontGetGlyphsForCharacters(CTFontRef font, const UniChar characters[], CGGlyph glyphs[], CFIndex count);
double CTFontGetAdvancesForGlyphs(CTFontRef font, CTFontOrientation orientation, const CGGlyph glyphs[], CGSize advances[],
                                  CFIndex count);
CGRect CTFontGetBoundingRectsForGlyphs(CTFontRef font, CTFontOrientation orientation, const CGGlyph glyphs[],
                                       CGRect boundingRects[], CFIndex count);
CGPathRef CTFontCreatePathForGlyph(CTFontRef font, CGGlyph glyph, const CGAffineTransform *matrix);
void CTFontDrawGlyphs(CTFontRef font, const CGGlyph glyphs[], const CGPoint positions[], size_t count, CGContextRef context);

/* CTFontManager: register font files for this process. */
bool CTFontManagerRegisterFontsForURL(CFURLRef fontURL, CTFontManagerScope scope, CFErrorRef *error);
bool CTFontManagerUnregisterFontsForURL(CFURLRef fontURL, CTFontManagerScope scope, CFErrorRef *error);
CFArrayRef CTFontManagerCopyAvailablePostScriptNames(void);
CFArrayRef CTFontManagerCopyAvailableFontFamilyNames(void);

/* CTFontCollection */
CFTypeID CTFontCollectionGetTypeID(void);
CTFontCollectionRef CTFontCollectionCreateFromAvailableFonts(CFDictionaryRef options);
CFArrayRef CTFontCollectionCreateMatchingFontDescriptors(CTFontCollectionRef collection);

/* CTRun */
CFTypeID CTRunGetTypeID(void);
CFIndex CTRunGetGlyphCount(CTRunRef run);
CFDictionaryRef CTRunGetAttributes(CTRunRef run);
CTRunStatus CTRunGetStatus(CTRunRef run);
const CGGlyph *CTRunGetGlyphsPtr(CTRunRef run);
void CTRunGetGlyphs(CTRunRef run, CFRange range, CGGlyph buffer[]);
const CGPoint *CTRunGetPositionsPtr(CTRunRef run);
void CTRunGetPositions(CTRunRef run, CFRange range, CGPoint buffer[]);
const CGSize *CTRunGetAdvancesPtr(CTRunRef run);
void CTRunGetAdvances(CTRunRef run, CFRange range, CGSize buffer[]);
const CFIndex *CTRunGetStringIndicesPtr(CTRunRef run);
void CTRunGetStringIndices(CTRunRef run, CFRange range, CFIndex buffer[]);
CFRange CTRunGetStringRange(CTRunRef run);
double CTRunGetTypographicBounds(CTRunRef run, CFRange range, CGFloat *ascent, CGFloat *descent, CGFloat *leading);
CGAffineTransform CTRunGetTextMatrix(CTRunRef run);
void CTRunDraw(CTRunRef run, CGContextRef context, CFRange range);

/* CTLine */
CFTypeID CTLineGetTypeID(void);
CTLineRef CTLineCreateWithAttributedString(CFAttributedStringRef attrString);
CFIndex CTLineGetGlyphCount(CTLineRef line);
CFArrayRef CTLineGetGlyphRuns(CTLineRef line);
CFRange CTLineGetStringRange(CTLineRef line);
double CTLineGetTypographicBounds(CTLineRef line, CGFloat *ascent, CGFloat *descent, CGFloat *leading);
double CTLineGetTrailingWhitespaceWidth(CTLineRef line);
CGFloat CTLineGetOffsetForStringIndex(CTLineRef line, CFIndex charIndex, CGFloat *secondaryOffset);
CFIndex CTLineGetStringIndexForPosition(CTLineRef line, CGPoint position);
double CTLineGetPenOffsetForFlush(CTLineRef line, CGFloat flushFactor, double flushWidth);
void CTLineDraw(CTLineRef line, CGContextRef context);

/* CTTypesetter */
CFTypeID CTTypesetterGetTypeID(void);
CTTypesetterRef CTTypesetterCreateWithAttributedString(CFAttributedStringRef string);
CFIndex CTTypesetterSuggestLineBreak(CTTypesetterRef typesetter, CFIndex startIndex, double width);
CFIndex CTTypesetterSuggestClusterBreak(CTTypesetterRef typesetter, CFIndex startIndex, double width);
CTLineRef CTTypesetterCreateLine(CTTypesetterRef typesetter, CFRange stringRange);

/* CTFramesetter / CTFrame */
CFTypeID CTFramesetterGetTypeID(void);
CTFramesetterRef CTFramesetterCreateWithAttributedString(CFAttributedStringRef attrString);
CTTypesetterRef CTFramesetterGetTypesetter(CTFramesetterRef framesetter);
CTFrameRef CTFramesetterCreateFrame(CTFramesetterRef framesetter, CFRange stringRange, CGPathRef path,
                                    CFDictionaryRef frameAttributes);
CGSize CTFramesetterSuggestFrameSizeWithConstraints(CTFramesetterRef framesetter, CFRange stringRange,
                                                    CFDictionaryRef frameAttributes, CGSize constraints,
                                                    CFRange *fitRange);
CFTypeID CTFrameGetTypeID(void);
CFRange CTFrameGetStringRange(CTFrameRef frame);
CFRange CTFrameGetVisibleStringRange(CTFrameRef frame);
CGPathRef CTFrameGetPath(CTFrameRef frame);
CFArrayRef CTFrameGetLines(CTFrameRef frame);
void CTFrameGetLineOrigins(CTFrameRef frame, CFRange range, CGPoint origins[]);
void CTFrameDraw(CTFrameRef frame, CGContextRef context);

/* Unsupported: link, then trap UNSUPPORTED ct_<name>. */
typedef uint32_t CTLineTruncationType;
enum { kCTLineTruncationStart = 0, kCTLineTruncationEnd = 1, kCTLineTruncationMiddle = 2 };
CTLineRef CTLineCreateTruncatedLine(CTLineRef line, double width, CTLineTruncationType truncationType,
                                    CTLineRef truncationToken);
CTLineRef CTLineCreateJustifiedLine(CTLineRef line, CGFloat justificationFactor, double justificationWidth);
CGRect CTLineGetImageBounds(CTLineRef line, CGContextRef context);
CGRect CTRunGetImageBounds(CTRunRef run, CGContextRef context, CFRange range);
CTParagraphStyleRef CTParagraphStyleCreate(const void *settings, size_t settingCount);
CFTypeRef CTFontCopyTable(CTFontRef font, uint32_t table, uint32_t options);
CFArrayRef CTFontCopyVariationAxes(CTFontRef font);
CTFontRef CTFontCreateWithGraphicsFont(const void *graphicsFont, CGFloat size, const CGAffineTransform *matrix,
                                       CTFontDescriptorRef attributes);

/* Tirol extension: the unsupported-entry table, for tests and the guest trap handler. */
const char *TirolCTUnsupportedName(unsigned index);

#ifdef __cplusplus
}
#endif
#endif
