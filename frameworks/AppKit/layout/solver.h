// U07: original incremental Cassowary solver (Badros, Borning, Stuckey 2001).
// Plain C so both the Objective-C layer and future Rust callers can use it.
// Single-threaded; a solver owns all its memory; no global state.
#ifndef TIROL_LAYOUT_SOLVER_H
#define TIROL_LAYOUT_SOLVER_H

#include <stddef.h>

// Fixed maxima (contracts: fixed sizes, report overflow).
#define TL_MAX_VARS 4096
#define TL_MAX_SYMBOLS 32768
#define TL_MAX_TERMS 64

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

#endif
