/* U10-4-3 resolver: text style sizing, configuration combining and per-layer
 * colour, opacity and transform. Original code (Apache-2.0). */
#include "trstyle.h"

#include <string.h>

/* macOS built-in text styles, from Apple's Human Interface Guidelines
 * (Typography, "macOS built-in text styles"): size in points and weight. */
static const struct { const char *name; double pt; trsym_weight w; } text_styles[TRSTYLE_NSTYLES] = {
    [TRSTYLE_LARGE_TITLE] = {"largeTitle", 26, TRSYM_REGULAR},
    [TRSTYLE_TITLE1] = {"title1", 22, TRSYM_REGULAR},
    [TRSTYLE_TITLE2] = {"title2", 17, TRSYM_REGULAR},
    [TRSTYLE_TITLE3] = {"title3", 15, TRSYM_REGULAR},
    [TRSTYLE_HEADLINE] = {"headline", 13, TRSYM_BOLD},
    [TRSTYLE_SUBHEADLINE] = {"subheadline", 11, TRSYM_REGULAR},
    [TRSTYLE_BODY] = {"body", 13, TRSYM_REGULAR},
    [TRSTYLE_CALLOUT] = {"callout", 12, TRSYM_REGULAR},
    [TRSTYLE_FOOTNOTE] = {"footnote", 10, TRSYM_REGULAR},
    [TRSTYLE_CAPTION1] = {"caption1", 10, TRSYM_REGULAR},
    [TRSTYLE_CAPTION2] = {"caption2", 10, TRSYM_MEDIUM},
};

double trstyle_text_point_size(trstyle_text_style s) {
    return (unsigned)s < TRSTYLE_NSTYLES ? text_styles[s].pt : TRSYM_DEFAULT_POINT_SIZE;
}
trsym_weight trstyle_text_weight(trstyle_text_style s) {
    return (unsigned)s < TRSTYLE_NSTYLES ? text_styles[s].w : TRSYM_REGULAR;
}
const char *trstyle_text_name(trstyle_text_style s) {
    return (unsigned)s < TRSTYLE_NSTYLES ? text_styles[s].name : "?";
}

/* ---- factories ------------------------------------------------------ */

trstyle_config trstyle_from_size(trsym_config size) {
    trstyle_config c;
    memset(&c, 0, sizeof c);
    c.size = size;
    return c;
}

trstyle_config trstyle_text(trstyle_text_style s) {
    trstyle_config c = trstyle_from_size((trsym_config){0, 0, TRSYM_REGULAR, TRSYM_SCALE_DEFAULT});
    c.set = TRSTYLE_HAS_TEXT_STYLE;
    c.text_style = s;
    return c;
}

trstyle_config trstyle_text_scale(trstyle_text_style s, int scale) {
    trstyle_config c = trstyle_text(s);
    c.size = trsym_config_scale(scale);
    return c;
}

trstyle_config trstyle_hierarchical(trstyle_rgba color) {
    trstyle_config c = trstyle_from_size((trsym_config){0, 0, TRSYM_REGULAR, TRSYM_SCALE_DEFAULT});
    c.set = TRSTYLE_HAS_RENDERING;
    c.mode = TRSTYLE_HIERARCHICAL;
    c.ncolors = 1;
    c.colors[0] = color;
    return c;
}

trstyle_config trstyle_palette(const trstyle_rgba *colors, int n) {
    trstyle_config c = trstyle_from_size((trsym_config){0, 0, TRSYM_REGULAR, TRSYM_SCALE_DEFAULT});
    c.set = TRSTYLE_HAS_RENDERING;
    c.mode = TRSTYLE_PALETTE;
    if (n < 0) n = 0;
    if (n > TRSTYLE_MAX_COLORS) n = TRSTYLE_MAX_COLORS;
    for (int i = 0; i < n; i++) c.colors[i] = colors[i];
    c.ncolors = n;
    return c;
}

trstyle_config trstyle_preferring(trstyle_mode m) {
    trstyle_config c = trstyle_from_size((trsym_config){0, 0, TRSYM_REGULAR, TRSYM_SCALE_DEFAULT});
    c.set = TRSTYLE_HAS_RENDERING;
    c.mode = m;
    return c;
}

/* ---- combining ------------------------------------------------------ */

trstyle_config trstyle_apply(trstyle_config base, trstyle_config a) {
    trstyle_config r = base;
    trsym_config bs = base.size;
    if (a.set & TRSTYLE_HAS_TEXT_STYLE) {
        /* The text style supplies point size and weight. */
#ifndef TRSTYLE_FAULT_STALE_POINT_SIZE
        bs.set &= ~(unsigned)(TRSYM_HAS_POINT_SIZE | TRSYM_HAS_WEIGHT);
#endif
        r.set |= TRSTYLE_HAS_TEXT_STYLE;
        r.text_style = a.text_style;
    }
    if (a.size.set & TRSYM_HAS_POINT_SIZE) r.set &= ~(unsigned)TRSTYLE_HAS_TEXT_STYLE;
    r.size = trsym_config_apply(bs, a.size);
    if (a.set & TRSTYLE_HAS_RENDERING) {
        r.set |= TRSTYLE_HAS_RENDERING;
        r.mode = a.mode;
        r.ncolors = a.ncolors;
        memcpy(r.colors, a.colors, sizeof r.colors);
    }
    return r;
}

trsym_config trstyle_resolve_size(trstyle_config c) {
    trsym_config s = c.size;
    if ((c.set & TRSTYLE_HAS_TEXT_STYLE) && !(s.set & TRSYM_HAS_POINT_SIZE)) {
        s.point_size = trstyle_text_point_size(c.text_style);
        s.set |= TRSYM_HAS_POINT_SIZE;
        if (!(s.set & TRSYM_HAS_WEIGHT)) {
            s.weight = trstyle_text_weight(c.text_style);
            s.set |= TRSYM_HAS_WEIGHT;
        }
    }
    return trsym_config_resolve(s);
}

/* ---- layers --------------------------------------------------------- */

/* Tirol's choice: primary full, each level below half the one above. */
static const double level_opacity[TRSTYLE_NLEVELS] = {1.0, 0.5, 0.25};

double trstyle_level_opacity(trstyle_level l) {
    return (unsigned)l < TRSTYLE_NLEVELS ? level_opacity[l] : 1.0;
}

const char *trstyle_mode_name(trstyle_mode m) {
    static const char *names[] = {"monochrome", "hierarchical", "palette", "multicolor"};
    return (unsigned)m < 4 ? names[m] : "?";
}

const char *trstyle_level_name(trstyle_level l) {
    static const char *names[] = {"primary", "secondary", "tertiary"};
    return (unsigned)l < TRSTYLE_NLEVELS ? names[l] : "?";
}

trstyle_mode trstyle_resolve_layers(trstyle_config c, const trstyle_symbol *sym,
                                    trstyle_rgba tint, trstyle_resolved_layer *out) {
    trstyle_mode mode = (c.set & TRSTYLE_HAS_RENDERING) ? c.mode : TRSTYLE_MONOCHROME;
    if (mode == TRSTYLE_MULTICOLOR && !sym->multicolor) mode = TRSTYLE_MONOCHROME;
    if (mode == TRSTYLE_PALETTE && c.ncolors < 1) mode = TRSTYLE_MONOCHROME;
    for (int i = 0; i < sym->nlayers; i++) {
        const trstyle_layer *L = &sym->layers[i];
        trstyle_resolved_layer *o = &out[i];
        o->level = L->level;
        o->t = L->t;
        o->color = tint;
        o->opacity = 1.0;
        switch (mode) {
        case TRSTYLE_HIERARCHICAL: {
            if (c.ncolors > 0) o->color = c.colors[0];
#ifdef TRSTYLE_FAULT_HIER_INDEX
            int lv = i; /* treats drawing order as the hierarchy */
            o->opacity = trstyle_level_opacity((trstyle_level)(lv < TRSTYLE_NLEVELS ? lv : TRSTYLE_TERTIARY));
#else
            o->opacity = trstyle_level_opacity(L->level);
#endif
            break;
        }
        case TRSTYLE_PALETTE: {
            int k = (int)L->level;
#ifdef TRSTYLE_FAULT_PALETTE_SWAP
            k = TRSTYLE_NLEVELS - 1 - k; /* palette applied in reverse order */
#endif
            /* Fewer colours than levels: the last colour repeats. */
            o->color = c.colors[k < c.ncolors ? k : c.ncolors - 1];
            break;
        }
        case TRSTYLE_MULTICOLOR:
            if (L->mc == TRSTYLE_MC_FIXED) o->color = L->mc_color;
            break;
        case TRSTYLE_MONOCHROME:
        default:
            break;
        }
    }
    return mode;
}

/* ---- layered symbol table (Tirol's own compositions of U10-4 glyphs) ---
 * Drawing order deliberately differs from hierarchy order, so a resolver that
 * reads the level from the position fails the vectors. */

static const trstyle_symbol symbols[] = {
    {"tirol.checkmark.circle.square", 3, 1, {
        {"square.fill", TRSTYLE_TERTIARY, TRSTYLE_MC_FIXED, 0x2e9e4fffu, {1.0, 0, 0}},
        {"checkmark", TRSTYLE_PRIMARY, TRSTYLE_MC_FIXED, 0xffffffffu, {0.45, 0, 0}},
        {"circle", TRSTYLE_SECONDARY, TRSTYLE_MC_TINT, 0, {0.8, 0, 0}},
    }},
    {"tirol.plus.circle", 2, 0, {
        {"circle", TRSTYLE_SECONDARY, TRSTYLE_MC_NONE, 0, {1.0, 0, 0}},
        {"plus", TRSTYLE_PRIMARY, TRSTYLE_MC_NONE, 0, {0.5, 0, 0}},
    }},
    {"tirol.xmark.badge", 2, 1, {
        {"xmark", TRSTYLE_PRIMARY, TRSTYLE_MC_NONE, 0, {0.75, -0.0625, 0.0625}},
        {"circle.fill", TRSTYLE_SECONDARY, TRSTYLE_MC_FIXED, 0xd93025ffu, {0.375, 0.3125, -0.3125}},
    }},
};

const trstyle_symbol *trstyle_symbol_lookup(const char *name) {
    if (!name) return NULL;
    for (size_t i = 0; i < sizeof symbols / sizeof symbols[0]; i++)
        if (!strcmp(symbols[i].name, name)) return &symbols[i];
    return NULL;
}
