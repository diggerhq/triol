// U07-3: standalone incremental Cassowary solver. Starts from U07's original
// solver (worker/U07 c1519f9, see PROVENANCE.json) and adds edit variables
// with the dual simplex, a lexicographic priority mode, pixel rounding and
// RTL attribute mapping.
//
// Algorithm: "The Cassowary Linear Arithmetic Constraint Solving Algorithm",
// Badros, Borning and Stuckey, ACM TOCHI 8(4), 2001, in the restricted
// simplex form used by kiwi (BSD-3). Written for Tirol from the paper's
// description; no kiwi source was copied (see PROVENANCE.json).
//
// Tableau: each basic symbol owns a row  basic = constant + sum(c_i * s_i).
// External symbols (user variables) are unrestricted; slack, error and dummy
// symbols are >= 0. The objective is a vector of rows, one per priority
// level, compared lexicographically (level 0 first). Weighted mode uses a
// single level whose coefficients are the strengths (U07's behaviour);
// lexicographic mode has one level per distinct strength, coefficient 1.
//
// Edit variables (Cassowary section 3): an edit is a non-required
// constraint  var - value == 0  with error symbols plus/minus. Moving value
// by delta only shifts row constants; rows that become infeasible (a
// restricted basic symbol below zero) are repaired by the dual simplex,
// keeping the tableau optimal without a rebuild.
//
// Failure atomicity: every accepted constraint is kept in `cons`. When a new
// required constraint is unsatisfiable the tableau is rebuilt from `cons`,
// so a caller sees the solver exactly as before the failed call.
#include "solver.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

enum sym_type { SYM_INVALID = 0, SYM_EXTERNAL, SYM_SLACK, SYM_ERROR, SYM_DUMMY };

typedef struct {
    int sym;
    double c;
} cell;

typedef struct {
    double constant;
    int n, cap;
    cell *cells;
} row;

typedef struct {
    tl_term terms[TL_MAX_TERMS];
    size_t n;
    double constant;
    enum tl_op op;
    double strength;
    int marker, other;
    int edit_var; // >= 0 for an edit constraint
} constraint;

struct tl_solver {
    int nvars;
    int nsyms;                 // symbols in use; ids < nvars... are external
    unsigned char *type;       // [TL_MAX_SYMBOLS]
    int *row_of;               // [TL_MAX_SYMBOLS] index into rows or -1
    int *basic;                // [TL_MAX_SYMBOLS] basic symbol of each row
    row *rows;                 // [TL_MAX_SYMBOLS]
    int nrows;
    enum tl_mode mode;
    int nlev;
    double lev_strength[TL_MAX_LEVELS]; // descending
    row obj[TL_MAX_LEVELS];             // obj[0] is the highest priority
    row artificial;
    int have_artificial;
    constraint *cons;
    size_t ncons, capcons;
    int failed;                // TL_NOMEM / TL_UNBOUNDED poison
};

static int near_zero(double v) { return fabs(v) < 1.0e-8; }

// ---- rows -------------------------------------------------------------

static void row_free(row *r) {
    free(r->cells);
    memset(r, 0, sizeof *r);
}

static int row_find(const row *r, int sym) {
    for (int i = 0; i < r->n; i++)
        if (r->cells[i].sym == sym) return i;
    return -1;
}

static double row_coeff(const row *r, int sym) {
    int i = row_find(r, sym);
    return i < 0 ? 0.0 : r->cells[i].c;
}

static void row_remove_at(row *r, int i) {
    // keep insertion order: deterministic pivots on every host
    memmove(&r->cells[i], &r->cells[i + 1], (size_t)(r->n - i - 1) * sizeof(cell));
    r->n--;
}

static int row_insert_sym(row *r, int sym, double c) {
    int i = row_find(r, sym);
    if (i >= 0) {
        r->cells[i].c += c;
        if (near_zero(r->cells[i].c)) row_remove_at(r, i);
        return 0;
    }
    if (near_zero(c)) return 0;
    if (r->n == r->cap) {
        int cap = r->cap ? r->cap * 2 : 8;
        cell *p = realloc(r->cells, (size_t)cap * sizeof(cell));
        if (!p) return -1;
        r->cells = p;
        r->cap = cap;
    }
    r->cells[r->n].sym = sym;
    r->cells[r->n].c = c;
    r->n++;
    return 0;
}

static int row_insert_row(row *r, const row *o, double c) {
    r->constant += o->constant * c;
    for (int i = 0; i < o->n; i++)
        if (row_insert_sym(r, o->cells[i].sym, o->cells[i].c * c)) return -1;
    return 0;
}

static int row_copy(row *dst, const row *src) {
    memset(dst, 0, sizeof *dst);
    dst->constant = src->constant;
    if (!src->n) return 0;
    dst->cells = malloc((size_t)src->n * sizeof(cell));
    if (!dst->cells) return -1;
    memcpy(dst->cells, src->cells, (size_t)src->n * sizeof(cell));
    dst->n = dst->cap = src->n;
    return 0;
}

static void row_reverse(row *r) {
    r->constant = -r->constant;
    for (int i = 0; i < r->n; i++) r->cells[i].c = -r->cells[i].c;
}

// Solve  0 = r  for sym:  sym = -r/c  (sym removed from the row).
static void row_solve_for(row *r, int sym) {
    int i = row_find(r, sym);
    double k = -1.0 / r->cells[i].c;
    row_remove_at(r, i);
    r->constant *= k;
    for (int j = 0; j < r->n; j++) r->cells[j].c *= k;
}

// r is  lhs = ...; re-express it as  rhs = ...
static int row_solve_for2(row *r, int lhs, int rhs) {
    if (row_insert_sym(r, lhs, -1.0)) return -1;
    row_solve_for(r, rhs);
    return 0;
}

static int row_substitute(row *r, int sym, const row *with) {
    int i = row_find(r, sym);
    if (i < 0) return 0;
    double c = r->cells[i].c;
    row_remove_at(r, i);
    return row_insert_row(r, with, c);
}

// ---- solver state -------------------------------------------------------

tl_solver *tl_solver_new(void) {
    tl_solver *s = calloc(1, sizeof *s);
    if (!s) return NULL;
    s->type = calloc(TL_MAX_SYMBOLS, 1);
    s->row_of = malloc(TL_MAX_SYMBOLS * sizeof(int));
    s->basic = malloc(TL_MAX_SYMBOLS * sizeof(int));
    s->rows = calloc(TL_MAX_SYMBOLS, sizeof(row));
    if (!s->type || !s->row_of || !s->basic || !s->rows) {
        tl_solver_free(s);
        return NULL;
    }
    for (int i = 0; i < TL_MAX_SYMBOLS; i++) s->row_of[i] = -1;
    s->nsyms = TL_MAX_VARS; // ids [0, TL_MAX_VARS) are reserved for externals
    return s;
}

static void clear_tableau(tl_solver *s) {
    for (int i = 0; i < s->nrows; i++) {
        s->row_of[s->basic[i]] = -1;
        row_free(&s->rows[i]);
    }
    s->nrows = 0;
    for (int k = 0; k < s->nlev; k++) row_free(&s->obj[k]);
    s->nlev = 0;
    row_free(&s->artificial);
    s->have_artificial = 0;
    memset(s->type + TL_MAX_VARS, 0, TL_MAX_SYMBOLS - TL_MAX_VARS);
    s->nsyms = TL_MAX_VARS;
}

void tl_solver_free(tl_solver *s) {
    if (!s) return;
    if (s->rows && s->row_of && s->type) clear_tableau(s);
    free(s->type);
    free(s->row_of);
    free(s->basic);
    free(s->rows);
    free(s->cons);
    free(s);
}

int tl_solver_new_var(tl_solver *s) {
    if (s->nvars >= TL_MAX_VARS) return -1;
    s->type[s->nvars] = SYM_EXTERNAL;
    return s->nvars++;
}

size_t tl_solver_count(const tl_solver *s) { return s->ncons; }

double tl_solver_value(const tl_solver *s, int var) {
    if (var < 0 || var >= s->nvars) return 0.0;
    int r = s->row_of[var];
    return r < 0 ? 0.0 : s->rows[r].constant;
}

static int new_sym(tl_solver *s, enum sym_type t) {
    if (s->nsyms >= TL_MAX_SYMBOLS) return -1;
    s->type[s->nsyms] = (unsigned char)t;
    return s->nsyms++;
}

static int put_row(tl_solver *s, int basic, row *r) {
    int i = s->nrows++;
    s->rows[i] = *r;
    memset(r, 0, sizeof *r);
    s->basic[i] = basic;
    s->row_of[basic] = i;
    return i;
}

// Detach the row of `basic` into *out (swap-remove).
static void take_row(tl_solver *s, int basic, row *out) {
    int i = s->row_of[basic];
    *out = s->rows[i];
    s->row_of[basic] = -1;
    int last = --s->nrows;
    if (i != last) {
        s->rows[i] = s->rows[last];
        s->basic[i] = s->basic[last];
        s->row_of[s->basic[i]] = i;
    }
    memset(&s->rows[last], 0, sizeof(row));
}

static int substitute(tl_solver *s, int sym, const row *with) {
    for (int i = 0; i < s->nrows; i++) {
        if (row_substitute(&s->rows[i], sym, with)) return -1;
    }
    for (int k = 0; k < s->nlev; k++)
        if (row_substitute(&s->obj[k], sym, with)) return -1;
    if (s->have_artificial && row_substitute(&s->artificial, sym, with)) return -1;
    return 0;
}

// ---- simplex ------------------------------------------------------------

// Sign of the first non-zero coefficient of sym over levels 0..n-1.
static int lex_sign(const row *obj, int n, int sym) {
    for (int k = 0; k < n; k++) {
        double c = row_coeff(&obj[k], sym);
        if (!near_zero(c)) return c < 0.0 ? -1 : 1;
    }
    return 0;
}

// First symbol (levels in order, cells in insertion order) whose objective
// coefficient vector is lexicographically negative.
static int entering_symbol(const tl_solver *s, const row *obj, int n) {
    for (int k = 0; k < n; k++)
        for (int i = 0; i < obj[k].n; i++) {
            int sym = obj[k].cells[i].sym;
            if (s->type[sym] != SYM_DUMMY && lex_sign(obj, n, sym) < 0) return sym;
        }
    return -1;
}

static int leaving_symbol(const tl_solver *s, int entering) {
    double best = INFINITY;
    int found = -1;
    for (int i = 0; i < s->nrows; i++) {
        if (s->type[s->basic[i]] == SYM_EXTERNAL) continue;
        double c = row_coeff(&s->rows[i], entering);
        if (c < 0.0) {
            double ratio = -s->rows[i].constant / c;
            if (ratio < best) {
                best = ratio;
                found = s->basic[i];
            }
        }
    }
    return found;
}

static int optimize(tl_solver *s, row *obj, int nobj) {
    for (;;) {
        int entering = entering_symbol(s, obj, nobj);
        if (entering < 0) return TL_OK;
        int leaving = leaving_symbol(s, entering);
        if (leaving < 0) return TL_UNBOUNDED;
        row r;
        take_row(s, leaving, &r);
        if (row_solve_for2(&r, leaving, entering) || substitute(s, entering, &r)) {
            row_free(&r);
            return TL_NOMEM;
        }
        put_row(s, entering, &r);
    }
}

// Dual simplex: while a restricted basic symbol is negative, pivot it out for
// the non-dummy symbol of its row with positive coefficient c minimising
// obj(sym)/c (compared lexicographically), which keeps the objective optimal.
static int dual_entering(const tl_solver *s, const row *r) {
    int best = -1;
    double bc = 0.0;
    for (int i = 0; i < r->n; i++) {
        int sym = r->cells[i].sym;
        double c = r->cells[i].c;
        if (c <= 0.0 || s->type[sym] == SYM_DUMMY) continue;
        if (best < 0) {
            best = sym;
            bc = c;
            continue;
        }
        for (int k = 0; k < s->nlev; k++) {
            double a = row_coeff(&s->obj[k], sym) / c, b = row_coeff(&s->obj[k], best) / bc;
            if (fabs(a - b) <= 1.0e-8 * (1.0 + fabs(a) + fabs(b))) continue;
            if (a < b) {
                best = sym;
                bc = c;
            }
            break;
        }
    }
    return best;
}

static int dual_optimize(tl_solver *s) {
    for (;;) {
        int leaving = -1;
        for (int i = 0; i < s->nrows; i++) {
            int b = s->basic[i];
            if (s->type[b] != SYM_EXTERNAL && s->rows[i].constant < 0.0 &&
                !near_zero(s->rows[i].constant)) {
                leaving = b;
                break;
            }
        }
        if (leaving < 0) return TL_OK;
        int entering = dual_entering(s, &s->rows[s->row_of[leaving]]);
        if (entering < 0) return TL_UNBOUNDED; // dual infeasible: cannot happen for a solvable system
        row r;
        take_row(s, leaving, &r);
        if (row_solve_for2(&r, leaving, entering) || substitute(s, entering, &r)) {
            row_free(&r);
            return TL_NOMEM;
        }
        put_row(s, entering, &r);
    }
}

// ---- adding constraints ---------------------------------------------------

// Objective level for a non-required strength; creates it in lexicographic
// mode. Returns the level or -1 past TL_MAX_LEVELS.
static int level_for(tl_solver *s, double strength, double *coeff) {
    if (s->mode == TL_MODE_WEIGHTED) {
        if (!s->nlev) s->nlev = 1;
        *coeff = strength;
        return 0;
    }
    *coeff = 1.0;
    int k = 0;
    while (k < s->nlev && s->lev_strength[k] > strength) k++;
    if (k < s->nlev && s->lev_strength[k] == strength) return k;
    if (s->nlev == TL_MAX_LEVELS) return -1;
    memmove(&s->obj[k + 1], &s->obj[k], (size_t)(s->nlev - k) * sizeof(row));
    memmove(&s->lev_strength[k + 1], &s->lev_strength[k], (size_t)(s->nlev - k) * sizeof(double));
    memset(&s->obj[k], 0, sizeof(row));
    s->lev_strength[k] = strength;
    s->nlev++;
    return k;
}

static int create_row(tl_solver *s, constraint *c, row *out) {
    memset(out, 0, sizeof *out);
    out->constant = c->constant;
    for (size_t i = 0; i < c->n; i++) {
        int v = c->terms[i].var;
        int ri = s->row_of[v];
        int e = ri >= 0 ? row_insert_row(out, &s->rows[ri], c->terms[i].coeff)
                        : row_insert_sym(out, v, c->terms[i].coeff);
        if (e) return TL_NOMEM;
    }
    int required = c->strength >= TL_REQUIRED;
    c->marker = c->other = -1;
    if (c->op != TL_EQ) {
        double k = c->op == TL_LE ? 1.0 : -1.0;
        int slack = new_sym(s, SYM_SLACK);
        if (slack < 0) return TL_OVERFLOW;
        c->marker = slack;
        if (row_insert_sym(out, slack, k)) return TL_NOMEM;
        if (!required) {
            int err = new_sym(s, SYM_ERROR);
            if (err < 0) return TL_OVERFLOW;
            c->other = err;
            double w;
            int lv = level_for(s, c->strength, &w);
            if (lv < 0) return TL_OVERFLOW;
            if (row_insert_sym(out, err, -k) || row_insert_sym(&s->obj[lv], err, w)) return TL_NOMEM;
        }
    } else if (required) {
        int dummy = new_sym(s, SYM_DUMMY);
        if (dummy < 0) return TL_OVERFLOW;
        c->marker = dummy;
        if (row_insert_sym(out, dummy, 1.0)) return TL_NOMEM;
    } else {
        int plus = new_sym(s, SYM_ERROR), minus = new_sym(s, SYM_ERROR);
        if (plus < 0 || minus < 0) return TL_OVERFLOW;
        c->marker = plus;
        c->other = minus;
        double w;
        int lv = level_for(s, c->strength, &w);
        if (lv < 0) return TL_OVERFLOW;
        if (row_insert_sym(out, plus, -1.0) || row_insert_sym(out, minus, 1.0) ||
            row_insert_sym(&s->obj[lv], plus, w) || row_insert_sym(&s->obj[lv], minus, w))
            return TL_NOMEM;
    }
    if (out->constant < 0.0) row_reverse(out);
    return TL_OK;
}

static int choose_subject(const tl_solver *s, const row *r, const constraint *c) {
    for (int i = 0; i < r->n; i++)
        if (s->type[r->cells[i].sym] == SYM_EXTERNAL) return r->cells[i].sym;
    int tags[2] = {c->marker, c->other};
    for (int k = 0; k < 2; k++) {
        int t = tags[k];
        if (t < 0) continue;
        if ((s->type[t] == SYM_SLACK || s->type[t] == SYM_ERROR) && row_coeff(r, t) < 0.0) return t;
    }
    return -1;
}

static int all_dummies(const tl_solver *s, const row *r) {
    for (int i = 0; i < r->n; i++)
        if (s->type[r->cells[i].sym] != SYM_DUMMY) return 0;
    return 1;
}

static int any_pivotable(const tl_solver *s, const row *r) {
    for (int i = 0; i < r->n; i++) {
        int t = s->type[r->cells[i].sym];
        if (t == SYM_SLACK || t == SYM_ERROR) return r->cells[i].sym;
    }
    return -1;
}

// Phase one for a row with no usable subject. Returns TL_OK, TL_UNSATISFIABLE
// or a fatal status.
static int add_with_artificial(tl_solver *s, row *r) {
    int art = new_sym(s, SYM_SLACK);
    if (art < 0) return TL_OVERFLOW;
    row copy;
    if (row_copy(&copy, r) || row_copy(&s->artificial, r)) return TL_NOMEM;
    put_row(s, art, &copy);
    s->have_artificial = 1;
    int e = optimize(s, &s->artificial, 1);
    int ok = near_zero(s->artificial.constant);
    row_free(&s->artificial);
    s->have_artificial = 0;
    if (e) return e;
    if (s->row_of[art] >= 0) {
        row ar;
        take_row(s, art, &ar);
        if (ar.n == 0) {
            row_free(&ar);
            return ok ? TL_OK : TL_UNSATISFIABLE;
        }
        int entering = any_pivotable(s, &ar);
        if (entering < 0) {
            row_free(&ar);
            return TL_UNSATISFIABLE;
        }
        if (row_solve_for2(&ar, art, entering) || substitute(s, entering, &ar)) {
            row_free(&ar);
            return TL_NOMEM;
        }
        put_row(s, entering, &ar);
    }
    for (int i = 0; i < s->nrows; i++) {
        int j = row_find(&s->rows[i], art);
        if (j >= 0) row_remove_at(&s->rows[i], j);
    }
    for (int k = 0; k < s->nlev; k++) {
        int j = row_find(&s->obj[k], art);
        if (j >= 0) row_remove_at(&s->obj[k], j);
    }
    return ok ? TL_OK : TL_UNSATISFIABLE;
}

static int insert(tl_solver *s, constraint *c) {
    row r;
    int e = create_row(s, c, &r);
    if (e) {
        row_free(&r);
        return e;
    }
    int subject = choose_subject(s, &r, c);
    if (subject < 0 && all_dummies(s, &r)) {
        if (!near_zero(r.constant)) {
            row_free(&r);
            return TL_UNSATISFIABLE;
        }
        subject = c->marker;
    }
    if (subject < 0) {
        e = add_with_artificial(s, &r);
        row_free(&r);
        if (e) return e;
    } else {
        row_solve_for(&r, subject);
        if (substitute(s, subject, &r)) {
            row_free(&r);
            return TL_NOMEM;
        }
        put_row(s, subject, &r);
    }
    return optimize(s, s->obj, s->nlev);
}

static int rebuild(tl_solver *s) {
    clear_tableau(s);
    for (size_t i = 0; i < s->ncons; i++) {
        int e = insert(s, &s->cons[i]);
        if (e) return e == TL_UNSATISFIABLE ? TL_UNBOUNDED : e; // was solvable before
    }
    return TL_OK;
}

static int append(tl_solver *s, const tl_term *terms, size_t n, double constant, enum tl_op op,
                  double strength, int edit_var) {
    if (s->ncons == s->capcons) {
        size_t cap = s->capcons ? s->capcons * 2 : 16;
        constraint *p = realloc(s->cons, cap * sizeof *p);
        if (!p) return TL_NOMEM;
        s->cons = p;
        s->capcons = cap;
    }
    constraint *c = &s->cons[s->ncons];
    memset(c, 0, sizeof *c);
    memcpy(c->terms, terms, n * sizeof *terms);
    c->n = n;
    c->constant = constant;
    c->op = op;
    c->strength = strength >= TL_REQUIRED ? TL_REQUIRED : strength;
    c->edit_var = edit_var;
    int e = insert(s, c);
    if (e == TL_OK) {
        s->ncons++;
        return TL_OK;
    }
    if (e == TL_UNSATISFIABLE || e == TL_OVERFLOW) {
        int r = rebuild(s); // restore the pre-call tableau
        if (r) {
            s->failed = r;
            return r;
        }
        return e;
    }
    s->failed = e;
    return e;
}

int tl_solver_add(tl_solver *s, const tl_term *terms, size_t n, double constant,
                  enum tl_op op, double strength) {
    if (s->failed) return s->failed;
    if (n > TL_MAX_TERMS) return TL_OVERFLOW;
    if (!isfinite(constant) || !(strength > 0.0) || (op != TL_LE && op != TL_EQ && op != TL_GE))
        return TL_INVALID;
    for (size_t i = 0; i < n; i++)
        if (terms[i].var < 0 || terms[i].var >= s->nvars || !isfinite(terms[i].coeff))
            return TL_INVALID;
    return append(s, terms, n, constant, op, strength, -1);
}

// ---- U07-3: mode, edit variables ---------------------------------------------

int tl_solver_set_mode(tl_solver *s, enum tl_mode mode) {
    if (s->ncons || (mode != TL_MODE_WEIGHTED && mode != TL_MODE_LEXICOGRAPHIC)) return TL_INVALID;
    s->mode = mode;
    return TL_OK;
}

static constraint *edit_of(const tl_solver *s, int var) {
    for (size_t i = 0; i < s->ncons; i++)
        if (s->cons[i].edit_var == var) return &s->cons[i];
    return NULL;
}

int tl_solver_has_edit(const tl_solver *s, int var) { return var >= 0 && edit_of(s, var) != NULL; }

int tl_solver_add_edit(tl_solver *s, int var, double strength, double value) {
    if (s->failed) return s->failed;
    if (var < 0 || var >= s->nvars || !(strength > 0.0) || strength >= TL_REQUIRED || !isfinite(value) ||
        edit_of(s, var))
        return TL_INVALID;
    size_t nedit = 0;
    for (size_t i = 0; i < s->ncons; i++) nedit += s->cons[i].edit_var >= 0;
    if (nedit >= TL_MAX_EDITS) return TL_OVERFLOW;
    tl_term t = {var, 1.0};
    return append(s, &t, 1, -value, TL_EQ, strength, var);
}

int tl_solver_suggest(tl_solver *s, int var, double value) {
    if (s->failed) return s->failed;
    if (var < 0 || !isfinite(value)) return TL_INVALID;
    constraint *c = edit_of(s, var);
    if (!c) return TL_INVALID;
    // The edit row was built from  var - old - plus + minus = 0. With
    // value = old + delta, plus_new = plus_old - delta gives the same system.
    double delta = value - (-c->constant);
    c->constant = -value;
    int plus = c->marker, minus = c->other;
    if (s->row_of[plus] >= 0) {
        s->rows[s->row_of[plus]].constant -= delta;
    } else if (s->row_of[minus] >= 0) {
        s->rows[s->row_of[minus]].constant += delta;
    } else {
        for (int i = 0; i < s->nrows; i++) {
            double k = row_coeff(&s->rows[i], plus);
            if (k != 0.0) s->rows[i].constant += k * delta;
        }
    }
#ifdef TL_MUTATE_SKIP_DUAL
    if (s->nrows < 0) return dual_optimize(s); // never: keeps the function referenced
    return TL_OK; // negative control: stale solution after suggest
#else
    int e = dual_optimize(s);
    if (e) s->failed = e;
    return e;
#endif
}

int tl_solver_remove_edit(tl_solver *s, int var) {
    if (s->failed) return s->failed;
    constraint *c = var >= 0 ? edit_of(s, var) : NULL;
    if (!c) return TL_INVALID;
    size_t i = (size_t)(c - s->cons);
    memmove(&s->cons[i], &s->cons[i + 1], (s->ncons - i - 1) * sizeof *c);
    s->ncons--;
    int e = rebuild(s);
    if (e) s->failed = e;
    return e;
}

// ---- U07-3: pixel rounding and RTL mapping -----------------------------------

int tl_round_to_scale(double v, double scale, double *out) {
    if (!isfinite(scale) || !(scale > 0.0) || isnan(v)) return TL_INVALID;
    *out = floor(v * scale + 0.5) / scale;
    return TL_OK;
}

int tl_round_span(double lo, double len, double scale, double *out_lo, double *out_len) {
    double a, b;
    if (tl_round_to_scale(lo, scale, &a) || tl_round_to_scale(lo + len, scale, &b)) return TL_INVALID;
    *out_lo = a;
    *out_len = b - a;
    return TL_OK;
}

size_t tl_attr_terms(int x, enum tl_attr attr, enum tl_direction dir, double k, tl_term *t) {
    int y = x + 1, w = x + 2, h = x + 3;
    if (dir == TL_RTL && (attr == TL_ATTR_LEADING || attr == TL_ATTR_TRAILING)) {
#ifdef TL_MUTATE_RTL_LEADING_LEFT
        if (attr == TL_ATTR_LEADING) { // negative control: leading stays left under RTL
            t[0] = (tl_term){x, k};
            return 1;
        }
#endif
        // mirrored axis: leading = -(x + w), trailing = -x
        if (attr == TL_ATTR_LEADING) {
            t[0] = (tl_term){x, -k};
            t[1] = (tl_term){w, -k};
            return 2;
        }
        t[0] = (tl_term){x, -k};
        return 1;
    }
    switch (attr) {
    case TL_ATTR_LEFT: case TL_ATTR_LEADING:
        t[0] = (tl_term){x, k};
        return 1;
    case TL_ATTR_RIGHT: case TL_ATTR_TRAILING:
        t[0] = (tl_term){x, k};
        t[1] = (tl_term){w, k};
        return 2;
    case TL_ATTR_TOP:
        t[0] = (tl_term){y, k};
        return 1;
    case TL_ATTR_BOTTOM:
        t[0] = (tl_term){y, k};
        t[1] = (tl_term){h, k};
        return 2;
    case TL_ATTR_CENTER_X:
        t[0] = (tl_term){x, k};
        t[1] = (tl_term){w, k * 0.5};
        return 2;
    case TL_ATTR_CENTER_Y:
        t[0] = (tl_term){y, k};
        t[1] = (tl_term){h, k * 0.5};
        return 2;
    case TL_ATTR_WIDTH:
        t[0] = (tl_term){w, k};
        return 1;
    case TL_ATTR_HEIGHT:
        t[0] = (tl_term){h, k};
        return 1;
    }
    return 0;
}
