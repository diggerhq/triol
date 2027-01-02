/*
 * tassets: Tirol reader for compiled asset catalogs (Assets.car) and
 * localized string tables (.strings, .stringsdict) -- ticket U12.
 *
 * Original C11. Container and rendition layout are format facts recorded in
 * PROVENANCE.json and README.md; nothing is imported.
 *
 * Ownership: a ta_catalog borrows nothing; ta_catalog_open copies the input.
 * Images and colours returned by lookups are plain structs the caller owns
 * (free image pixels with ta_image_free). Nothing here is thread-safe.
 */
#ifndef TASSETS_H
#define TASSETS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    TA_OK = 0,
    TA_ERR_CORRUPT = 1,      /* malformed container, bounds or magic */
    TA_ERR_NOT_FOUND = 2,    /* no facet or no matching rendition */
    TA_ERR_WRONG_KIND = 3,   /* e.g. colour asked for an image facet */
    TA_ERR_NOMEM = -1,
    TA_ERR_UNSUPPORTED = -2  /* traps as T0 UNSUPPORTED in the guest */
};

/* Unimplemented paths call the hook with a token matching [0-9a-z_]{1,32}
 * (the serial contract's UNSUPPORTED field). Default: one stderr line. */
typedef void (*ta_unsupported_hook)(const char *what);
void ta_set_unsupported_hook(ta_unsupported_hook hook);
int ta_unsupported(const char *what);

/* Rendition key attribute identifiers (CoreUI rendition attribute types). */
enum {
    TA_ATTR_LOOK = 0, TA_ATTR_ELEMENT = 1, TA_ATTR_PART = 2, TA_ATTR_SIZE = 3,
    TA_ATTR_DIRECTION = 4, TA_ATTR_VALUE = 6, TA_ATTR_APPEARANCE = 7,
    TA_ATTR_DIM1 = 8, TA_ATTR_DIM2 = 9, TA_ATTR_STATE = 10, TA_ATTR_LAYER = 11,
    TA_ATTR_SCALE = 12, TA_ATTR_LOCALIZATION = 13, TA_ATTR_PRESENTATION = 14,
    TA_ATTR_IDIOM = 15, TA_ATTR_SUBTYPE = 16, TA_ATTR_IDENTIFIER = 17,
    TA_ATTR_PREV_VALUE = 18, TA_ATTR_PREV_STATE = 19, TA_ATTR_HSIZE = 20,
    TA_ATTR_VSIZE = 21, TA_ATTR_MEMORY = 22, TA_ATTR_GRAPHICS = 23,
    TA_ATTR_GAMUT = 24, TA_ATTR_DEPLOYMENT = 25,
    TA_ATTR_MAX = 32
};

#define TA_MAX_TOKENS 32
#define TA_MAX_NAME 128

typedef struct ta_catalog ta_catalog;

ta_catalog *ta_catalog_open(const uint8_t *p, size_t n, int *err);
void ta_catalog_close(ta_catalog *c);

/* Header facts for diagnostics. */
uint32_t ta_catalog_rendition_count(const ta_catalog *c);
size_t ta_catalog_facet_count(const ta_catalog *c);
const char *ta_catalog_facet_name(const ta_catalog *c, size_t i);

/* What the app asks for (NSImage/NSColor named lookup in an appearance).
 * appearance: an NSAppearance name such as "NSAppearanceNameDarkAqua"; the
 * caller (U10) resolves the effective appearance. NULL means light (Aqua). */
typedef struct ta_query {
    const char *appearance;
    uint16_t scale;   /* 1, 2, 3; 0 = any */
    uint16_t idiom;   /* catalog idiom value; 0 = universal */
    uint16_t gamut;   /* 0 = sRGB, 1 = P3 */
} ta_query;

/* Pixels as stored in the ARGB rendition: premultiplied alpha, 32-bit
 * little-endian words (memory order B, G, R, A), tightly packed rows. */
typedef struct ta_image {
    uint32_t width, height;
    uint16_t scale;        /* rendition scale (scaleFactor / 100) */
    uint16_t appearance;   /* chosen appearance id */
    uint8_t *bgra;         /* width * height * 4 bytes */
    char rendition_name[TA_MAX_NAME + 1];
} ta_image;

typedef struct ta_color {
    uint32_t colorspace;   /* 0 sRGB, 1 gray gamma 2.2, 2 Display P3, 3 extended sRGB, ... */
    uint32_t ncomponents;  /* including alpha */
    double components[5];
    uint16_t appearance;
} ta_color;

int ta_image_named(const ta_catalog *c, const char *name, const ta_query *q, ta_image *out);
void ta_image_free(ta_image *img);
int ta_color_named(const ta_catalog *c, const char *name, const ta_query *q, ta_color *out);

/* Appearance id stored in APPEARANCEKEYS for a name, or -1. */
int ta_appearance_id(const ta_catalog *c, const char *appearance);

/* ---- localized string tables ---- */

typedef struct ta_strings ta_strings;

/* Loads a .strings table in any compiled form: binary or XML plist (via the
 * N05 decoder) or old-style text (UTF-8, or UTF-16 with a BOM). */
ta_strings *ta_strings_load(const uint8_t *p, size_t n, int *err);
/* Adds a .stringsdict (plist) to the same table; its entries win, as
 * NSBundle gives stringsdict keys precedence over the .strings file. */
int ta_strings_add_dict(ta_strings *t, const uint8_t *p, size_t n);
void ta_strings_free(ta_strings *t);
size_t ta_strings_count(const ta_strings *t);

/* NSBundle localizedStringForKey:value:table: without language selection.
 * Returns a malloc'd UTF-8 string: the table value, else `value` if non-empty,
 * else the key. For a stringsdict entry this is its NSStringLocalizedFormatKey. */
char *ta_strings_lookup(const ta_strings *t, const char *key, const char *value);

/* String(format: localized, count) for a stringsdict plural entry: the
 * variable is selected by the CLDR plural category of `count` in `lang`
 * (e.g. "en", "fr", "ru", "ar", "ja"). Supports %d/%ld/%lld/%u/%lu/%@-free
 * integer formats only; others trap as UNSUPPORTED. Returns malloc'd UTF-8 or
 * NULL with *err set. */
char *ta_strings_plural(const ta_strings *t, const char *key, const char *lang,
                        long long count, int *err);

/* CLDR cardinal category for an integer: "zero","one","two","few","many","other". */
const char *ta_plural_category(const char *lang, long long n);

#ifdef __cplusplus
}
#endif
#endif
