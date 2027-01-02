// U07-3: standalone Cassowary solver (Badros, Borning, Stuckey 2001).
// Started from U07's solver (worker/U07 c1519f9); a drop-in for U07's
// solver.{h,c}: every U07 declaration below is unchanged. Added: edit
// variables with suggest-value re-solved by the dual simplex, a strict
// lexicographic priority mode beside the weighted mode, pixel rounding to a
// backing scale, and leading/trailing to left/right mapping for RTL.
// Plain C99, no Objective-C or AppKit. Single-threaded; a solver owns all its
// memory; no global state.
#ifndef TIROL_LAYOUT_SOLVER_H
#define TIROL_LAYOUT_SOLVER_H

#include <stddef.h>

// Fixed maxima (contracts: fixed sizes, report overflow).
#define TL_MAX_VARS 4096
#define TL_MAX_SYMBOLS 32768
#define TL_MAX_TERMS 64
#define TL_MAX_LEVELS 64 // distinct strengths in lexicographic mode
#define TL_MAX_EDITS 256

enum tl_op { TL_LE = -1, TL_EQ = 0, TL_GE = 1 };

enum tl_status {
    TL_OK = 0,
    TL_UNSATISFIABLE = 1, // required constraint conflicts; solver unchanged
    TL_OVERFLOW = 2,      // a fixed maximum was exceeded; solver unchanged
    TL_NOMEM = 3,         // allocation failed; solver must be discarded
    TL_UNBOUNDED = 4,     // internal: objective unbounded; solver must be discarded
    TL_INVALID = 5,       // bad argument (unknown variable, NaN, bad strength)
};

// Strength of a non-required constraint. Anything >= TL_REQUIRED is required.
#define TL_REQUIRED 1.0e300

typedef struct tl_solver tl_solver;

typedef struct {
    int var;
    double coeff;
} tl_term;

tl_solver *tl_solver_new(void);
void tl_solver_free(tl_solver *s);

// Returns a new variable index >= 0, or -1 on overflow/no memory.
int tl_solver_new_var(tl_solver *s);

// Adds  sum(coeff*var) + constant  OP  0.  Returns enum tl_status.
// On TL_UNSATISFIABLE or TL_OVERFLOW the solver is exactly as before the call.
int tl_solver_add(tl_solver *s, const tl_term *terms, size_t n, double constant,
                  enum tl_op op, double strength);

// Current value of a variable (0 for variables in no constraint).
double tl_solver_value(const tl_solver *s, int var);

// Number of constraints currently in the solver.
size_t tl_solver_count(const tl_solver *s);

// ---- U07-3 additions --------------------------------------------------------

// Priority handling. TL_MODE_WEIGHTED (default, U07's behaviour): one
// objective, each violated constraint costs strength * error. TL_MODE_LEXICOGRAPHIC:
// strengths only order levels; no amount of error at a lower strength may buy
// any error at a higher one (strict priorities). Set before the first add;
// TL_INVALID otherwise.
enum tl_mode { TL_MODE_WEIGHTED = 0, TL_MODE_LEXICOGRAPHIC = 1 };
int tl_solver_set_mode(tl_solver *s, enum tl_mode mode);

// Edit variables. tl_solver_add_edit adds the constraint  var == value  at a
// non-required strength (TL_INVALID for required, or if var already has one;
// TL_OVERFLOW past TL_MAX_EDITS). tl_solver_suggest moves the edit's value
// and re-solves incrementally with the dual simplex (no rebuild).
// tl_solver_remove_edit drops the edit constraint (rebuilds the tableau).
int tl_solver_add_edit(tl_solver *s, int var, double strength, double value);
int tl_solver_suggest(tl_solver *s, int var, double value);
int tl_solver_remove_edit(tl_solver *s, int var);
int tl_solver_has_edit(const tl_solver *s, int var);

// Pixel rounding to the backing scale (1 = standard, 2 = Retina). Rounds half
// up: floor(v * scale + 0.5) / scale. tl_round_span rounds both edges of
// [lo, lo + len) and derives the length from them, so abutting spans stay
// abutting. TL_INVALID for a scale that is not finite and > 0 or a NaN input.
int tl_round_to_scale(double v, double scale, double *out);
int tl_round_span(double lo, double len, double scale, double *out_lo, double *out_len);

// Layout attributes over a view's four consecutive variables
// x (left), x+1 (top, y-down), x+2 (width), x+3 (height).
enum tl_attr {
    TL_ATTR_LEFT, TL_ATTR_RIGHT, TL_ATTR_TOP, TL_ATTR_BOTTOM,
    TL_ATTR_LEADING, TL_ATTR_TRAILING, TL_ATTR_WIDTH, TL_ATTR_HEIGHT,
    TL_ATTR_CENTER_X, TL_ATTR_CENTER_Y,
};
enum tl_direction { TL_LTR = 0, TL_RTL = 1 };

// Appends the terms of  k * attr(view)  to t (room for 2 terms needed) and
// returns how many were written, or 0 for an unknown attribute.
// Under LTR leading is left and trailing is right. Under RTL the horizontal
// axis is mirrored for leading/trailing: leading is -(right edge) and trailing
// is -(left edge), so "a.leading == b.leading + 20" puts a 20 points inside
// b's right edge and a positive constant always points toward trailing.
size_t tl_attr_terms(int x, enum tl_attr attr, enum tl_direction dir, double k, tl_term *t);

#endif
