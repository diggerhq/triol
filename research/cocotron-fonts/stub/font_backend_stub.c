/* Tirol stub font backend (N01-2-3). Original.
 *
 * Implements every operation of include/tirol/font_backend.h and every
 * function of include/fontconfig/fontconfig.h by reporting it unsupported and
 * trapping. It never returns a value: no metric, no empty list, no "not
 * found", because any of those would let AppKit lay text out with invented
 * numbers. Real answers come from Q03's CoreText path.
 *
 * Report: one line `TIROL UNSUPPORTED font_<op>` on fd 2, then a trap
 * (__builtin_trap: SIGTRAP on arm64, SIGILL on x86-64). The token matches
 * the T0 UNSUPPORTED <what> shape [0-9a-z_]{1,32}.
 *
 * Invariants: no state, no allocation, async-signal-safe (write(2) only), so
 * it is safe from any thread and from inside a lock the caller holds.
 */
#include <tirol/font_backend.h>
#include <fontconfig/fontconfig.h>
#include <string.h>
#include <unistd.h>

__attribute__((noreturn, cold)) static void tirol_font_unsupported(const char *what) {
    static const char head[] = "TIROL UNSUPPORTED font_";
    (void) !write(2, head, sizeof head - 1);
    (void) !write(2, what, strlen(what));
    (void) !write(2, "\n", 1);
    __builtin_trap();
}

#define UNSUPPORTED(what) tirol_font_unsupported(what)

/* Backend operations (font_backend.h). */
TirolFontObject TirolFontBackendCopyInstalledFaces(TirolFontObject family, TirolFontObject postScriptName, TirolFontObject style, TirolFontObject fullName) {
    (void) family; (void) postScriptName; (void) style; (void) fullName;
    UNSUPPORTED("copy_installed_faces");
}
uint64_t TirolFontBackendRegistryGeneration(void) { UNSUPPORTED("registry_generation"); }
bool TirolFontBackendHasFaceForName(TirolFontObject name) { (void) name; UNSUPPORTED("has_face_for_name"); }
TirolFontObject TirolFontBackendCopyFamilyForStandardFamily(TirolFontObject family) { (void) family; UNSUPPORTED("copy_standard_family"); }
TirolFontObject TirolFontBackendCopyStandardFamilyNamesWithStandIn(void) { UNSUPPORTED("copy_standard_names"); }
bool TirolFontBackendIsEmojiStandIn(TirolFontRef font) { (void) font; UNSUPPORTED("is_emoji_stand_in"); }
void *TirolFontBackendSharedMatchConfig(void) { UNSUPPORTED("shared_match_config"); }
void *TirolFontBackendListFonts(void *pattern, void *objectSet) { (void) pattern; (void) objectSet; UNSUPPORTED("list_fonts"); }
void *TirolFontBackendMatchFont(void *pattern, int *result) { (void) pattern; (void) result; UNSUPPORTED("match_font"); }

/* fontconfig-shaped calls (fontconfig.h). */
FcPattern *FcPatternCreate(void) { UNSUPPORTED("fc_pattern_create"); }
void FcPatternDestroy(FcPattern *p) { (void) p; UNSUPPORTED("fc_pattern_destroy"); }
FcBool FcPatternAddString(FcPattern *p, const char *o, const FcChar8 *s) { (void) p; (void) o; (void) s; UNSUPPORTED("fc_pattern_add_string"); }
FcResult FcPatternGetString(const FcPattern *p, const char *o, int n, FcChar8 **s) { (void) p; (void) o; (void) n; (void) s; UNSUPPORTED("fc_pattern_get_string"); }
FcResult FcPatternGetInteger(const FcPattern *p, const char *o, int n, int *i) { (void) p; (void) o; (void) n; (void) i; UNSUPPORTED("fc_pattern_get_integer"); }
FcObjectSet *FcObjectSetCreate(void) { UNSUPPORTED("fc_object_set_create"); }
FcBool FcObjectSetAdd(FcObjectSet *os, const char *o) { (void) os; (void) o; UNSUPPORTED("fc_object_set_add"); }
void FcObjectSetDestroy(FcObjectSet *os) { (void) os; UNSUPPORTED("fc_object_set_destroy"); }
void FcFontSetDestroy(FcFontSet *s) { (void) s; UNSUPPORTED("fc_font_set_destroy"); }
FcBool FcConfigSubstitute(FcConfig *c, FcPattern *p, FcMatchKind k) { (void) c; (void) p; (void) k; UNSUPPORTED("fc_config_substitute"); }
void FcDefaultSubstitute(FcPattern *p) { (void) p; UNSUPPORTED("fc_default_substitute"); }
FcChar8 *FcNameUnparse(FcPattern *p) { (void) p; UNSUPPORTED("fc_name_unparse"); }
void FcStrFree(FcChar8 *s) { (void) s; UNSUPPORTED("fc_str_free"); }
