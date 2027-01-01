/* L05-4 runner: Darwin string, ctype, conversion and sort vectors.
 *
 * Usage: runner [--backend NAME] [--report FILE.json] VECTORS.tsv...
 *
 * Each vector row is tab separated: id, tag, source, op, then op arguments.
 * String arguments use \\, \t, \n and \xHH escapes. Functions under test come
 * from a provider (struct tgt); the runner's own parsing uses none of them.
 * Prints one line per row and exits 1 if any row fails, 2 on a usage or
 * vector error, else 0. UNAVAILABLE rows (no provider) do not fail the run;
 * tools/report.py decides which rows a configuration must run.
 */
#include <errno.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "tgt.h"

const char *const tgt_ctype_names[TGT_NCTYPE] = {
    "alnum", "alpha", "blank", "cntrl", "digit", "graph",
    "lower", "print", "punct", "space", "upper", "xdigit",
};

#define MAXF 64
#define MAXLINE 8192

static struct tgt T;
static const char *vec_path;
static int lineno;

struct field { char *s; size_t n; };

static void die(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    fprintf(stderr, "%s:%d: ", vec_path, lineno);
    vfprintf(stderr, fmt, ap);
    fputc('\n', stderr);
    va_end(ap);
    exit(2);
}

/* ---------- field decoding (runner-owned, no target calls) ---------- */

static int hexval(int c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* Decodes escapes in place; result is NUL terminated, length in f->n. */
static void unescape(struct field *f) {
    char *r = f->s, *w = f->s;
    while (*r) {
        if (*r != '\\') { *w++ = *r++; continue; }
        r++;
        if (*r == '\\') { *w++ = '\\'; r++; }
        else if (*r == 't') { *w++ = '\t'; r++; }
        else if (*r == 'n') { *w++ = '\n'; r++; }
        else if (*r == 'x' && hexval(r[1]) >= 0 && hexval(r[2]) >= 0) {
            *w++ = (char)(hexval(r[1]) * 16 + hexval(r[2]));
            r += 3;
        } else die("bad escape");
    }
    *w = 0;
    f->n = (size_t)(w - f->s);
}

static unsigned long long parse_u64(const char *s) {
    unsigned long long v = 0;
    int base = 10, any = 0;
    if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) { base = 16; s += 2; }
    for (; *s; s++) {
        int d = hexval(*s);
        if (d < 0 || d >= base) die("bad number");
        if (v > (~0ULL - (unsigned)d) / (unsigned)base) die("number overflow");
        v = v * (unsigned)base + (unsigned)d;
        any = 1;
    }
    if (!any) die("empty number");
    return v;
}

static long long parse_i64(const char *s) {
    if (*s == '-') {
        unsigned long long m = parse_u64(s + 1);
        if (m > (1ULL << 63)) die("number overflow");
        return m == (1ULL << 63) ? (long long)(-9223372036854775807LL - 1) : -(long long)m;
    }
    unsigned long long v = parse_u64(s);
    if (v > 0x7fffffffffffffffULL) die("number overflow");
    return (long long)v;
}

static int parse_errno(const char *s) {
    if (!strcmp(s, "*")) return -1;
    if (!strcmp(s, "0")) return 0;
    if (!strcmp(s, "ERANGE")) return ERANGE;
    if (!strcmp(s, "EINVAL")) return EINVAL;
    die("bad errno name %s", s);
    return 0;
}

static const char *errno_name(int e) {
    static char buf[24];
    if (e == 0) return "0";
    if (e == ERANGE) return "ERANGE";
    if (e == EINVAL) return "EINVAL";
    snprintf(buf, sizeof buf, "%d", e);
    return buf;
}

/* Comma separated ints; empty string is an empty list. */
static size_t parse_ints(const char *s, int *out, size_t max) {
    size_t n = 0;
    char tmp[32];
    while (*s) {
        size_t k = 0;
        while (*s && *s != ',') { if (k + 1 >= sizeof tmp) die("int too long"); tmp[k++] = *s++; }
        tmp[k] = 0;
        if (*s == ',') s++;
        if (n >= max) die("too many ints");
        out[n++] = (int)parse_i64(tmp);
    }
    return n;
}

/* ---------- result recording ---------- */

enum st { PASS, FAIL, UNAVAILABLE };
static const char *const st_name[] = { "PASS", "FAIL", "UNAVAILABLE" };

struct row { char *id, *tag, *src, *op; const char *from; enum st st; char *detail; };
static struct row *rows;
static size_t nrows, caprows;
static char detail[1024];

static int failf(const char *fmt, ...) {
    va_list ap;
    size_t used = strlen(detail);
    if (used + 8 >= sizeof detail) return 0;
    if (used) { strcat(detail, "; "); used += 2; }
    va_start(ap, fmt);
    vsnprintf(detail + used, sizeof detail - used, fmt, ap);
    va_end(ap);
    return 0;
}

static void esc_json(FILE *o, const char *s) {
    fputc('"', o);
    for (; *s; s++) {
        unsigned char c = (unsigned char)*s;
        if (c == '"' || c == '\\') fprintf(o, "\\%c", c);
        else if (c < 0x20 || c >= 0x7f) fprintf(o, "\\u%04x", c);
        else fputc(c, o);
    }
    fputc('"', o);
}

static void show(char *out, size_t cap, const char *p, size_t n) {
    size_t k = 0;
    for (size_t i = 0; i < n && k + 5 < cap; i++) {
        unsigned char c = (unsigned char)p[i];
        if (c >= 0x20 && c < 0x7f && c != '\\') out[k++] = (char)c;
        else k += (size_t)snprintf(out + k, cap - k, "\\x%02x", c);
    }
    out[k] = 0;
}

/* ---------- ops ---------- */

#define NEED(n) do { if (nf != (n)) die("%s wants %d fields, has %d", op, (n), nf); } while (0)
#define HAVE(fn) do { from = T.fn##_from; if (!T.fn) return UNAVAILABLE; } while (0)

static const char *from;

static int check_errno(const char *spec, int got) {
    int want = parse_errno(spec);
    if (want >= 0 && want != got)
        return failf("errno %s, expected %s", errno_name(got), spec);
    return 1;
}

static int check_end(const char *base, const char *end, long long want) {
    if (end - base != want) return failf("end offset %lld, expected %lld", (long long)(end - base), want);
    return 1;
}

static int match_bits(const char *want, uint64_t got, int width) {
    uint64_t sign = 1ULL << (width - 1);
    uint64_t expmask = width == 64 ? 0x7ff0000000000000ULL : 0x7f800000ULL;
    uint64_t fracmask = width == 64 ? 0x000fffffffffffffULL : 0x007fffffULL;
    int isnan = (got & expmask) == expmask && (got & fracmask);
    /* C11 7.22.1.3p4 requires a quiet NaN on these IEEE targets. */
    if (!strcmp(want, "nan")) return isnan && (got & ((fracmask + 1) >> 1));
    if (!strcmp(want, "+nan")) return isnan && !(got & sign);
    if (!strcmp(want, "-nan")) return isnan && (got & sign);
    return got == parse_u64(want);
}

static enum st op_strtod(const char *op, struct field *f, int nf) {
    NEED(4);
    unescape(&f[0]);
    int is_f = !strcmp(op, "strtof");
    char *end = NULL;
    uint64_t bits;
    if (is_f) {
        HAVE(strtof);
        *T.errno_loc() = 0;
        float v = T.strtof(f[0].s, &end);
        uint32_t b; memcpy(&b, &v, 4); bits = b;
    } else {
        HAVE(strtod);
        *T.errno_loc() = 0;
        double v = T.strtod(f[0].s, &end);
        memcpy(&bits, &v, 8);
    }
    int e = *T.errno_loc();
    int ok = 1;
    if (!strcmp(f[2].s, "nan"))
        snprintf(detail, sizeof detail, "observed bits 0x%llx", (unsigned long long)bits);
    if (!match_bits(f[2].s, bits, is_f ? 32 : 64))
        ok = failf(is_f ? "bits 0x%08llx, expected %s" : "bits 0x%016llx, expected %s",
                   (unsigned long long)bits, f[2].s);
    ok &= check_end(f[0].s, end, parse_i64(f[1].s));
    ok &= check_errno(f[3].s, e);
    return ok ? PASS : FAIL;
}

static enum st op_strtoint(const char *op, struct field *f, int nf) {
    NEED(5);
    unescape(&f[0]);
    int base = (int)parse_i64(f[1].s);
    char *end = NULL;
    int ok = 1, e;
    if (!strcmp(op, "strtoll")) {
        HAVE(strtoll);
        *T.errno_loc() = 0;
        long long v = T.strtoll(f[0].s, &end, base);
        e = *T.errno_loc();
        long long w = parse_i64(f[3].s);
        if (v != w) ok = failf("value %lld, expected %lld", v, w);
    } else {
        HAVE(strtoull);
        *T.errno_loc() = 0;
        unsigned long long v = T.strtoull(f[0].s, &end, base);
        e = *T.errno_loc();
        unsigned long long w = parse_u64(f[3].s);
        if (v != w) ok = failf("value %llu, expected %llu", v, w);
    }
    ok &= check_end(f[0].s, end, parse_i64(f[2].s));
    ok &= check_errno(f[4].s, e);
    return ok ? PASS : FAIL;
}

static enum st op_strtonum(const char *op, struct field *f, int nf) {
    NEED(6);
    HAVE(strtonum);
    unescape(&f[0]);
    const char *es = NULL;
    *T.errno_loc() = 0;
    long long v = T.strtonum(f[0].s, parse_i64(f[1].s), parse_i64(f[2].s), &es);
    int e = *T.errno_loc(), ok = 1;
    long long w = parse_i64(f[3].s);
    if (v != w) ok = failf("value %lld, expected %lld", v, w);
    if (!strcmp(f[4].s, "-")) { if (es) ok = failf("errstr \"%s\", expected NULL", es); }
    else if (!es || strcmp(es, f[4].s)) ok = failf("errstr %s%s%s, expected \"%s\"",
                                                es ? "\"" : "", es ? es : "NULL", es ? "\"" : "", f[4].s);
    ok &= check_errno(f[5].s, e);
    return ok ? PASS : FAIL;
}

static enum st op_memmem(const char *op, struct field *f, int nf) {
    NEED(3);
    HAVE(memmem);
    unescape(&f[0]); unescape(&f[1]);
    char *r = T.memmem(f[0].s, f[0].n, f[1].s, f[1].n);
    long long got = r ? (long long)(r - f[0].s) : -1, want = parse_i64(f[2].s);
    if (got != want) return failf("offset %lld, expected %lld", got, want), FAIL;
    return PASS;
}

static enum st op_strnstr(const char *op, struct field *f, int nf) {
    NEED(4);
    HAVE(strnstr);
    unescape(&f[0]); unescape(&f[1]);
    size_t len = (size_t)parse_u64(f[2].s);
    if (len > f[0].n + 1) die("strnstr len beyond buffer");
    char *r = T.strnstr(f[0].s, f[1].s, len);
    long long got = r ? (long long)(r - f[0].s) : -1, want = parse_i64(f[3].s);
    if (got != want) return failf("offset %lld, expected %lld", got, want), FAIL;
    return PASS;
}

#define BUF 16
static enum st op_strlcpy(const char *op, struct field *f, int nf) {
    int cat = !strcmp(op, "strlcat");
    NEED(cat ? 5 : 4);
    if (cat) HAVE(strlcat); else HAVE(strlcpy);
    char dst[BUF + 1];
    memset(dst, '#', BUF);
    dst[BUF] = 0;
    /* strlcpy: SRC SIZE RET DST16; strlcat: INIT SIZE SRC RET DST16 */
    int isrc = cat ? 2 : 0, isize = 1, iret = cat ? 3 : 2, idst = cat ? 4 : 3;
    if (cat) {
        unescape(&f[0]);
        if (f[0].n > BUF) die("init too long");
        memcpy(dst, f[0].s, f[0].n);
    }
    size_t size = (size_t)parse_u64(f[isize].s);
    unescape(&f[isrc]);
    unescape(&f[idst]);
    if (size > BUF || f[idst].n != BUF) die("size > 16 or expected buffer not 16 bytes");
    size_t r = cat ? T.strlcat(dst, f[isrc].s, size) : T.strlcpy(dst, f[isrc].s, size);
    int ok = 1;
    unsigned long long want = parse_u64(f[iret].s);
    if (r != want) ok = failf("returned %zu, expected %llu", r, want);
    if (memcmp(dst, f[idst].s, BUF)) {
        char a[80], b[80];
        show(a, sizeof a, dst, BUF); show(b, sizeof b, f[idst].s, BUF);
        ok = failf("buffer \"%s\", expected \"%s\"", a, b);
    }
    return ok ? PASS : FAIL;
}

static enum st op_strsep(const char *op, struct field *f, int nf) {
    (void)op;
    if (nf < 2) die("strsep wants input and delimiters");
    HAVE(strsep);
    unescape(&f[0]); unescape(&f[1]);
    char *buf = f[0].s, *p = buf;
    int ok = 1;
    for (int k = 2; k < nf; k++) {
        unescape(&f[k]);
        char *r = T.strsep(&p, f[1].s);
        if (!r) return failf("token %d: NULL, expected \"%s\"", k - 2, f[k].s), FAIL;
        if (r < buf || r > buf + f[0].n) return failf("token %d outside the input", k - 2), FAIL;
        if (strcmp(r, f[k].s)) ok = failf("token %d \"%s\", expected \"%s\"", k - 2, r, f[k].s);
    }
    if (p) ok = failf("*stringp not NULL after last token");
    char *r = T.strsep(&p, f[1].s);
    if (r) ok = failf("extra token after end");
    return ok ? PASS : FAIL;
}

static int sgn(int v) { return (v > 0) - (v < 0); }

static enum st op_strcasecmp(const char *op, struct field *f, int nf) {
    int n = !strcmp(op, "strncasecmp");
    NEED(n ? 4 : 3);
    if (n) HAVE(strncasecmp); else HAVE(strcasecmp);
    unescape(&f[0]); unescape(&f[1]);
    int r = n ? T.strncasecmp(f[0].s, f[1].s, (size_t)parse_u64(f[2].s)) : T.strcasecmp(f[0].s, f[1].s);
    int want = (int)parse_i64(f[n ? 3 : 2].s);
    if (sgn(r) != want) return failf("sign %d (returned %d), expected %d", sgn(r), r, want), FAIL;
    return PASS;
}

static enum st op_ffs(const char *op, struct field *f, int nf) {
    NEED(2);
    int fl = !strcmp(op, "fls");
    if (fl) HAVE(fls); else HAVE(ffs);
    int x = (int)(uint32_t)parse_u64(f[0].s);
    int r = fl ? T.fls(x) : T.ffs(x);
    int want = (int)parse_i64(f[1].s);
    if (r != want) return failf("%s(0x%x) = %d, expected %d", op, (unsigned)x, r, want), FAIL;
    return PASS;
}

/* "0-127" or "128-255". */
static void parse_range(const char *s, int *lo, int *hi) {
    if (!strcmp(s, "0-127")) { *lo = 0; *hi = 127; }
    else if (!strcmp(s, "128-255")) { *lo = 128; *hi = 255; }
    else if (!strcmp(s, "0-255")) { *lo = 0; *hi = 255; }
    else die("bad range %s", s);
}

/* ctype CLASS RANGE BITMAP64 EOF(0|1|-) */
static enum st op_ctype(const char *op, struct field *f, int nf) {
    NEED(4);
    int lo, hi;
    parse_range(f[1].s, &lo, &hi);
    f[1] = f[2]; f[2] = f[3];
    int k;
    for (k = 0; k < TGT_NCTYPE; k++) if (!strcmp(f[0].s, tgt_ctype_names[k])) break;
    if (k == TGT_NCTYPE) die("unknown class %s", f[0].s);
    from = T.ctype_from;
    if (!T.ctype[k]) return UNAVAILABLE;
    if (strlen(f[1].s) != 64) die("class bitmap wants 64 hex digits");
    int ok = 1;
    for (int c = lo; c <= hi; c++) {
        int want = (hexval(f[1].s[c / 4]) >> (3 - c % 4)) & 1;
        int got = T.ctype[k](c) != 0;
        if (got != want) ok = failf("is%s(0x%02x) = %d, expected %d", f[0].s, c, got, want);
    }
    if (strcmp(f[2].s, "-")) {
        int want = (int)parse_i64(f[2].s), got = T.ctype[k](T.eof) != 0;
        if (got != want) ok = failf("is%s(EOF) = %d, expected %d", f[0].s, got, want);
    }
    return ok ? PASS : FAIL;
}

/* toupper|tolower RANGE MAP512 EOF|- */
static enum st op_case(const char *op, struct field *f, int nf) {
    NEED(3);
    int lo, hi;
    parse_range(f[0].s, &lo, &hi);
    f[0] = f[1]; f[1] = f[2];
    int up = !strcmp(op, "toupper");
    if (up) HAVE(toupper); else HAVE(tolower);
    if (strlen(f[0].s) != 512) die("case map wants 512 hex digits");
    int ok = 1;
    for (int c = lo; c <= hi; c++) {
        int want = hexval(f[0].s[2 * c]) * 16 + hexval(f[0].s[2 * c + 1]);
        int got = up ? T.toupper(c) : T.tolower(c);
        if (got != want) ok = failf("%s(0x%02x) = 0x%x, expected 0x%02x", op, c, got, want);
    }
    if (!strcmp(f[1].s, "EOF")) {
        int got = up ? T.toupper(T.eof) : T.tolower(T.eof);
        if (got != T.eof) ok = failf("%s(EOF) = %d, expected EOF", op, got);
    } else if (strcmp(f[1].s, "-")) die("case map EOF column must be EOF or -");
    return ok ? PASS : FAIL;
}

/* ---- sorting ---- */

#define MAXN 64
static int cmp_int(const void *a, const void *b) {
    int x = *(const int *)a, y = *(const int *)b;
    return (x > y) - (x < y);
}
struct pair { int k, v; };
static int cmp_pair(const void *a, const void *b) {
    return cmp_int(&((const struct pair *)a)->k, &((const struct pair *)b)->k);
}

struct thunk { int desc; unsigned calls, foreign; };
static struct thunk *cur_thunk;
static int cmp_thunk(void *thunk, const void *a, const void *b) {
    cur_thunk->calls++;
    if (thunk != cur_thunk) { cur_thunk->foreign++; return 0; }
    int r = cmp_int(a, b);
    return ((struct thunk *)thunk)->desc ? -r : r;
}

static int check_ints(const int *got, const int *want, size_t n) {
    for (size_t i = 0; i < n; i++)
        if (got[i] != want[i]) return failf("element %zu is %d, expected %d", i, got[i], want[i]);
    return 1;
}

static enum st op_sort(const char *op, struct field *f, int nf) {
    int a[MAXN], w[MAXN];
    if (!strcmp(op, "qsort")) {
        NEED(2);
        HAVE(qsort);
        size_t n = parse_ints(f[0].s, a, MAXN);
        if (parse_ints(f[1].s, w, MAXN) != n) die("length mismatch");
        T.qsort(a, n, sizeof a[0], cmp_int);
        return check_ints(a, w, n) ? PASS : FAIL;
    }
    if (!strcmp(op, "qsort_r")) {
        NEED(3);
        HAVE(qsort_r);
        size_t n = parse_ints(f[0].s, a, MAXN);
        if (parse_ints(f[2].s, w, MAXN) != n) die("length mismatch");
        struct thunk th = { !strcmp(f[1].s, "desc"), 0, 0 };
        if (!th.desc && strcmp(f[1].s, "asc")) die("qsort_r wants asc or desc");
        cur_thunk = &th;
        T.qsort_r(a, n, sizeof a[0], &th, cmp_thunk);
        cur_thunk = NULL;
        int ok = 1;
        if (th.foreign)
            ok = failf("thunk not first argument in %u of %u comparator calls", th.foreign, th.calls);
        ok &= check_ints(a, w, n);
        return ok ? PASS : FAIL;
    }
    /* heapsort / mergesort: INPUT WIDTH RET ERRNO EXPECTED */
    NEED(5);
    int heap = !strcmp(op, "heapsort");
    if (heap) HAVE(heapsort); else HAVE(mergesort);
    size_t n = parse_ints(f[0].s, a, MAXN);
    if (parse_ints(f[4].s, w, MAXN) != n) die("length mismatch");
    size_t width = (size_t)parse_u64(f[1].s);
    if (width > sizeof a[0] || (width && n * width > sizeof a)) die("bad width");
    *T.errno_loc() = 0;
    int r = heap ? T.heapsort(a, width ? n * sizeof a[0] / width : n, width, cmp_int)
                 : T.mergesort(a, width ? n * sizeof a[0] / width : n, width, cmp_int);
    int e = *T.errno_loc(), ok = 1;
    int want = (int)parse_i64(f[2].s);
    if (r != want) ok = failf("returned %d, expected %d", r, want);
    if (want != 0) ok &= check_errno(f[3].s, e);
    ok &= check_ints(a, w, n);
    return ok ? PASS : FAIL;
}

/* mergesort_stable / heapsort pairs: "k:v,k:v" by key only. */
static size_t parse_pairs(char *s, struct pair *p, size_t max) {
    size_t n = 0;
    while (*s) {
        char *c = strchr(s, ','), *colon;
        if (c) *c = 0;
        colon = strchr(s, ':');
        if (!colon || n >= max) die("bad pair list");
        *colon = 0;
        p[n].k = (int)parse_i64(s);
        p[n].v = (int)parse_i64(colon + 1);
        n++;
        if (!c) break;
        s = c + 1;
    }
    return n;
}

static enum st op_stable(const char *op, struct field *f, int nf) {
    NEED(2);
    HAVE(mergesort);
    struct pair a[MAXN], w[MAXN];
    size_t n = parse_pairs(f[0].s, a, MAXN);
    if (parse_pairs(f[1].s, w, MAXN) != n) die("length mismatch");
    int r = T.mergesort(a, n, sizeof a[0], cmp_pair), ok = 1;
    if (r) ok = failf("returned %d", r);
    for (size_t i = 0; i < n && ok; i++)
        if (a[i].k != w[i].k || a[i].v != w[i].v)
            ok = failf("element %zu is %d:%d, expected %d:%d", i, a[i].k, a[i].v, w[i].k, w[i].v);
    return ok ? PASS : FAIL;
}

struct opdef { const char *name; enum st (*fn)(const char *, struct field *, int); };
static const struct opdef ops[] = {
    { "strtod", op_strtod }, { "strtof", op_strtod },
    { "strtoll", op_strtoint }, { "strtoull", op_strtoint },
    { "strtonum", op_strtonum },
    { "memmem", op_memmem }, { "strnstr", op_strnstr },
    { "strlcpy", op_strlcpy }, { "strlcat", op_strlcpy },
    { "strsep", op_strsep },
    { "strcasecmp", op_strcasecmp }, { "strncasecmp", op_strcasecmp },
    { "ffs", op_ffs }, { "fls", op_ffs },
    { "ctype", op_ctype }, { "toupper", op_case }, { "tolower", op_case },
    { "qsort", op_sort }, { "qsort_r", op_sort }, { "heapsort", op_sort }, { "mergesort", op_sort },
    { "mergesort_stable", op_stable },
};

static char *xstrdup(const char *s) {
    size_t n = strlen(s) + 1;
    char *d = malloc(n);
    if (!d) { perror("malloc"); exit(2); }
    return memcpy(d, s, n);
}

/* Host coverage follows the ticket's libbsd surface. Explicit controls
 * may exercise a missing interface, but never count as native providers. */
static int host_darwin(const char *op) {
    if (T.control_op && !strcmp(T.control_op, op)) return 1;
    return !strcmp(op, "strlcpy") || !strcmp(op, "strlcat") ||
           !strcmp(op, "strnstr") || !strcmp(op, "strtonum") ||
           !strcmp(op, "heapsort") || !strcmp(op, "mergesort") ||
           !strcmp(op, "mergesort_stable");
}

int main(int argc, char **argv) {
    const char *report = NULL, *backend = "unnamed";
    int i;
    for (i = 1; i + 1 < argc; i++) {
        if (!strcmp(argv[i], "--report")) report = argv[++i];
        else if (!strcmp(argv[i], "--backend")) backend = argv[++i];
        else break;
    }
    if (i >= argc) {
        fprintf(stderr, "usage: runner [--backend NAME] [--report FILE.json] VECTORS.tsv...\n");
        return 2;
    }
    tgt_provide(&T);
    tgt_shim(&T);

    static char line[MAXLINE];
    size_t counts[3] = { 0, 0, 0 };
    for (; i < argc; i++) {
    vec_path = argv[i];
    lineno = 0;
    FILE *in = fopen(vec_path, "r");
    if (!in) { perror(vec_path); return 2; }
    while (fgets(line, sizeof line, in)) {
        lineno++;
        size_t len = strlen(line);
        if (len && line[len - 1] == '\n') line[--len] = 0;
        else if (len == sizeof line - 1) die("line too long");
        if (!len || line[0] == '#') continue;
        struct field f[MAXF];
        int nf = 0;
        char *p = line;
        for (;;) {
            if (nf == MAXF) die("too many fields");
            f[nf].s = p;
            char *tab = strchr(p, '\t');
            if (tab) *tab = 0;
            f[nf].n = strlen(p);
            nf++;
            if (!tab) break;
            p = tab + 1;
        }
        if (nf < 4) die("row wants id, tag, source, op");
        const struct opdef *d = NULL;
        for (size_t k = 0; k < sizeof ops / sizeof ops[0]; k++)
            if (!strcmp(ops[k].name, f[3].s)) d = &ops[k];
        if (!d) die("unknown op %s", f[3].s);
        if (strcmp(f[1].s, "iso") && strcmp(f[1].s, "posix") && strcmp(f[1].s, "darwin"))
            die("tag must be iso, posix or darwin");
        for (size_t k = 0; k < nrows; k++)
            if (!strcmp(rows[k].id, f[0].s)) die("duplicate id %s", f[0].s);

        detail[0] = 0;
        from = NULL;
        struct row r = { xstrdup(f[0].s), xstrdup(f[1].s), xstrdup(f[2].s), xstrdup(f[3].s), NULL, PASS, NULL };
        if (T.host && !strcmp(r.tag, "darwin") && !host_darwin(r.op)) {
            r.st = UNAVAILABLE;
            strcpy(detail, "guest-only");
        } else {
            r.st = d->fn(f[3].s, f + 4, nf - 4);
        }
        r.from = from ? from : "none";
        if (r.st == FAIL && !detail[0]) strcpy(detail, "mismatch");
        r.detail = xstrdup(detail);
        counts[r.st]++;
        printf("%-11s %-42s %-6s %-7s%s%s\n", st_name[r.st], r.id, r.tag, r.from,
               r.detail[0] ? " : " : "", r.detail);
        if (nrows == caprows) {
            caprows = caprows ? caprows * 2 : 256;
            rows = realloc(rows, caprows * sizeof *rows);
            if (!rows) { perror("realloc"); return 2; }
        }
        rows[nrows++] = r;
    }
    fclose(in);
    }
    printf("L05-4 %s: pass=%zu fail=%zu unavailable=%zu\n", backend,
           counts[PASS], counts[FAIL], counts[UNAVAILABLE]);

    if (report) {
        FILE *o = fopen(report, "w");
        if (!o) { perror(report); return 2; }
        fprintf(o, "{\"v\":0,\"ticket\":\"L05-4\",\"backend\":");
        esc_json(o, backend);
        fprintf(o, ",\"summary\":{\"pass\":%zu,\"fail\":%zu,\"unavailable\":%zu},\"rows\":[\n",
                counts[PASS], counts[FAIL], counts[UNAVAILABLE]);
        for (size_t k = 0; k < nrows; k++) {
            fprintf(o, " {\"id\":"); esc_json(o, rows[k].id);
            fprintf(o, ",\"tag\":"); esc_json(o, rows[k].tag);
            fprintf(o, ",\"source\":"); esc_json(o, rows[k].src);
            fprintf(o, ",\"op\":"); esc_json(o, rows[k].op);
            fprintf(o, ",\"provider\":"); esc_json(o, rows[k].from);
            fprintf(o, ",\"status\":\"%s\",\"detail\":", st_name[rows[k].st]);
            esc_json(o, rows[k].detail);
            fprintf(o, "}%s\n", k + 1 < nrows ? "," : "");
        }
        fprintf(o, "]}\n");
        if (fclose(o)) { perror(report); return 2; }
    }
    return counts[FAIL] ? 1 : 0;
}
