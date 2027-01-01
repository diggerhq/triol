/* U10-4: Tirol system symbols. Original code (Apache-2.0).
 *
 * The symbol table and outline renderer behind
 * +[NSImage imageWithSystemSymbolName:accessibilityDescription:] and the
 * NSImageSymbolConfiguration model (point size, weight, scale, combining).
 * Plain C11 so U10's Objective-C layer can wrap it. Outlines are Tirol's own
 * (glyphs.txt); no Apple artwork or SF Symbols data.
 */
#ifndef TRSYM_H
#define TRSYM_H

#include <stddef.h>

/* NSFontWeight steps, thinnest to heaviest. */
typedef enum {
    TRSYM_ULTRALIGHT, TRSYM_THIN, TRSYM_LIGHT, TRSYM_REGULAR, TRSYM_MEDIUM,
    TRSYM_SEMIBOLD, TRSYM_BOLD, TRSYM_HEAVY, TRSYM_BLACK, TRSYM_NWEIGHTS
} trsym_weight;

/* NSImageSymbolScale values (public enum: small 1, medium 2, large 3). */
enum { TRSYM_SCALE_DEFAULT = -1, TRSYM_SCALE_SMALL = 1, TRSYM_SCALE_MEDIUM = 2, TRSYM_SCALE_LARGE = 3 };

/* Which fields a configuration specifies; unset fields defer to the one it
 * is combined with, then to the defaults. */
enum { TRSYM_HAS_POINT_SIZE = 1, TRSYM_HAS_WEIGHT = 2, TRSYM_HAS_SCALE = 4 };

typedef struct {
    unsigned set;
    double point_size;
    trsym_weight weight;
    int scale;
} trsym_config;

#define TRSYM_DEFAULT_POINT_SIZE 13.0 /* Tirol's choice (system font size) */

/* +configurationWithPointSize:weight:, ...:weight:scale:, +configurationWithScale: */
trsym_config trsym_config_point_size(double pt, trsym_weight w);
trsym_config trsym_config_point_size_scale(double pt, trsym_weight w, int scale);
trsym_config trsym_config_scale(int scale);
/* -configurationByApplyingConfiguration: values that `applied` specifies win. */
trsym_config trsym_config_apply(trsym_config base, trsym_config applied);
/* Fill unset fields with the defaults (13 pt, regular, medium). */
trsym_config trsym_config_resolve(trsym_config c);
/* Nearest weight step for an NSFontWeight value (-1.0 ... 1.0). */
trsym_weight trsym_weight_from_font_weight(double w);
const char *trsym_weight_name(trsym_weight w);
/* Stroke multiplier of a weight step (the weight table). */
double trsym_weight_factor(trsym_weight w);
double trsym_scale_factor(int scale);

/* Symbol table. Lookup is exact; unknown names return -1 (nil on the Mac). */
int trsym_lookup(const char *name);
size_t trsym_count(void);
const char *trsym_name(size_t index);

typedef struct {
    int width, height; /* pixels */
    int baseline;      /* pixels from the bottom edge to the baseline */
    unsigned char *alpha; /* width*height coverage, row 0 at the top */
} trsym_bitmap;

/* Render symbol `index` with configuration `c` (resolved first) at
 * `backing` pixels per point (1 or 2). Returns 0, or -1 on a bad index,
 * size or allocation failure. Free with trsym_bitmap_free. */
int trsym_render(size_t index, trsym_config c, int backing, trsym_bitmap *out);
void trsym_bitmap_free(trsym_bitmap *b);

#endif
