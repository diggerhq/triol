/* U10-4-3: Tirol symbol configurations beyond size (text style, hierarchical,
 * palette, multicolor). Original code (Apache-2.0).
 *
 * Resolves an NSImageSymbolConfiguration-like value plus a layered symbol to
 * one (colour, opacity, transform) per layer. U10-4's trsym_config carries
 * point size, weight and scale; this layer adds the text style size source
 * and the rendering mode with its colours. Plain C11.
 */
#ifndef TRSTYLE_H
#define TRSTYLE_H

#include <stdint.h>
#include "trsym.h"

/* NSFontTextStyle values (macOS 11+). */
typedef enum {
    TRSTYLE_LARGE_TITLE, TRSTYLE_TITLE1, TRSTYLE_TITLE2, TRSTYLE_TITLE3,
    TRSTYLE_HEADLINE, TRSTYLE_SUBHEADLINE, TRSTYLE_BODY, TRSTYLE_CALLOUT,
    TRSTYLE_FOOTNOTE, TRSTYLE_CAPTION1, TRSTYLE_CAPTION2, TRSTYLE_NSTYLES
} trstyle_text_style;

/* Rendering modes. MONOCHROME is also what an unset mode resolves to. */
typedef enum {
    TRSTYLE_MONOCHROME, TRSTYLE_HIERARCHICAL, TRSTYLE_PALETTE, TRSTYLE_MULTICOLOR
} trstyle_mode;

/* Hierarchy level of a layer. */
typedef enum { TRSTYLE_PRIMARY, TRSTYLE_SECONDARY, TRSTYLE_TERTIARY, TRSTYLE_NLEVELS } trstyle_level;

/* Colours are 0xRRGGBBAA, non-premultiplied sRGB. */
typedef uint32_t trstyle_rgba;

enum { TRSTYLE_HAS_TEXT_STYLE = 1, TRSTYLE_HAS_RENDERING = 2 };
#define TRSTYLE_MAX_COLORS 3
#define TRSTYLE_MAX_LAYERS 4

typedef struct {
    trsym_config size;     /* point size, weight, scale (U10-4) */
    unsigned set;          /* TRSTYLE_HAS_* */
    trstyle_text_style text_style;
    trstyle_mode mode;
    int ncolors;           /* hierarchical: 0 or 1; palette: 1..3 */
    trstyle_rgba colors[TRSTYLE_MAX_COLORS];
} trstyle_config;

/* Factories, one per public class method. */
trstyle_config trstyle_from_size(trsym_config size); /* pointSize:weight:(scale:), scale: */
trstyle_config trstyle_text(trstyle_text_style s);   /* configurationWithTextStyle: */
trstyle_config trstyle_text_scale(trstyle_text_style s, int scale);
trstyle_config trstyle_hierarchical(trstyle_rgba c); /* configurationWithHierarchicalColor: */
trstyle_config trstyle_palette(const trstyle_rgba *c, int n); /* configurationWithPaletteColors: */
trstyle_config trstyle_preferring(trstyle_mode m);   /* configurationPreferring{Monochrome,Hierarchical,Multicolor} */

/* -configurationByApplyingConfiguration: what `applied` specifies wins. A size
 * source (text style, or point size) replaces the other one; a rendering mode
 * replaces the base mode together with its colours. */
trstyle_config trstyle_apply(trstyle_config base, trstyle_config applied);

/* Text style table: point size and weight (macOS HIG built-in text styles). */
double trstyle_text_point_size(trstyle_text_style s);
trsym_weight trstyle_text_weight(trstyle_text_style s);
const char *trstyle_text_name(trstyle_text_style s);

/* Fully resolved size: text style expanded, then U10-4 defaults filled. */
trsym_config trstyle_resolve_size(trstyle_config c);

/* Layered symbols. Layers are listed in drawing order, back to front. */
typedef struct { double s, tx, ty; } trstyle_transform; /* uniform scale about the centre, then move; tx/ty in ems */

typedef enum { TRSTYLE_MC_NONE, TRSTYLE_MC_FIXED, TRSTYLE_MC_TINT } trstyle_mc;

typedef struct {
    const char *glyph;        /* U10-4 symbol name */
    trstyle_level level;
    trstyle_mc mc;            /* multicolor annotation */
    trstyle_rgba mc_color;    /* for TRSTYLE_MC_FIXED */
    trstyle_transform t;
} trstyle_layer;

typedef struct {
    const char *name;
    int nlayers;
    int multicolor;           /* has a multicolor annotation */
    trstyle_layer layers[TRSTYLE_MAX_LAYERS];
} trstyle_symbol;

const trstyle_symbol *trstyle_symbol_lookup(const char *name);

typedef struct {
    trstyle_level level;
    trstyle_rgba color;
    double opacity;
    trstyle_transform t;
} trstyle_resolved_layer;

/* Resolve `c` for `sym` with the view's tint colour. Returns the rendering
 * mode actually used (multicolor falls back to monochrome), fills
 * out[0..nlayers) in drawing order. */
trstyle_mode trstyle_resolve_layers(trstyle_config c, const trstyle_symbol *sym,
                                    trstyle_rgba tint, trstyle_resolved_layer *out);
const char *trstyle_mode_name(trstyle_mode m);
const char *trstyle_level_name(trstyle_level l);

/* Hierarchical opacity of a level (Tirol's choice, see README). */
double trstyle_level_opacity(trstyle_level l);

/* Adapter onto U10-4's renderer. Draws every layer with trsym_render at the
 * resolved size times the layer scale and composites source-over into an RGBA
 * canvas of the full symbol's size. `cov[i]` is layer i's placed coverage
 * (0..255) on the canvas, for hit testing and checks. */
typedef struct {
    int width, height, baseline, nlayers;
    unsigned char *rgba; /* width*height*4, non-premultiplied, row 0 at the top */
    unsigned char *cov[TRSTYLE_MAX_LAYERS];
    trstyle_resolved_layer layers[TRSTYLE_MAX_LAYERS];
    trstyle_mode mode;
} trstyle_canvas;

int trstyle_draw(const trstyle_symbol *sym, trstyle_config c, trstyle_rgba tint,
                 int backing, trstyle_canvas *out);
void trstyle_canvas_free(trstyle_canvas *c);

#endif
