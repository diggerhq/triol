// U07: original incremental Cassowary solver.
//
// Algorithm: "The Cassowary Linear Arithmetic Constraint Solving Algorithm",
// Badros, Borning and Stuckey, ACM TOCHI 8(4), 2001, in the restricted
// simplex form used by kiwi (BSD-3). Written for Tirol from the paper's
// description; no kiwi source was copied (see PROVENANCE.json).
//
// Tableau: each basic symbol owns a row  basic = constant + sum(c_i * s_i).
// External symbols (user variables) are unrestricted; slack, error and dummy
// symbols are >= 0. The objective row sums error symbols weighted by strength.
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
} constraint;

struct tl_solver {
    int nvars;
    int nsyms;                 // symbols in use; ids < nvars... are external
    unsigned char *type;       // [TL_MAX_SYMBOLS]
    int *row_of;               // [TL_MAX_SYMBOLS] index into rows or -1
    int *basic;                // [TL_MAX_SYMBOLS] basic symbol of each row
    row *rows;                 // [TL_MAX_SYMBOLS]
    int nrows;
    row objective;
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
    row_free(&s->objective);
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
    if (row_substitute(&s->objective, sym, with)) return -1;
    if (s->have_artificial && row_substitute(&s->artificial, sym, with)) return -1;
    return 0;
}

// ---- simplex ------------------------------------------------------------

static int entering_symbol(const tl_solver *s, const row *obj) {
    for (int i = 0; i < obj->n; i++)
        if (s->type[obj->cells[i].sym] != SYM_DUMMY && obj->cells[i].c < 0.0)
            return obj->cells[i].sym;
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

static int optimize(tl_solver *s, row *obj) {
    for (;;) {
        int entering = entering_symbol(s, obj);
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

// ---- adding constraints ---------------------------------------------------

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
            if (row_insert_sym(out, err, -k) || row_insert_sym(&s->objective, err, c->strength))
                return TL_NOMEM;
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
        if (row_insert_sym(out, plus, -1.0) || row_insert_sym(out, minus, 1.0) ||
            row_insert_sym(&s->objective, plus, c->strength) ||
            row_insert_sym(&s->objective, minus, c->strength))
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
    int e = optimize(s, &s->artificial);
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
    int j = row_find(&s->objective, art);
    if (j >= 0) row_remove_at(&s->objective, j);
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
    return optimize(s, &s->objective);
}

static int rebuild(tl_solver *s) {
    clear_tableau(s);
    for (size_t i = 0; i < s->ncons; i++) {
        int e = insert(s, &s->cons[i]);
        if (e) return e == TL_UNSATISFIABLE ? TL_UNBOUNDED : e; // was solvable before
    }
    return TL_OK;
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
