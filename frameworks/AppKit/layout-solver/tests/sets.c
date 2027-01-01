// U07-3 frozen systems: U07's 13 constraint sets (worker/U07 c1519f9,
// tests/layout.m) re-expressed in plain C over the solver API, emitting the
// same constraints in the same order as U07's Layout.m (root, autoresizing
// translation, stack views, user constraints in activation order, intrinsic
// size). No Objective-C.
//
// Output (compared with tests/expected.txt by check.sh):
//   FRAME <mode> <dir> <case> <view> x y w h    frozen layout (frame in superview coords)
//   SIZE  <mode> <dir> <case> <what> w h
//   BROKEN <mode> <dir> <case> <names>
//   RESIZE <mode> <dir> <case> steps=50 incremental=full
//   STEP <mode> <case> <k> <W>x<H> <view> x y w h       named resize steps
//   ROUND <scale> <case> <k> <view> x y w h             rounded frames
//   MIRROR <mode> <case> ok                             RTL mirrors LTR
// Any failed check prints "FAIL ..." on stderr and exits 1.
#include "solver.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAXV 16
#define PRI_REQUIRED 1000.0
#define STEPS 50

enum root_kind { ROOT_REQUIRED, ROOT_STRENGTH, ROOT_EDIT };

typedef struct {
    tl_solver *s;
    enum tl_direction dir;
    int n;
    const char *name[MAXV];
    int var[MAXV], parent[MAXV], flipped[MAXV], print[MAXV];
    int out_size; // case reports the root size (SIZE) instead of frames
    const char *broken[8];
    int nbroken;
} L;

static int fails;
static void fail(const char *fmt, const char *a, const char *b, int k) {
    fprintf(stderr, "FAIL ");
    fprintf(stderr, fmt, a, b, k);
    fputc('\n', stderr);
    fails++;
}

static double strength(double p) { return p >= PRI_REQUIRED ? TL_REQUIRED : pow(2.0, p / 50.0); }

static void must(int st, const char *what) {
    if (st != TL_OK) {
        fprintf(stderr, "FAIL solver status %d at %s\n", st, what);
        exit(1);
    }
}

static int view(L *l, const char *name, int parent, int flipped, int print) {
    int i = l->n++;
    l->name[i] = name;
    l->parent[i] = parent;
    l->flipped[i] = flipped;
    l->print[i] = print;
    l->var[i] = tl_solver_new_var(l->s);
    for (int k = 1; k < 4; k++) tl_solver_new_var(l->s);
    return i;
}

// v1.a1 OP m * v2.a2 + c  at priority p (v2 < 0: no second item).
static int rel(L *l, int v1, enum tl_attr a1, enum tl_op op, int v2, enum tl_attr a2, double m, double c,
               double p) {
    tl_term t[4];
    size_t n = tl_attr_terms(l->var[v1], a1, l->dir, 1.0, t);
    if (v2 >= 0) n += tl_attr_terms(l->var[v2], a2, l->dir, -m, t + n);
    return tl_solver_add(l->s, t, n, -c, op, strength(p));
}
#define R(...) must(rel(__VA_ARGS__), #__VA_ARGS__)
#define NONE -1, TL_ATTR_WIDTH, 0

// U07 root: x = y = 0 required; size per kind.
static void root_size(L *l, enum root_kind kind, double W, double H, double p) {
    tl_term t = {l->var[0], 1.0};
    must(tl_solver_add(l->s, &t, 1, 0, TL_EQ, TL_REQUIRED), "root x");
    t.var = l->var[0] + 1;
    must(tl_solver_add(l->s, &t, 1, 0, TL_EQ, TL_REQUIRED), "root y");
    if (kind == ROOT_EDIT) {
        must(tl_solver_add_edit(l->s, l->var[0] + 2, strength(p), W), "edit w");
        must(tl_solver_add_edit(l->s, l->var[0] + 3, strength(p), H), "edit h");
        return;
    }
    double q = kind == ROOT_REQUIRED ? PRI_REQUIRED : p;
    R(l, 0, TL_ATTR_WIDTH, TL_EQ, NONE, W, q);
    R(l, 0, TL_ATTR_HEIGHT, TL_EQ, NONE, H, q);
}

// U07 addIntrinsic: size <= intrinsic at hugging, >= at compression resistance.
static void intrinsic(L *l, int v, double w, double h, double hugH, double compH) {
    R(l, v, TL_ATTR_WIDTH, TL_LE, NONE, w, hugH);
    R(l, v, TL_ATTR_WIDTH, TL_GE, NONE, w, compH);
    R(l, v, TL_ATTR_HEIGHT, TL_LE, NONE, h, 250);
    R(l, v, TL_ATTR_HEIGHT, TL_GE, NONE, h, 750);
}

// U07 addTranslated (default mask: frame pinned).
static void translated(L *l, int v, double fx, double fy, double fw, double fh) {
    int s = l->parent[v];
    if (!l->flipped[s]) R(l, v, TL_ATTR_TOP, TL_EQ, s, TL_ATTR_BOTTOM, 1, -fy - fh, PRI_REQUIRED);
    else R(l, v, TL_ATTR_TOP, TL_EQ, s, TL_ATTR_TOP, 1, fy, PRI_REQUIRED);
    R(l, v, TL_ATTR_LEFT, TL_EQ, s, TL_ATTR_LEFT, 1, fx, PRI_REQUIRED);
    R(l, v, TL_ATTR_WIDTH, TL_EQ, NONE, fw, PRI_REQUIRED);
    R(l, v, TL_ATTR_HEIGHT, TL_EQ, NONE, fh, PRI_REQUIRED);
}

static void pin_edges(L *l, int v, int to, double k) {
    R(l, v, TL_ATTR_LEADING, TL_EQ, to, TL_ATTR_LEADING, 1, k, PRI_REQUIRED);
    R(l, v, TL_ATTR_TRAILING, TL_EQ, to, TL_ATTR_TRAILING, 1, -k, PRI_REQUIRED);
    R(l, v, TL_ATTR_TOP, TL_EQ, to, TL_ATTR_TOP, 1, k, PRI_REQUIRED);
    R(l, v, TL_ATTR_BOTTOM, TL_EQ, to, TL_ATTR_BOTTOM, 1, -k, PRI_REQUIRED);
}

enum dist { FILL, FILL_EQUALLY, GRAVITY };
// U07 NSStackView tl_addConstraints; align: -1 start edge, 0 centre.
static void stack(L *l, int sv, const int *v, int n, int horiz, enum dist d, int align, double spacing,
                  double in_top, double in_left, double in_bottom, double in_right) {
    enum tl_attr LA = horiz ? TL_ATTR_LEADING : TL_ATTR_TOP, TA = horiz ? TL_ATTR_TRAILING : TL_ATTR_BOTTOM;
    enum tl_attr D = horiz ? TL_ATTR_WIDTH : TL_ATTR_HEIGHT;
    enum tl_attr CL = horiz ? TL_ATTR_TOP : TL_ATTR_LEADING, CT = horiz ? TL_ATTR_BOTTOM : TL_ATTR_TRAILING;
    enum tl_attr CC = horiz ? TL_ATTR_CENTER_Y : TL_ATTR_CENTER_X;
    double start = horiz ? in_left : in_top, end = horiz ? in_right : in_bottom;
    double cstart = horiz ? in_top : in_left, cend = horiz ? in_bottom : in_right;
    R(l, v[0], LA, TL_EQ, sv, LA, 1, start, PRI_REQUIRED);
    for (int i = 1; i < n; i++) {
        R(l, v[i], LA, TL_EQ, v[i - 1], TA, 1, spacing, PRI_REQUIRED);
        if (d == FILL_EQUALLY) R(l, v[i], D, TL_EQ, v[0], D, 1, 0, PRI_REQUIRED);
    }
    if (d == GRAVITY) {
        R(l, v[n - 1], TA, TL_LE, sv, TA, 1, -end, PRI_REQUIRED);
        R(l, sv, D, TL_EQ, NONE, start + end, 250);
    } else {
        R(l, v[n - 1], TA, TL_EQ, sv, TA, 1, -end, PRI_REQUIRED);
    }
    for (int i = 0; i < n; i++) {
        R(l, v[i], CL, TL_GE, sv, CL, 1, cstart, PRI_REQUIRED);
        R(l, v[i], CT, TL_LE, sv, CT, 1, -cend, PRI_REQUIRED);
        if (align == 0) R(l, v[i], CC, TL_EQ, sv, CC, 1, 0, PRI_REQUIRED);
        if (align == -1) R(l, v[i], CL, TL_EQ, sv, CL, 1, cstart, PRI_REQUIRED);
    }
    R(l, sv, horiz ? TL_ATTR_HEIGHT : TL_ATTR_WIDTH, TL_EQ, NONE, cstart + cend, 250);
}

// User constraint that may be broken (U07: an unsatisfiable required user
// constraint is skipped and marked broken).
static void user(L *l, const char *name, int st) {
    if (st == TL_UNSATISFIABLE) l->broken[l->nbroken++] = name;
    else must(st, name);
}

// ---- the 13 sets -------------------------------------------------------------

typedef struct {
    const char *name;
    double W, H;          // frozen root size (or proposed size)
    enum root_kind kind;  // frozen root kind
    double p;             // root priority when not required
    int mirror;           // set uses no left/right: RTL must mirror LTR
    void (*build)(L *l, enum root_kind kind, double W, double H, double p);
} set;

static void pin_common(L *l, enum root_kind k, double W, double H, double p, int flipped) {
    int r = view(l, "root", -1, flipped, 0);
    int a = view(l, "A", r, 0, 1);
    root_size(l, k, W, H, p);
    R(l, a, TL_ATTR_LEADING, TL_EQ, r, TL_ATTR_LEADING, 1, 20, PRI_REQUIRED);
    R(l, a, TL_ATTR_TOP, TL_EQ, r, TL_ATTR_TOP, 1, 10, PRI_REQUIRED);
    R(l, a, TL_ATTR_WIDTH, TL_EQ, NONE, 100, PRI_REQUIRED);
    R(l, a, TL_ATTR_HEIGHT, TL_EQ, NONE, 50, PRI_REQUIRED);
}
static void b_pin(L *l, enum root_kind k, double W, double H, double p) { pin_common(l, k, W, H, p, 0); }
static void b_pin_flipped(L *l, enum root_kind k, double W, double H, double p) { pin_common(l, k, W, H, p, 1); }

static void hug_common(L *l, enum root_kind k, double W, double H, double p, double lComp) {
    int r = view(l, "root", -1, 1, 0);
    int lb = view(l, "label", r, 0, 1), f = view(l, "field", r, 0, 1);
    root_size(l, k, W, H, p);
    R(l, lb, TL_ATTR_LEADING, TL_EQ, r, TL_ATTR_LEADING, 1, 20, PRI_REQUIRED);
    R(l, f, TL_ATTR_LEADING, TL_EQ, lb, TL_ATTR_TRAILING, 1, 8, PRI_REQUIRED);
    R(l, f, TL_ATTR_TRAILING, TL_EQ, r, TL_ATTR_TRAILING, 1, -20, PRI_REQUIRED);
    R(l, lb, TL_ATTR_CENTER_Y, TL_EQ, r, TL_ATTR_CENTER_Y, 1, 0, PRI_REQUIRED);
    R(l, f, TL_ATTR_CENTER_Y, TL_EQ, r, TL_ATTR_CENTER_Y, 1, 0, PRI_REQUIRED);
    intrinsic(l, lb, 80, 20, 250, lComp);
    intrinsic(l, f, 50, 20, 249, 750);
}
static void b_hugging(L *l, enum root_kind k, double W, double H, double p) { hug_common(l, k, W, H, p, 750); }
static void b_compression(L *l, enum root_kind k, double W, double H, double p) { hug_common(l, k, W, H, p, 751); }

static void b_priority(L *l, enum root_kind k, double W, double H, double p) {
    int r = view(l, "root", -1, 1, 0);
    int a = view(l, "A", r, 0, 1);
    root_size(l, k, W, H, p);
    R(l, a, TL_ATTR_LEADING, TL_EQ, r, TL_ATTR_LEADING, 1, 0, PRI_REQUIRED);
    R(l, a, TL_ATTR_TOP, TL_EQ, r, TL_ATTR_TOP, 1, 0, PRI_REQUIRED);
    R(l, a, TL_ATTR_WIDTH, TL_EQ, NONE, 100, 500);
    R(l, a, TL_ATTR_WIDTH, TL_EQ, NONE, 200, 750);
    R(l, a, TL_ATTR_HEIGHT, TL_EQ, NONE, 50, 250);
    R(l, a, TL_ATTR_HEIGHT, TL_GE, NONE, 80, PRI_REQUIRED);
}

static void b_multiplier(L *l, enum root_kind k, double W, double H, double p) {
    int r = view(l, "root", -1, 1, 0);
    int b = view(l, "B", r, 0, 1);
    root_size(l, k, W, H, p);
    R(l, b, TL_ATTR_WIDTH, TL_EQ, r, TL_ATTR_WIDTH, 0.5, 0, PRI_REQUIRED);
    R(l, b, TL_ATTR_HEIGHT, TL_EQ, b, TL_ATTR_WIDTH, 0.25, 10, PRI_REQUIRED);
    R(l, b, TL_ATTR_CENTER_X, TL_EQ, r, TL_ATTR_CENTER_X, 1, 0, PRI_REQUIRED);
    R(l, b, TL_ATTR_CENTER_Y, TL_EQ, r, TL_ATTR_CENTER_Y, 1, 0, PRI_REQUIRED);
}

static void b_autoresizing(L *l, enum root_kind k, double W, double H, double p) {
    int r = view(l, "root", -1, 0, 0);
    int c = view(l, "C", r, 0, 1), d = view(l, "D", r, 0, 1);
    root_size(l, k, W, H, p);
    translated(l, c, 10, 20, 30, 40);
    R(l, d, TL_ATTR_LEADING, TL_EQ, c, TL_ATTR_TRAILING, 1, 5, PRI_REQUIRED);
    R(l, d, TL_ATTR_TOP, TL_EQ, c, TL_ATTR_TOP, 1, 0, PRI_REQUIRED);
    R(l, d, TL_ATTR_WIDTH, TL_EQ, NONE, 10, PRI_REQUIRED);
    R(l, d, TL_ATTR_HEIGHT, TL_EQ, c, TL_ATTR_HEIGHT, 1, 0, PRI_REQUIRED);
}

static void b_nested(L *l, enum root_kind k, double W, double H, double p) {
    int r = view(l, "root", -1, 1, 0);
    int pv = view(l, "P", r, 0, 1), q = view(l, "Q", pv, 0, 1);
    root_size(l, k, W, H, p);
    pin_edges(l, pv, r, 10);
    R(l, q, TL_ATTR_TOP, TL_EQ, pv, TL_ATTR_TOP, 1, 5, PRI_REQUIRED);
    R(l, q, TL_ATTR_LEADING, TL_EQ, pv, TL_ATTR_LEADING, 1, 5, PRI_REQUIRED);
    R(l, q, TL_ATTR_WIDTH, TL_EQ, NONE, 20, PRI_REQUIRED);
    R(l, q, TL_ATTR_HEIGHT, TL_EQ, NONE, 10, PRI_REQUIRED);
}

static void b_stack_fill(L *l, enum root_kind k, double W, double H, double p) {
    int r = view(l, "root", -1, 1, 0);
    int s = view(l, "stack", r, 0, 1);
    int v[2] = {view(l, "L1", s, 0, 1), view(l, "L2", s, 0, 1)};
    root_size(l, k, W, H, p);
    stack(l, s, v, 2, 1, FILL, 0, 8, 0, 0, 0, 0);
    pin_edges(l, s, r, 0);
    intrinsic(l, v[0], 60, 20, 250, 750);
    intrinsic(l, v[1], 40, 30, 200, 750);
}

static void b_stack_equally(L *l, enum root_kind k, double W, double H, double p) {
    int r = view(l, "root", -1, 1, 0);
    int s = view(l, "stack", r, 0, 0);
    int v[3] = {view(l, "V1", s, 0, 1), view(l, "V2", s, 0, 1), view(l, "V3", s, 0, 1)};
    root_size(l, k, W, H, p);
    stack(l, s, v, 3, 0, FILL_EQUALLY, -1, 5, 5, 5, 5, 5);
    pin_edges(l, s, r, 0);
    for (int i = 0; i < 3; i++) R(l, v[i], TL_ATTR_WIDTH, TL_EQ, NONE, 50, PRI_REQUIRED);
}

static void b_stack_fitting(L *l, enum root_kind k, double W, double H, double p) {
    int s = view(l, "stack", -1, 0, 0);
    int v[2] = {view(l, "a", s, 0, 0), view(l, "b", s, 0, 0)};
    l->out_size = 1;
    root_size(l, k, W, H, p);
    stack(l, s, v, 2, 1, GRAVITY, 0, 8, 0, 0, 0, 0);
    intrinsic(l, v[0], 50, 20, 250, 750);
    intrinsic(l, v[1], 30, 10, 250, 750);
}

static void b_window(L *l, enum root_kind k, double W, double H, double p) {
    int r = view(l, "root", -1, 1, 0);
    int a = view(l, "A", r, 0, 1);
    l->out_size = 1;
    root_size(l, k, W, H, p);
    pin_edges(l, a, r, 20);
    R(l, a, TL_ATTR_WIDTH, TL_GE, NONE, 200, PRI_REQUIRED);
    R(l, a, TL_ATTR_HEIGHT, TL_EQ, NONE, 100, 600);
    R(l, a, TL_ATTR_WIDTH, TL_EQ, NONE, 300, 400);
}

static void b_unsatisfiable(L *l, enum root_kind k, double W, double H, double p) {
    int r = view(l, "root", -1, 1, 0);
    int a = view(l, "A", r, 0, 1);
    root_size(l, k, W, H, p);
    R(l, a, TL_ATTR_LEADING, TL_EQ, r, TL_ATTR_LEADING, 1, 0, PRI_REQUIRED);
    R(l, a, TL_ATTR_TOP, TL_EQ, r, TL_ATTR_TOP, 1, 0, PRI_REQUIRED);
    R(l, a, TL_ATTR_HEIGHT, TL_EQ, NONE, 10, PRI_REQUIRED);
    user(l, "width100", rel(l, a, TL_ATTR_WIDTH, TL_EQ, NONE, 100, PRI_REQUIRED));
    user(l, "width120", rel(l, a, TL_ATTR_WIDTH, TL_EQ, NONE, 120, PRI_REQUIRED));
}

// Frozen root sizes from U07: layout cases use the root frame (required);
// stack_fitting proposes 0x0 at NSLayoutPriorityFittingSizeCompression (50);
// window proposes a size at NSLayoutPriorityWindowSizeStayPut (500).
static const set SETS[] = {
    {"pin", 400, 300, ROOT_REQUIRED, 0, 1, b_pin},
    {"pin_flipped", 400, 300, ROOT_REQUIRED, 0, 1, b_pin_flipped},
    {"hugging", 300, 100, ROOT_REQUIRED, 0, 1, b_hugging},
    {"compression", 150, 100, ROOT_REQUIRED, 0, 1, b_compression},
    {"priority", 400, 300, ROOT_REQUIRED, 0, 1, b_priority},
    {"multiplier", 400, 300, ROOT_REQUIRED, 0, 1, b_multiplier},
    {"autoresizing", 400, 300, ROOT_REQUIRED, 0, 0, b_autoresizing},
    {"nested", 200, 100, ROOT_REQUIRED, 0, 1, b_nested},
    {"stack_fill", 300, 50, ROOT_REQUIRED, 0, 1, b_stack_fill},
    {"stack_equally", 100, 200, ROOT_REQUIRED, 0, 1, b_stack_equally},
    {"stack_fitting", 0, 0, ROOT_STRENGTH, 50, 1, b_stack_fitting},
    {"window", 100, 100, ROOT_STRENGTH, 500, 1, b_window},
    {"unsatisfiable", 400, 300, ROOT_REQUIRED, 0, 1, b_unsatisfiable},
};
#define NSETS (sizeof SETS / sizeof SETS[0])

// Live resize drives the root size through edit variables at the strength of
// an AppKit window drag, NSLayoutPriorityDragThatCanResizeWindow (510), or
// the set's own root priority when that is lower (fitting).
static double resize_priority(const set *c) { return c->kind == ROOT_STRENGTH && c->p < 510 ? c->p : 510; }

static enum tl_mode g_mode;
static const char *mode_name(void) { return g_mode == TL_MODE_WEIGHTED ? "weighted" : "lex"; }

static void open_l(L *l, enum tl_direction dir) {
    memset(l, 0, sizeof *l);
    l->s = tl_solver_new();
    if (!l->s) exit(1);
    l->dir = dir;
    must(tl_solver_set_mode(l->s, g_mode), "mode");
}

static double val(const L *l, int v, int k) { return tl_solver_value(l->s, l->var[v] + k); }

// Frame of view i in its superview's coordinates (U07 solve(), apply).
static void frame_of(const L *l, int i, double f[4]) {
    int s = l->parent[i];
    double x = val(l, i, 0), y = val(l, i, 1), w = val(l, i, 2), h = val(l, i, 3);
    double px = val(l, s, 0), py = val(l, s, 1), ph = val(l, s, 3);
    f[0] = x - px;
    f[1] = l->flipped[s] ? y - py : (py + ph) - (y + h);
    f[2] = w;
    f[3] = h;
}

static double z(double v) { return fabs(v) < 1e-9 ? 0.0 : v; } // no "-0"

static void print_results(const L *l, const char *tag, const char *cname) {
    const char *dir = l->dir == TL_RTL ? "rtl" : "ltr";
    if (l->out_size) {
        printf("SIZE %s %s %s %s %g %g\n", tag, dir, cname, "root", z(val(l, 0, 2)), z(val(l, 0, 3)));
        return;
    }
    for (int i = 1; i < l->n; i++) {
        if (!l->print[i]) continue;
        double f[4];
        frame_of(l, i, f);
        printf("FRAME %s %s %s %s %g %g %g %g\n", tag, dir, cname, l->name[i], z(f[0]), z(f[1]), z(f[2]),
               z(f[3]));
    }
    for (int i = 0; i < l->nbroken; i++) printf("BROKEN %s %s %s %s\n", tag, dir, cname, l->broken[i]);
}

static int near(double a, double b) { return fabs(a - b) <= 1e-6 * (1.0 + fabs(a) + fabs(b)); }

// Incremental solver vs a fresh solver built with the edit as a plain
// constraint of the same strength: every variable must agree.
static int same_solution(const L *a, const L *b) {
    if (a->n != b->n) return 0;
    for (int i = 0; i < a->n; i++)
        for (int k = 0; k < 4; k++)
            if (!near(val(a, i, k), val(b, i, k))) return 0;
    return 1;
}

static void check_grid(const L *l, const set *c, int step) {
    static const double scales[2] = {1, 2};
    for (int si = 0; si < 2; si++) {
        double sc = scales[si];
        for (int i = 1; i < l->n; i++) {
            // round absolute edges (window coordinates), then express per superview
            double ax, aw, ay, ah, px, pw, py, ph;
            int s = l->parent[i];
            if (tl_round_span(val(l, i, 0), val(l, i, 2), sc, &ax, &aw) ||
                tl_round_span(val(l, i, 1), val(l, i, 3), sc, &ay, &ah) ||
                tl_round_span(val(l, s, 0), val(l, s, 2), sc, &px, &pw) ||
                tl_round_span(val(l, s, 1), val(l, s, 3), sc, &py, &ph)) {
                fail("rounding rejected %s %s step %d", c->name, l->name[i], step);
                continue;
            }
            double f[4] = {ax - px, l->flipped[s] ? ay - py : (py + ph) - (ay + ah), aw, ah};
            for (int k = 0; k < 4; k++) {
                double g = f[k] * sc;
                if (fabs(g - floor(g + 0.5)) > 1e-9) fail("off pixel grid %s %s step %d", c->name, l->name[i], step);
            }
            for (int k = 0; k < 4; k++) {
                double raw = k == 0 ? val(l, i, 0) : k == 1 ? val(l, i, 1) : val(l, i, k);
                double r = k == 0 ? ax : k == 1 ? ay : k == 2 ? aw : ah;
                if (fabs(r - raw) > 1.0 / sc + 1e-9) fail("rounding moved too far %s %s step %d", c->name, l->name[i], step);
            }
            // named rounding vectors: multiplier at step 1 has fractional frames
            if (!strcmp(c->name, "multiplier") && step == 1 && l->print[i] && l->dir == TL_LTR &&
                g_mode == TL_MODE_WEIGHTED)
                printf("ROUND %g %s %d %s %g %g %g %g\n", sc, c->name, step, l->name[i], z(f[0]), z(f[1]), f[2],
                       f[3]);
        }
    }
}

static int named_step(int k) { return k == 1 || k == 8 || k == 25 || k == 50; }

static void resize(const set *c, enum tl_direction dir) {
    double p = resize_priority(c);
    L inc;
    open_l(&inc, dir);
    c->build(&inc, ROOT_EDIT, 100, 100, p);
    int root_w = inc.var[0] + 2, root_h = inc.var[0] + 3;
    int first_bad = -1;
    for (int k = 0; k <= STEPS; k++) {
        double W = 100 + 18.0 * k, H = 100 + 18.0 * k;
        if (k) {
            must(tl_solver_suggest(inc.s, root_w, W), "suggest w");
            must(tl_solver_suggest(inc.s, root_h, H), "suggest h");
        }
        L full;
        open_l(&full, dir);
        c->build(&full, ROOT_STRENGTH, W, H, p);
        if (!same_solution(&inc, &full) && first_bad < 0) first_bad = k;
        if (named_step(k) && dir == TL_LTR && !strcmp(c->name, "window")) {
            for (int i = 1; i < inc.n; i++) {
                double f[4];
                frame_of(&inc, i, f);
                printf("STEP %s %s %d %gx%g %s %g %g %g %g root %g %g\n", mode_name(), c->name, k, W, H, inc.name[i],
                       z(f[0]), z(f[1]), z(f[2]), z(f[3]), val(&inc, 0, 2), val(&inc, 0, 3));
            }
        }
        check_grid(&inc, c, k);
        tl_solver_free(full.s);
    }
    const char *d = dir == TL_RTL ? "rtl" : "ltr";
    if (first_bad >= 0) {
        printf("RESIZE %s %s %s stale at step %d\n", mode_name(), d, c->name, first_bad);
        fprintf(stderr, "FAIL resize %s %s %s: incremental != full re-solve at step %d\n", mode_name(), d, c->name,
                first_bad);
        fails++;
    } else {
        printf("RESIZE %s %s %s steps=%d incremental=full\n", mode_name(), d, c->name, STEPS);
    }
    // removing the edits rebuilds; a non-edit solver accepts suggest as invalid
    must(tl_solver_remove_edit(inc.s, root_w), "remove edit");
    if (tl_solver_suggest(inc.s, root_w, 5) != TL_INVALID) fail("suggest after remove %s%s%d", c->name, "", 0);
    tl_solver_free(inc.s);
}

static void mirror(const set *c) {
    L a, b;
    open_l(&a, TL_LTR);
    open_l(&b, TL_RTL);
    c->build(&a, c->kind, c->W, c->H, c->p);
    c->build(&b, c->kind, c->W, c->H, c->p);
    int ok = 1;
    for (int i = 1; i < a.n; i++) {
        double fa[4], fb[4];
        frame_of(&a, i, fa);
        frame_of(&b, i, fb);
        double pw = val(&a, a.parent[i], 2);
        if (!near(fb[0], pw - fa[0] - fa[2]) || !near(fa[1], fb[1]) || !near(fa[2], fb[2]) || !near(fa[3], fb[3])) {
            fprintf(stderr, "FAIL rtl %s %s %s: ltr x=%g w=%g, rtl x=%g (want %g)\n", mode_name(), c->name, a.name[i],
                    fa[0], fa[2], fb[0], pw - fa[0] - fa[2]);
            fails++;
            ok = 0;
        }
    }
    if (ok) printf("MIRROR %s %s ok\n", mode_name(), c->name);
    tl_solver_free(a.s);
    tl_solver_free(b.s);
}

int main(void) {
    for (int m = 0; m < 2; m++) {
        g_mode = m ? TL_MODE_LEXICOGRAPHIC : TL_MODE_WEIGHTED;
        for (size_t i = 0; i < NSETS; i++) {
            const set *c = &SETS[i];
            for (int d = 0; d < 2; d++) {
                L l;
                open_l(&l, d ? TL_RTL : TL_LTR);
                c->build(&l, c->kind, c->W, c->H, c->p);
                print_results(&l, mode_name(), c->name);
                tl_solver_free(l.s);
                // window: U07 also proposes 1000x1000
                if (!strcmp(c->name, "window")) {
                    open_l(&l, d ? TL_RTL : TL_LTR);
                    c->build(&l, c->kind, 1000, 1000, c->p);
                    printf("SIZE %s %s window root_1000 %g %g\n", mode_name(), d ? "rtl" : "ltr", val(&l, 0, 2),
                           val(&l, 0, 3));
                    tl_solver_free(l.s);
                }
            }
            if (c->mirror) mirror(c);
            resize(c, TL_LTR);
            resize(c, TL_RTL);
        }
    }
    return fails ? 1 : 0;
}
