/* NSExpression and NSPredicate: format-string parser, evaluator and canonical
 * -predicateFormat. Tirol-original, Apache-2.0, written from Apple's public
 * "Predicate Format String Syntax" document.
 *
 * Supported: comparisons == = != <> < <= =< > >= => BEGINSWITH ENDSWITH CONTAINS
 * LIKE IN BETWEEN with [c] [d] [cd] modifiers; ANY SOME ALL NONE; AND && OR || NOT !;
 * TRUEPREDICATE FALSEPREDICATE; key paths (with collection operators), SELF,
 * $variables, string / number / YES NO TRUE FALSE NULL NIL literals, {aggregates},
 * + - * / ** and unary minus; %@ %K %d %i %ld %lld %u %f %lf argument specifiers.
 * Not supported (parse error or unsupported trap): MATCHES (needs a regex engine:
 * ICU uregex via R04), SUBQUERY, FUNCTION(), array indexing [n], %%, #reserved
 * escapes. Case and diacritic folding covers Latin-1; wider folding needs ICU. */
#include "internal.h"

enum ek { E_CONST, E_KEY, E_SELF, E_VAR, E_AGG, E_FN };
struct tk_expr {
    enum ek kind;
    id value;              /* E_CONST */
    char *name;            /* E_KEY path, E_VAR name */
    char op;               /* E_FN: + - * / ^ (power) n (negate) */
    tk_expr **items;       /* E_AGG items, E_FN operands */
    tk_size nitems;
};

enum pk { P_TRUE, P_FALSE, P_CMP, P_AND, P_OR, P_NOT };
enum cop { C_EQ, C_NE, C_LT, C_LE, C_GT, C_GE, C_BEGINS, C_ENDS, C_CONTAINS, C_LIKE, C_MATCHES, C_IN, C_BETWEEN };
enum quant { Q_NONE_GIVEN, Q_ANY, Q_ALL, Q_NONE };
struct tk_pred {
    enum pk kind;
    enum cop op;
    int mods;              /* 1 = [c], 2 = [d] */
    enum quant quant;
    tk_expr *lhs, *rhs;
    tk_pred **subs;
    tk_size nsubs;
};

/* ---- lexer */

enum tok { T_END, T_ERR, T_IDENT, T_STR, T_NUM, T_VAR, T_ARG, T_KARG, T_PUNCT };
typedef struct lexer {
    const char *s;
    tk_size pos;
    enum tok t;
    tk_size start, len;      /* token text */
    char punct[3];
    const id *args; tk_size nargs, argi;
    int err;
} lexer;

static int is_alpha(char c) { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_'; }
static int is_digit(char c) { return c >= '0' && c <= '9'; }
static char lower(char c) { return c >= 'A' && c <= 'Z' ? (char)(c + 32) : c; }

static void next(lexer *L) {
    const char *s = L->s;
    while (s[L->pos] == ' ' || s[L->pos] == '\t' || s[L->pos] == '\n') L->pos++;
    L->start = L->pos;
    char c = s[L->pos];
    if (!c) { L->t = T_END; L->len = 0; return; }
    if (is_alpha(c) || c == '@') {
        tk_size p = L->pos + 1;
        while (is_alpha(s[p]) || is_digit(s[p]) || s[p] == '.' || s[p] == '@') p++;
        L->t = T_IDENT; L->len = p - L->pos; L->pos = p; return;
    }
    if (is_digit(c) || (c == '.' && is_digit(s[L->pos + 1]))) {
        tk_size p = L->pos;
        if (c == '0' && (s[p + 1] == 'x' || s[p + 1] == 'X')) { p += 2; while (is_digit(s[p]) || (lower(s[p]) >= 'a' && lower(s[p]) <= 'f')) p++; }
        else {
            while (is_digit(s[p])) p++;
            if (s[p] == '.' && is_digit(s[p + 1])) { p++; while (is_digit(s[p])) p++; }
            if (lower(s[p]) == 'e' && (is_digit(s[p + 1]) || ((s[p + 1] == '-' || s[p + 1] == '+') && is_digit(s[p + 2])))) {
                p += 2; while (is_digit(s[p])) p++;
            }
        }
        L->t = T_NUM; L->len = p - L->pos; L->pos = p; return;
    }
    if (c == '"' || c == '\'') {
        tk_size p = L->pos + 1;
        while (s[p] && s[p] != c) p += s[p] == '\\' && s[p + 1] ? 2 : 1;
        if (!s[p]) { L->t = T_ERR; return; }
        L->t = T_STR; L->start = L->pos + 1; L->len = p - L->pos - 1; L->pos = p + 1; return;
    }
    if (c == '$') {
        tk_size p = L->pos + 1;
        while (is_alpha(s[p]) || is_digit(s[p])) p++;
        L->t = T_VAR; L->start = L->pos + 1; L->len = p - L->pos - 1; L->pos = p; return;
    }
    if (c == '%') {
        tk_size p = L->pos + 1;
        while (s[p] == 'l') p++;
        char k = s[p];
        if (k == '@' || k == 'd' || k == 'i' || k == 'u' || k == 'f') { L->t = T_ARG; L->pos = p + 1; return; }
        if (k == 'K' && p == L->pos + 1) { L->t = T_KARG; L->pos = p + 1; return; }
        L->t = T_ERR; return;
    }
    static const char *const two[] = {"==", "!=", "<>", "<=", "=<", ">=", "=>", "&&", "||", "**"};
    for (int i = 0; i < 10; i++)
        if (s[L->pos] == two[i][0] && s[L->pos + 1] == two[i][1]) {
            L->t = T_PUNCT; L->punct[0] = two[i][0]; L->punct[1] = two[i][1]; L->punct[2] = 0;
            L->pos += 2; return;
        }
    if (c == '(' || c == ')' || c == '{' || c == '}' || c == ',' || c == '[' || c == ']' || c == '<' ||
        c == '>' || c == '=' || c == '!' || c == '+' || c == '-' || c == '*' || c == '/') {
        L->t = T_PUNCT; L->punct[0] = c; L->punct[1] = 0; L->pos++; return;
    }
    L->t = T_ERR;
}

static int is_p(lexer *L, const char *p) { return L->t == T_PUNCT && tk_streq(L->punct, p); }
static int is_kw(lexer *L, const char *kw) {
    if (L->t != T_IDENT) return 0;
    tk_size i = 0;
    for (; i < L->len; i++)
        if (!kw[i] || lower(L->s[L->start + i]) != lower(kw[i])) return 0;
    return kw[i] == 0;
}
static int eat_p(lexer *L, const char *p) { if (is_p(L, p)) { next(L); return 1; } return 0; }
static int eat_kw(lexer *L, const char *kw) { if (is_kw(L, kw)) { next(L); return 1; } return 0; }

static const char *const reserved[] = {"AND", "OR", "NOT", "BEGINSWITH", "ENDSWITH", "CONTAINS", "LIKE",
    "MATCHES", "IN", "BETWEEN", "ANY", "SOME", "ALL", "NONE", "TRUEPREDICATE", "FALSEPREDICATE",
    "YES", "NO", "TRUE", "FALSE", "NULL", "NIL", "SELF", "SUBQUERY", "FUNCTION", 0};
static int is_reserved(lexer *L) {
    for (int i = 0; reserved[i]; i++)
        if (is_kw(L, reserved[i])) return 1;
    return 0;
}

/* ---- expressions */

static tk_expr *mk(enum ek k) { tk_expr *e = tk_xalloc(sizeof *e); e->kind = k; return e; }
static tk_expr *mk_const(id v) { tk_expr *e = mk(E_CONST); e->value = v; return e; }
static tk_expr *mk_fn(char op, tk_expr *a, tk_expr *b) {
    tk_expr *e = mk(E_FN);
    e->op = op;
    e->nitems = b ? 2 : 1;
    e->items = tk_xalloc(2 * sizeof(tk_expr *));
    e->items[0] = a; e->items[1] = b;
    return e;
}

void tk_expression_free(tk_expr *e) {
    if (!e) return;
    for (tk_size i = 0; i < e->nitems; i++) tk_expression_free(e->items[i]);
    free(e->items);
    free(e->name);
    free(e);
}

static char *unescape(const char *s, tk_size n) {
    tk_buf b = {0};
    for (tk_size i = 0; i < n; i++) {
        char c = s[i];
        if (c == '\\' && i + 1 < n) {
            c = s[++i];
            if (c == 'n') c = '\n'; else if (c == 't') c = '\t'; else if (c == 'r') c = '\r';
        }
        tk_buf_putc(&b, c);
    }
    return tk_buf_take(&b);
}

static id parse_number(const char *s, tk_size n) {
    if (n > 2 && s[0] == '0' && lower(s[1]) == 'x') {
        long long v = 0;
        for (tk_size i = 2; i < n; i++) v = v * 16 + (is_digit(s[i]) ? s[i] - '0' : lower(s[i]) - 'a' + 10);
        return tk_num_ll(v);
    }
    /* mantissa digits as an integer, then one correctly rounded scaling */
    int flt = 0, ex = 0;
    long long iv = 0;
    tk_size i = 0;
    for (; i < n && is_digit(s[i]); i++) iv = iv * 10 + (s[i] - '0');
    if (i < n && s[i] == '.') { flt = 1; for (i++; i < n && is_digit(s[i]); i++) { iv = iv * 10 + (s[i] - '0'); ex--; } }
    if (i < n && lower(s[i]) == 'e') {
        flt = 1;
        int neg = s[++i] == '-', e = 0;
        if (s[i] == '-' || s[i] == '+') i++;
        for (; i < n && is_digit(s[i]); i++) e = e * 10 + (s[i] - '0');
        ex += neg ? -e : e;
    }
    double v = (double)iv, p10 = 1;
    for (int k = 0; k < (ex < 0 ? -ex : ex); k++) p10 *= 10;
    v = ex < 0 ? v / p10 : v * p10;
    return flt ? tk_num_d(v) : tk_num_ll(iv);
}

static tk_expr *parse_expr(lexer *L);

static tk_expr *take_arg(lexer *L) {
    if (L->argi >= L->nargs) { L->err = 1; return 0; }
    return mk_const(L->args[L->argi++]);
}

static tk_expr *parse_primary(lexer *L) {
    if (L->err) return 0;
    if (L->t == T_NUM) { tk_expr *e = mk_const(parse_number(L->s + L->start, L->len)); next(L); return e; }
    if (L->t == T_STR) { char *u = unescape(L->s + L->start, L->len); tk_expr *e = mk_const(tk_str(u)); free(u); next(L); return e; }
    if (L->t == T_VAR) { tk_expr *e = mk(E_VAR); e->name = tk_strndup(L->s + L->start, L->len); next(L); return e; }
    if (L->t == T_ARG) { next(L); return take_arg(L); }
    if (L->t == T_KARG) {
        next(L);
        if (L->argi >= L->nargs || !tk_is_str(L->args[L->argi])) { L->err = 1; return 0; }
        tk_expr *e = mk(E_KEY);
        e->name = tk_strdup(tk_str_utf8(L->args[L->argi++]));
        return e;
    }
    if (eat_p(L, "(")) {
        tk_expr *e = parse_expr(L);
        if (!eat_p(L, ")")) L->err = 1;
        return e;
    }
    if (eat_p(L, "{")) {
        tk_expr *e = mk(E_AGG);
        tk_size cap = 0;
        if (!is_p(L, "}")) {
            do {
                tk_expr *x = parse_expr(L);
                if (L->err) { tk_expression_free(x); break; }
                if (e->nitems == cap) { cap = cap ? cap * 2 : 4; e->items = tk_grow(e->items, e->nitems * sizeof(tk_expr *), cap * sizeof(tk_expr *)); }
                e->items[e->nitems++] = x;
            } while (eat_p(L, ","));
        }
        if (!eat_p(L, "}")) L->err = 1;
        return e;
    }
    if (eat_kw(L, "YES") || eat_kw(L, "TRUE")) return mk_const(tk_num_b(1));
    if (eat_kw(L, "NO") || eat_kw(L, "FALSE")) return mk_const(tk_num_b(0));
    if (eat_kw(L, "NULL") || eat_kw(L, "NIL")) return mk_const(nil);
    if (eat_kw(L, "SELF")) return mk(E_SELF);
    if (is_kw(L, "SUBQUERY") || is_kw(L, "FUNCTION")) { tk_unsupported("nspredicate_function"); L->err = 1; return 0; }
    if (L->t == T_IDENT && !is_reserved(L)) {
        tk_expr *e = mk(E_KEY);
        e->name = tk_strndup(L->s + L->start, L->len);
        next(L);
        return e;
    }
    L->err = 1;
    return 0;
}

static tk_expr *parse_unary(lexer *L) {
    if (eat_p(L, "-")) {
        tk_expr *x = parse_unary(L);
        if (x && x->kind == E_CONST && tk_is_num(x->value)) { /* fold -literal */
            x->value = tk_num_type(x->value) == 'd' ? tk_num_d(-tk_num_d_value(x->value)) : tk_num_ll(-tk_num_ll_value(x->value));
            return x;
        }
        return mk_fn('n', x, 0);
    }
    return parse_primary(L);
}
static tk_expr *parse_pow(lexer *L) {
    tk_expr *e = parse_unary(L);
    while (!L->err && eat_p(L, "**")) e = mk_fn('^', e, parse_unary(L));
    return e;
}
static tk_expr *parse_mul(lexer *L) {
    tk_expr *e = parse_pow(L);
    for (;;) {
        if (L->err) return e;
        if (eat_p(L, "*")) e = mk_fn('*', e, parse_pow(L));
        else if (eat_p(L, "/")) e = mk_fn('/', e, parse_pow(L));
        else return e;
    }
}
static tk_expr *parse_expr(lexer *L) {
    tk_expr *e = parse_mul(L);
    for (;;) {
        if (L->err) return e;
        if (eat_p(L, "+")) e = mk_fn('+', e, parse_mul(L));
        else if (eat_p(L, "-")) e = mk_fn('-', e, parse_mul(L));
        else return e;
    }
}

/* ---- predicates */

static tk_pred *mkp(enum pk k) { tk_pred *p = tk_xalloc(sizeof *p); p->kind = k; return p; }

void tk_predicate_free(tk_pred *p) {
    if (!p) return;
    tk_expression_free(p->lhs);
    tk_expression_free(p->rhs);
    for (tk_size i = 0; i < p->nsubs; i++) tk_predicate_free(p->subs[i]);
    free(p->subs);
    free(p);
}

static int parse_op(lexer *L, enum cop *op) {
    static const struct { const char *p; enum cop op; } puncts[] = {
        {"==", C_EQ}, {"=", C_EQ}, {"!=", C_NE}, {"<>", C_NE}, {"<=", C_LE}, {"=<", C_LE},
        {">=", C_GE}, {"=>", C_GE}, {"<", C_LT}, {">", C_GT}};
    for (unsigned i = 0; i < sizeof puncts / sizeof *puncts; i++)
        if (eat_p(L, puncts[i].p)) { *op = puncts[i].op; return 1; }
    static const struct { const char *k; enum cop op; } kws[] = {
        {"BEGINSWITH", C_BEGINS}, {"ENDSWITH", C_ENDS}, {"CONTAINS", C_CONTAINS}, {"LIKE", C_LIKE},
        {"MATCHES", C_MATCHES}, {"IN", C_IN}, {"BETWEEN", C_BETWEEN}};
    for (unsigned i = 0; i < sizeof kws / sizeof *kws; i++)
        if (eat_kw(L, kws[i].k)) { *op = kws[i].op; return 1; }
    return 0;
}

static tk_pred *parse_or(lexer *L);

static tk_pred *parse_cmp(lexer *L) {
    tk_pred *p = mkp(P_CMP);
    if (eat_kw(L, "ANY") || eat_kw(L, "SOME")) p->quant = Q_ANY;
    else if (eat_kw(L, "ALL")) p->quant = Q_ALL;
    else if (eat_kw(L, "NONE")) p->quant = Q_NONE;
    p->lhs = parse_expr(L);
    if (L->err || !parse_op(L, &p->op)) { L->err = 1; return p; }
    if (is_p(L, "[")) {
        next(L);
        if (L->t != T_IDENT) { L->err = 1; return p; }
        for (tk_size i = 0; i < L->len; i++) {
            char c = lower(L->s[L->start + i]);
            if (c == 'c') p->mods |= 1; else if (c == 'd') p->mods |= 2; else { L->err = 1; return p; }
        }
        next(L);
        if (!eat_p(L, "]")) { L->err = 1; return p; }
    }
    p->rhs = parse_expr(L);
    if (!L->err && p->op == C_BETWEEN && !(p->rhs->kind == E_AGG && p->rhs->nitems == 2) &&
        !(p->rhs->kind == E_CONST && tk_is_arr(p->rhs->value) && tk_arr_count(p->rhs->value) == 2))
        L->err = 1;
    return p;
}

static tk_pred *parse_not(lexer *L) {
    if (L->err) return 0;
    if (eat_kw(L, "NOT") || eat_p(L, "!")) {
        tk_pred *p = mkp(P_NOT);
        p->subs = tk_xalloc(sizeof(tk_pred *));
        p->nsubs = 1;
        p->subs[0] = parse_not(L);
        return p;
    }
    if (eat_kw(L, "TRUEPREDICATE")) return mkp(P_TRUE);
    if (eat_kw(L, "FALSEPREDICATE")) return mkp(P_FALSE);
    if (is_p(L, "(")) {  /* a parenthesised predicate, or an expression starting with ( */
        lexer save = *L;
        next(L);
        tk_pred *p = parse_or(L);
        if (!L->err && eat_p(L, ")")) return p;
        tk_predicate_free(p);
        *L = save;
    }
    return parse_cmp(L);
}

static tk_pred *parse_bin(lexer *L, int is_or) {
    tk_pred *first = is_or ? parse_bin(L, 0) : parse_not(L);
    tk_pred *p = 0;
    for (;;) {
        if (L->err) break;
        if (is_or ? !(eat_kw(L, "OR") || eat_p(L, "||")) : !(eat_kw(L, "AND") || eat_p(L, "&&"))) break;
        if (!p) {
            p = mkp(is_or ? P_OR : P_AND);
            p->subs = tk_xalloc(sizeof(tk_pred *));
            p->subs[p->nsubs++] = first;
        }
        tk_pred *next_p = is_or ? parse_bin(L, 0) : parse_not(L);
        p->subs = tk_grow(p->subs, p->nsubs * sizeof(tk_pred *), (p->nsubs + 1) * sizeof(tk_pred *));
        p->subs[p->nsubs++] = next_p;
    }
    return p ? p : first;
}
static tk_pred *parse_or(lexer *L) { return parse_bin(L, 1); }

static void parse_error(const char *format) {
    char *r = tk_concat3("Unable to parse the format string \"", format, "\"");
    tk_raise("NSInvalidArgumentException", r);
    free(r);
}

tk_pred *tk_predicate_parse(const char *format, const id *args, tk_size nargs) {
    lexer L = {format, 0, T_END, 0, 0, {0}, args, nargs, 0, 0};
    next(&L);
    tk_pred *p = parse_or(&L);
    if (L.err || L.t != T_END) { tk_predicate_free(p); parse_error(format); return 0; }
    return p;
}

tk_expr *tk_expression_parse(const char *format, const id *args, tk_size nargs) {
    lexer L = {format, 0, T_END, 0, 0, {0}, args, nargs, 0, 0};
    next(&L);
    tk_expr *e = parse_expr(&L);
    if (L.err || L.t != T_END) { tk_expression_free(e); parse_error(format); return 0; }
    return e;
}

/* ---- canonical format */

static void put_const(tk_buf *b, id v) {
    if (!v || tk_is_null(v)) { tk_buf_puts(b, "nil"); return; }
    if (tk_is_str(v)) {
        tk_buf_putc(b, '"');
        for (const char *s = tk_str_utf8(v); *s; s++) {
            if (*s == '"' || *s == '\\') tk_buf_putc(b, '\\');
            tk_buf_putc(b, *s);
        }
        tk_buf_putc(b, '"');
        return;
    }
    if (tk_is_arr(v)) {
        tk_buf_putc(b, '{');
        for (tk_size i = 0; i < tk_arr_count(v); i++) {
            if (i) tk_buf_puts(b, ", ");
            put_const(b, tk_arr_at(v, i));
        }
        tk_buf_putc(b, '}');
        return;
    }
    char *d = tk_describe(v);
    tk_buf_puts(b, d);
    free(d);
}

static int prec(const tk_expr *e) {
    if (e->kind != E_FN) return 9;
    switch (e->op) { case '+': case '-': return 1; case '*': case '/': return 2; case '^': return 3; default: return 4; }
}

static void put_expr(tk_buf *b, const tk_expr *e) {
    switch (e->kind) {
    case E_CONST: put_const(b, e->value); return;
    case E_KEY: tk_buf_puts(b, e->name); return;
    case E_SELF: tk_buf_puts(b, "SELF"); return;
    case E_VAR: tk_buf_putc(b, '$'); tk_buf_puts(b, e->name); return;
    case E_AGG:
        tk_buf_putc(b, '{');
        for (tk_size i = 0; i < e->nitems; i++) {
            if (i) tk_buf_puts(b, ", ");
            put_expr(b, e->items[i]);
        }
        tk_buf_putc(b, '}');
        return;
    case E_FN: {
        int p = prec(e);
        if (e->op == 'n') {
            tk_buf_putc(b, '-');
            int par = prec(e->items[0]) < 9;
            if (par) tk_buf_putc(b, '(');
            put_expr(b, e->items[0]);
            if (par) tk_buf_putc(b, ')');
            return;
        }
        for (int side = 0; side < 2; side++) {
            const tk_expr *x = e->items[side];
            /* left-associative: parenthesise a lower-precedence child, and an
             * equal-precedence right child */
            int par = prec(x) < p || (side == 1 && prec(x) == p);
            if (par) tk_buf_putc(b, '(');
            put_expr(b, x);
            if (par) tk_buf_putc(b, ')');
            if (!side) {
                const char *ops = e->op == '^' ? " ** " : e->op == '+' ? " + " : e->op == '-' ? " - " : e->op == '*' ? " * " : " / ";
                tk_buf_puts(b, ops);
            }
        }
        return;
    }
    }
}

static void put_pred(tk_buf *b, const tk_pred *p) {
    static const char *const opn[] = {"==", "!=", "<", "<=", ">", ">=", "BEGINSWITH", "ENDSWITH",
                                      "CONTAINS", "LIKE", "MATCHES", "IN", "BETWEEN"};
    switch (p->kind) {
    case P_TRUE: tk_buf_puts(b, "TRUEPREDICATE"); return;
    case P_FALSE: tk_buf_puts(b, "FALSEPREDICATE"); return;
    case P_CMP:
        if (p->quant == Q_ANY) tk_buf_puts(b, "ANY ");
        if (p->quant == Q_ALL) tk_buf_puts(b, "ALL ");
        if (p->quant == Q_NONE) tk_buf_puts(b, "NONE ");
        put_expr(b, p->lhs);
        tk_buf_putc(b, ' ');
        tk_buf_puts(b, opn[p->op]);
        if (p->mods) tk_buf_puts(b, p->mods == 1 ? "[c]" : p->mods == 2 ? "[d]" : "[cd]");
        tk_buf_putc(b, ' ');
        put_expr(b, p->rhs);
        return;
    case P_NOT: {
        tk_buf_puts(b, "NOT ");
        int par = p->subs[0]->kind == P_AND || p->subs[0]->kind == P_OR;
        if (par) tk_buf_putc(b, '(');
        put_pred(b, p->subs[0]);
        if (par) tk_buf_putc(b, ')');
        return;
    }
    case P_AND: case P_OR:
        for (tk_size i = 0; i < p->nsubs; i++) {
            if (i) tk_buf_puts(b, p->kind == P_AND ? " AND " : " OR ");
            int par = p->subs[i]->kind == P_AND || p->subs[i]->kind == P_OR;
            if (par) tk_buf_putc(b, '(');
            put_pred(b, p->subs[i]);
            if (par) tk_buf_putc(b, ')');
        }
        return;
    }
}

char *tk_predicate_format(const tk_pred *p) { tk_buf b = {0}; put_pred(&b, p); return tk_buf_take(&b); }
char *tk_expression_format(const tk_expr *e) { tk_buf b = {0}; put_expr(&b, e); return tk_buf_take(&b); }

/* ---- evaluation */

typedef struct env { const char *const *names; const id *values; tk_size n; } env;

static id eval(const tk_expr *e, id obj, const env *v);

static double num(id x) { return x && tk_is_num(x) ? tk_num_d_value(x) : 0; }
static int is_int(id x) { return x && tk_is_num(x) && tk_num_type(x) != 'd'; }

static id arith(char op, id a, id b) {
    if (!a || !tk_is_num(a) || (op != 'n' && (!b || !tk_is_num(b)))) {
        tk_raise("NSInvalidArgumentException", "arithmetic on a non-number");
        return nil;
    }
    int ints = is_int(a) && (op == 'n' || is_int(b));
    switch (op) {
    case 'n': return ints ? tk_num_ll(-tk_num_ll_value(a)) : tk_num_d(-num(a));
    case '+': return ints ? tk_num_ll(tk_num_ll_value(a) + tk_num_ll_value(b)) : tk_num_d(num(a) + num(b));
    case '-': return ints ? tk_num_ll(tk_num_ll_value(a) - tk_num_ll_value(b)) : tk_num_d(num(a) - num(b));
    case '*': return ints ? tk_num_ll(tk_num_ll_value(a) * tk_num_ll_value(b)) : tk_num_d(num(a) * num(b));
    case '/': return tk_num_d(num(a) / num(b)); /* Foundation divides as doubles */
    case '^': {
        double r = 1, base = num(a);
        long long ex = (long long)num(b);
        if ((double)ex != num(b)) { tk_unsupported("nsexpression_fractional_power"); return nil; }
        for (long long i = 0; i < (ex < 0 ? -ex : ex); i++) r *= base;
        return tk_num_d(ex < 0 ? 1 / r : r);
    }
    }
    return nil;
}

static id eval(const tk_expr *e, id obj, const env *v) {
    switch (e->kind) {
    case E_CONST: return e->value;
    case E_KEY: return tk_valueForKeyPath(obj, e->name);
    case E_SELF: return obj;
    case E_VAR:
        for (tk_size i = 0; v && i < v->n; i++)
            if (tk_streq(v->names[i], e->name)) return v->values[i];
        {
            char *r = tk_concat3("Can't get value for '", e->name, "' in bindings {}.");
            tk_raise("NSInvalidArgumentException", r);
            free(r);
        }
        return nil;
    case E_AGG: {
        tk_vec out = {0};
        for (tk_size i = 0; i < e->nitems; i++) {
            id x = eval(e->items[i], obj, v);
            tk_vec_push(&out, x ? x : tk_null());
        }
        id r = tk_arr(out.n, out.p);
        free(out.p);
        return r;
    }
    case E_FN:
        return arith(e->op, eval(e->items[0], obj, v), e->nitems > 1 ? eval(e->items[1], obj, v) : nil);
    }
    return nil;
}

id tk_expression_value(const tk_expr *e, id obj) { return eval(e, obj, 0); }

/* UTF-8 -> code points with [c] and [d] folding over Latin-1. */
static tk_size fold(const char *s, unsigned *out, tk_size cap, int mods) {
    static const char base[] = /* U+00C0..U+00FF without diacritics; 0 = keep */
        "AAAAAAACEEEEIIII" "DNOOOOO\0OUUUUY\0s" "aaaaaaaceeeeiiii" "dnooooo\0ouuuuy\0y";
    tk_size n = 0;
    const unsigned char *p = (const unsigned char *)s;
    while (*p && n < cap) {
        unsigned c = *p++;
        if (c >= 0xc0) {
            int more = c >= 0xf0 ? 3 : c >= 0xe0 ? 2 : 1;
            c &= 0x3f >> more;
            while (more-- && (*p & 0xc0) == 0x80) c = (c << 6) | (*p++ & 0x3f);
        }
        if ((mods & 2) && c >= 0xc0 && c <= 0xff && base[c - 0xc0]) c = (unsigned char)base[c - 0xc0];
        if (mods & 1) {
            if (c >= 'A' && c <= 'Z') c += 32;
            else if (c >= 0xc0 && c <= 0xde && c != 0xd7) c += 32;
        }
        out[n++] = c;
    }
    return n;
}

#define FOLD_MAX 1024
static int like(const unsigned *s, tk_size ns, const unsigned *p, tk_size np) {
    if (!np) return ns == 0;
    if (p[0] == '*') {
        for (tk_size i = 0; i <= ns; i++)
            if (like(s + i, ns - i, p + 1, np - 1)) return 1;
        return 0;
    }
    if (!ns) return 0;
    if (p[0] == '?' || p[0] == s[0]) return like(s + 1, ns - 1, p + 1, np - 1);
    return 0;
}

static int ueq(const unsigned *a, const unsigned *b, tk_size n) {
    for (tk_size i = 0; i < n; i++)
        if (a[i] != b[i]) return 0;
    return 1;
}

/* String comparison for ==, !=, <, ... BEGINSWITH, ENDSWITH, CONTAINS, LIKE.
 * Ordering compares folded code points. */
static int str_op(enum cop op, const char *a, const char *b, int mods) {
    static unsigned fa[FOLD_MAX], fb[FOLD_MAX];
    tk_size na = fold(a, fa, FOLD_MAX, mods), nb = fold(b, fb, FOLD_MAX, mods);
    if (na == FOLD_MAX || nb == FOLD_MAX) { tk_unsupported("nspredicate_long_string"); return 0; }
    int cmp = 0;
    for (tk_size i = 0; !cmp && (i < na || i < nb); i++)
        cmp = i >= na ? -1 : i >= nb ? 1 : fa[i] < fb[i] ? -1 : fa[i] > fb[i] ? 1 : 0;
    switch (op) {
    case C_EQ: return cmp == 0;
    case C_NE: return cmp != 0;
    case C_LT: return cmp < 0;
    case C_LE: return cmp <= 0;
    case C_GT: return cmp > 0;
    case C_GE: return cmp >= 0;
    case C_BEGINS: return nb <= na && ueq(fa, fb, nb);
    case C_ENDS: return nb <= na && ueq(fa + na - nb, fb, nb);
    case C_CONTAINS: case C_IN:
        for (tk_size i = 0; i + nb <= na; i++)
            if (ueq(fa + i, fb, nb)) return 1;
        return 0;
    case C_LIKE: return like(fa, na, fb, nb);
    default: return 0;
    }
}

static int is_nil(id x) { return !x || tk_is_null(x); }

static int compare(enum cop op, int mods, id a, id b) {
    if (op == C_MATCHES) { tk_unsupported("nspredicate_matches"); return 0; }
    if (op == C_IN) {  /* a IN collection, or substring of a string */
        if (b && tk_is_arr(b)) {
            for (tk_size i = 0; i < tk_arr_count(b); i++)
                if (compare(C_EQ, mods, a, tk_arr_at(b, i))) return 1;
            return 0;
        }
        if (a && b && tk_is_str(a) && tk_is_str(b)) return str_op(C_CONTAINS, tk_str_utf8(b), tk_str_utf8(a), mods);
        return 0;
    }
    if (op == C_CONTAINS && a && tk_is_arr(a)) return compare(C_IN, mods, b, a);
    if (op == C_BETWEEN) {
        if (!b || !tk_is_arr(b) || tk_arr_count(b) != 2) return 0;
        return compare(C_GE, mods, a, tk_arr_at(b, 0)) && compare(C_LE, mods, a, tk_arr_at(b, 1));
    }
    if (a && b && tk_is_str(a) && tk_is_str(b)) return str_op(op, tk_str_utf8(a), tk_str_utf8(b), mods);
    if (op == C_EQ) return is_nil(a) ? is_nil(b) : tk_is_equal(a, b);
    if (op == C_NE) return is_nil(a) ? !is_nil(b) : !tk_is_equal(a, b);
    if (is_nil(a) || is_nil(b)) return 0;
    int c = tk_compare(a, b);
    if (c == 2) return 0;
    switch (op) {
    case C_LT: return c < 0;
    case C_LE: return c <= 0;
    case C_GT: return c > 0;
    case C_GE: return c >= 0;
    default: return 0;  /* string operators on non-strings */
    }
}

static int evalp(const tk_pred *p, id obj, const env *v) {
    switch (p->kind) {
    case P_TRUE: return 1;
    case P_FALSE: return 0;
    case P_NOT: return !evalp(p->subs[0], obj, v);
    case P_AND:
        for (tk_size i = 0; i < p->nsubs; i++)
            if (!evalp(p->subs[i], obj, v)) return 0;
        return 1;
    case P_OR:
        for (tk_size i = 0; i < p->nsubs; i++)
            if (evalp(p->subs[i], obj, v)) return 1;
        return 0;
    case P_CMP: {
        id a = eval(p->lhs, obj, v), b = eval(p->rhs, obj, v);
        if (p->quant == Q_NONE_GIVEN) return compare(p->op, p->mods, a, b);
        if (!a || !tk_is_arr(a)) {
            tk_raise("NSInvalidArgumentException", "The left hand side for an ALL or ANY operator must be a collection.");
            return 0;
        }
        tk_size n = tk_arr_count(a), hits = 0;
        for (tk_size i = 0; i < n; i++) hits += compare(p->op, p->mods, tk_arr_at(a, i), b) != 0;
        return p->quant == Q_ANY ? hits > 0 : p->quant == Q_ALL ? hits == n : hits == 0;
    }
    }
    return 0;
}

int tk_predicate_evaluate(const tk_pred *p, id obj, const char *const *names, const id *values, tk_size n) {
    env v = {names, values, n};
    return evalp(p, obj, &v);
}

id tk_array_filtered(id array, const tk_pred *p) {
    tk_vec out = {0};
    for (tk_size i = 0; i < tk_arr_count(array); i++)
        if (evalp(p, tk_arr_at(array, i), 0)) tk_vec_push(&out, tk_arr_at(array, i));
    id r = tk_arr(out.n, out.p);
    free(out.p);
    return r;
}
