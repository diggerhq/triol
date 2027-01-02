/* Tirol font backend interface (N01-2-3). Original; no upstream text.
 *
 * What Darling's Cocotron AppKit font classes (NSFont, NSFontDescriptor,
 * NSFontFamily, NSFontManager) and its display object ask of a font backend,
 * written without FreeType or fontconfig types so a CoreText-based backend
 * (Q03) can implement it. Plain C: objects cross as opaque pointers.
 *
 *   TirolFontObject   a CoreFoundation object (CFStringRef, CFArrayRef,
 *                     CFDictionaryRef), toll-free bridged with the
 *                     Foundation class the caller uses (NSString, NSArray...).
 *   TirolFontRef      the caller's CGFontRef (Cocotron: O2FontRef).
 *
 * "Copy" returns +1 (the caller releases); other returns are borrowed.
 * NULL means "none", never "failed": a backend that cannot answer must not
 * return a plausible value. The stub backend (stub/font_backend_stub.c)
 * answers nothing: every call reports UNSUPPORTED and traps.
 *
 * Each declaration is one line with an `op: NAME` marker. The stub reports
 * `TIROL UNSUPPORTED font_NAME` (the T0 UNSUPPORTED <what> shape,
 * [0-9a-z_]{1,32}); tests/test_stub.py reads the markers.
 */
#ifndef TIROL_FONT_BACKEND_H
#define TIROL_FONT_BACKEND_H
#include <stdbool.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef const void *TirolFontObject;
typedef const void *TirolFontRef;

/* Installed faces (no substitution) whose properties equal all non-NULL
 * arguments: an array of dictionaries with string keys "family",
 * "postScriptName", "style", "fullName", "path" (any may be missing) and
 * number keys "symbolicTraits" (CTFontSymbolicTraits) and "weight"
 * (kCTFontWeightTrait scale). Used by NSFontFamily. */
TirolFontObject TirolFontBackendCopyInstalledFaces(TirolFontObject family, TirolFontObject postScriptName, TirolFontObject style, TirolFontObject fullName); /* op: copy_installed_faces */

/* A counter that changes whenever the set of installed or registered faces
 * changes; NSFontFamily drops its caches when it moves. */
uint64_t TirolFontBackendRegistryGeneration(void); /* op: registry_generation */

/* Whether a PostScript or full name resolves to a face of its own (not a
 * fallback match). Used by NSFontDescriptor. */
bool TirolFontBackendHasFaceForName(TirolFontObject name); /* op: has_face_for_name */

/* The installed family standing in for a standard macOS family name (Times,
 * Helvetica, ...) that is not installed itself; NULL for any other name.
 * Used by NSFontManager. */
TirolFontObject TirolFontBackendCopyFamilyForStandardFamily(TirolFontObject family); /* op: copy_standard_family */

/* The standard macOS family names that have a stand-in. Used by NSFontManager. */
TirolFontObject TirolFontBackendCopyStandardFamilyNamesWithStandIn(void); /* op: copy_standard_names */

/* Whether the font is the colour emoji font standing in for Apple Color
 * Emoji (so NSFont reports Apple's names for it). */
bool TirolFontBackendIsEmojiStandIn(TirolFontRef font); /* op: is_emoji_stand_in */

/* Family enumeration for the display object (DarlingDisplay.m), which is a
 * fontconfig client: these hand out the fontconfig-shaped values of
 * include/fontconfig/fontconfig.h as opaque pointers. A CoreText backend
 * replaces that file rather than implementing these; see README. */
void *TirolFontBackendSharedMatchConfig(void); /* op: shared_match_config */
void *TirolFontBackendListFonts(void *pattern, void *objectSet); /* op: list_fonts */
void *TirolFontBackendMatchFont(void *pattern, int *result); /* op: match_font */

#ifdef __cplusplus
}
#endif
#endif
