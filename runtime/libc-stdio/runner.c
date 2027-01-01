/*
 * L05-3 stdio behaviour runner. Original code, Apache-2.0.
 *
 * Reads vectors.tsv, runs each row against the C library it was linked
 * with, and writes one JSON line per row to stdout. The runner never uses
 * stdio for its own bookkeeping or report: transcripts are built with the
 * helpers below and the report goes out through write(2). A broken
 * snprintf or ungetc in the library under test can therefore fail rows but
 * cannot corrupt the report.
 *
 * Build switches (see check.sh):
 *   -DTIROL_DARWIN      native Darwin libc: every darwin row runs
 *   -DHAVE_LIBBSD       libbsd stand-in: fgetln, funopen, fpurge
 *   -DRUNNER_LABEL=".." label written in the header record
 */
#define _GNU_SOURCE 1
#define _DARWIN_C_SOURCE 1
#include <errno.h>
#include <fcntl.h>
#include <float.h>
#include <math.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <wchar.h>
#ifdef HAVE_LIBBSD
#include <bsd/stdio.h>
#endif
#ifdef __GLIBC__
#include <gnu/libc-version.h>
#endif

#ifndef RUNNER_LABEL
#define RUNNER_LABEL "unlabelled"
#endif

#if defined(TIROL_DARWIN) || defined(HAVE_LIBBSD)
#define HAVE_FGETLN 1
#define HAVE_FUNOPEN 1
#define HAVE_FPURGE 1
#endif
#if defined(TIROL_DARWIN)
#define HAVE_ASPRINTF 1
#endif

/* Capabilities this build provides to darwin rows. */
static const char *const caps[] = {
#ifdef TIROL_DARWIN
    "darwin-printf", "darwin-abi",
#endif
#ifdef HAVE_FGETLN
    "fgetln",
#endif
#ifdef HAVE_FUNOPEN
    "funopen",
#endif
#ifdef HAVE_FPURGE
    "fpurge",
#endif
#ifdef HAVE_ASPRINTF
    "asprintf",
#endif
    0};

/* ---- transcript buffer (no stdio) ---------------------------------- */

typedef struct {
    char b[1024];
    size_t n;
} Tx;

static void tx_raw(Tx *t, const char *s, size_t n) {
    for (size_t i = 0; i < n && t->n + 1 < sizeof t->b; i++) t->b[t->n++] = s[i];
    t->b[t->n] = 0;
}
static void tx_s(Tx *t, const char *s) { tx_raw(t, s, strlen(s)); }
static void tx_ch(Tx *t, char c) { tx_raw(t, &c, 1); }
/* Escaped bytes: printable ASCII except '\\' as is, \n, \t, \\, else \xHH. */
static void tx_esc(Tx *t, const char *s, size_t n) {
    static const char hx[] = "0123456789abcdef";
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c == '\\') tx_s(t, "\\\\");
        else if (c == '\n') tx_s(t, "\\n");
        else if (c == '\t') tx_s(t, "\\t");
        else if (c >= 0x20 && c < 0x7f) tx_ch(t, (char)c);
        else { char e[4] = {'\\', 'x', hx[c >> 4], hx[c & 15]}; tx_raw(t, e, 4); }
    }
}
static void tx_i(Tx *t, long long v) {
    char d[24];
    int k = 0;
    unsigned long long u = v < 0 ? 0ull - (unsigned long long)v : (unsigned long long)v;
    do { d[k++] = (char)('0' + u % 10); u /= 10; } while (u);
    if (v < 0) tx_ch(t, '-');
    while (k) tx_ch(t, d[--k]);
}
static void tx_hex64(Tx *t, uint64_t v) {
    static const char hx[] = "0123456789abcdef";
    tx_s(t, "0x");
    for (int s = 60; s >= 0; s -= 4) tx_ch(t, hx[(v >> s) & 15]);
}
/* A character result from fgetc/ungetc: the byte escaped, or -1 for EOF. */
static void tx_c(Tx *t, int c) {
    if (c == EOF) { tx_s(t, "-1"); return; }
    char b = (char)c;
    tx_esc(t, &b, 1);
}
#define SEP(t) tx_ch(t, ',')

/* ---- row model ------------------------------------------------------ */

enum { F_ID, F_TAG, F_NEEDS, F_OP, F_A1, F_A2, F_A3, F_EXPECT, F_SOURCE, NF };

typedef struct {
    char *f[NF];
} Row;

/* Decode \\, \t, \n, \xHH in place; "-" alone means the empty string. */
static size_t unescape(char *s) {
    if (s[0] == '-' && s[1] == 0) { s[0] = 0; return 0; }
    char *w = s;
    for (char *r = s; *r; r++) {
        if (*r != '\\' || !r[1]) { *w++ = *r; continue; }
        r++;
        if (*r == 'n') *w++ = '\n';
        else if (*r == 't') *w++ = '\t';
        else if (*r == 'x' && r[1] && r[2]) {
            char h[3] = {r[1], r[2], 0};
            *w++ = (char)strtol(h, 0, 16);
            r += 2;
        } else *w++ = *r;
    }
    *w = 0;
    return (size_t)(w - s);
}

/* ---- printf family -------------------------------------------------- */

typedef union {
    int i;
    long l;
    double d;
    long double L;
    void *p;
} Arg;

typedef int (*PrintFn)(char *, size_t, const char *, ...);

static int via_snprintf(char *b, size_t n, const char *f, ...);
static int via_vsnprintf(char *b, size_t n, const char *f, ...);
static int via_sprintf(char *b, size_t n, const char *f, ...);

/* Call fn with up to three typed variadic arguments. Classes:
 * i int, l long, d double, L long double, p pointer. */
#define A_i(k) a[k].i
#define A_l(k) a[k].l
#define A_d(k) a[k].d
#define A_L(k) a[k].L
#define A_p(k) a[k].p
#define C1(x) if (!strcmp(sig, #x)) return fn(b, n, f, A_##x(0));
#define C2(x, y) if (!strcmp(sig, #x #y)) return fn(b, n, f, A_##x(0), A_##y(1));
#define C3(x, y, z) if (!strcmp(sig, #x #y #z)) return fn(b, n, f, A_##x(0), A_##y(1), A_##z(2));
#define EACH1(M) M(i) M(l) M(d) M(L) M(p)
#define EACH2(M, x) M(x, i) M(x, l) M(x, d) M(x, L) M(x, p)
#define EACH3(M, x, y) M(x, y, i) M(x, y, l) M(x, y, d) M(x, y, L) M(x, y, p)
#define R2(x) EACH2(C2, x)
#define R3b(x, y) EACH3(C3, x, y)
#define R3(x) EACH2(R3b, x)

static int call_print(PrintFn fn, char *b, size_t n, const char *f, const char *sig, Arg *a) {
    if (!*sig) return fn(b, n, f);
    EACH1(C1)
    EACH1(R2)
    EACH1(R3)
    return -1000;
}

typedef struct {
    Arg a[3];
    char sig[4];
    int nargc; /* arguments that are %n targets */
    int nval[3];
    wchar_t wbuf[3][32];
    char sbuf[3][64];
} ArgSet;

/* Parse "i:42|d:1.5|s:abc|ls:hi|n|l:-5|L:0.1|u:7|c:65". Returns 0 on error. */
static int parse_args(char *spec, ArgSet *as) {
    memset(as, 0, sizeof *as);
    int k = 0;
    char *save = 0;
    if (!*spec) return 1;
    for (char *tok = strtok_r(spec, "|", &save); tok; tok = strtok_r(0, "|", &save)) {
        if (k >= 3) return 0;
        char *v = strchr(tok, ':');
        if (v) *v++ = 0;
        char c;
        if (!strcmp(tok, "i") || !strcmp(tok, "c")) { as->a[k].i = (int)strtol(v, 0, 0); c = 'i'; }
        else if (!strcmp(tok, "u")) { as->a[k].i = (int)(unsigned)strtoul(v, 0, 0); c = 'i'; }
        else if (!strcmp(tok, "l")) { as->a[k].l = strtol(v, 0, 0); c = 'l'; }
        else if (!strcmp(tok, "d")) {
            if (!strcmp(v, "inf")) as->a[k].d = INFINITY;
            else if (!strcmp(v, "-inf")) as->a[k].d = -INFINITY;
            else as->a[k].d = strtod(v, 0);
            c = 'd';
        } else if (!strcmp(tok, "L")) { as->a[k].L = strtold(v, 0); c = 'L'; }
        else if (!strcmp(tok, "s")) {
            strncpy(as->sbuf[k], v, sizeof as->sbuf[k] - 1);
            as->a[k].p = as->sbuf[k];
            c = 'p';
        } else if (!strcmp(tok, "ls")) {
            size_t j = 0;
            for (; v[j] && j < 31; j++) as->wbuf[k][j] = (wchar_t)(unsigned char)v[j];
            as->wbuf[k][j] = 0;
            as->a[k].p = as->wbuf[k];
            c = 'p';
        } else if (!strcmp(tok, "n")) {
            as->nval[k] = -99;
            as->a[k].p = &as->nval[k];
            as->nargc |= 1 << k;
            c = 'p';
        } else return 0;
        as->sig[k++] = c;
    }
    return 1;
}

static int via_snprintf(char *b, size_t n, const char *f, ...) {
    (void)b; (void)n; (void)f;
    return -1000; /* never called: snprintf is passed directly */
}
static int via_vsnprintf(char *b, size_t n, const char *f, ...) {
    va_list ap;
    va_start(ap, f);
    int r = vsnprintf(b, n, f, ap);
    va_end(ap);
    return r;
}
static int via_sprintf(char *b, size_t n, const char *f, ...) {
    (void)n;
    va_list ap;
    va_start(ap, f);
    int r = vsprintf(b, f, ap);
    va_end(ap);
    return r;
}
#ifdef HAVE_ASPRINTF
static char *asp_out;
static int via_asprintf(char *b, size_t n, const char *f, ...) {
    (void)b; (void)n;
    va_list ap;
    va_start(ap, f);
    int r = vasprintf(&asp_out, f, ap);
    va_end(ap);
    return r;
}
#endif

/* a1 = size ("null0" passes NULL,0), a2 = format, a3 = args.
 * Transcript: ret:buffer[;n=<values of %n targets>] */
static int op_print(const char *op, Row *r, Tx *t) {
    char buf[256];
    memset(buf, 0x7e, sizeof buf);
    ArgSet as;
    if (!parse_args(r->f[F_A3], &as)) return -1;
    size_t n = sizeof buf;
    char *bp = buf;
    if (!strcmp(r->f[F_A1], "null0")) { bp = 0; n = 0; }
    else if (*r->f[F_A1]) n = (size_t)strtoul(r->f[F_A1], 0, 10);
    if (n > sizeof buf) return -1;
    PrintFn fn;
    if (!strcmp(op, "snprintf")) fn = (PrintFn)snprintf;
    else if (!strcmp(op, "vsnprintf")) fn = via_vsnprintf;
    else if (!strcmp(op, "sprintf")) fn = via_sprintf;
#ifdef HAVE_ASPRINTF
    else if (!strcmp(op, "asprintf")) fn = via_asprintf;
#endif
    else return -2;
    (void)via_snprintf;
    int ret = call_print(fn, bp, n, r->f[F_A2], as.sig, as.a);
    if (ret == -1000) return -1;
    tx_i(t, ret);
    tx_ch(t, ':');
#ifdef HAVE_ASPRINTF
    if (fn == via_asprintf) {
        if (asp_out) tx_esc(t, asp_out, strlen(asp_out));
        else tx_s(t, "NULL");
        free(asp_out);
        asp_out = 0;
    } else
#endif
    if (bp && n && ret >= 0) {
        /* Written bytes: min(ret, n - 1) for snprintf-like calls. */
        size_t w = (size_t)ret < n ? (size_t)ret : n - 1;
        tx_esc(t, buf, w);
        if (buf[w] != 0) tx_s(t, "<no-NUL>");
    }
    for (int k = 0; k < 3; k++)
        if (as.nargc & (1 << k)) { tx_s(t, ";n="); tx_i(t, as.nval[k]); }
    return 0;
}

/* ---- scanf ---------------------------------------------------------- */

/* a1 = input, a2 = format, a3 = target types "i,s,..." (up to 4):
 * i int, l long, u unsigned, d double, f float, s char[64], c char[64], n int.
 * Every target starts as a sentinel (-99 / 0x7e bytes / NaN bits) and is
 * reported whether or not it was assigned. Floats report their bits. */
static int op_sscanf(Row *r, Tx *t) {
    struct { int i; long l; unsigned u; double d; float f; char s[64]; } v[4];
    void *p[4];
    char types[4] = {0};
    int k = 0;
    char *save = 0;
    memset(v, 0, sizeof v);
    for (char *tok = *r->f[F_A3] ? strtok_r(r->f[F_A3], ",", &save) : 0; tok; tok = strtok_r(0, ",", &save)) {
        if (k >= 4 || strlen(tok) != 1) return -1;
        types[k] = tok[0];
        v[k].i = -99; v[k].l = -99; v[k].u = 99;
        uint64_t nanb = 0x7ff4000000000099ull;
        memcpy(&v[k].d, &nanb, 8);
        uint32_t nanf = 0x7fa00099u;
        memcpy(&v[k].f, &nanf, 4);
        switch (tok[0]) {
        case 'i': case 'n': p[k] = &v[k].i; break;
        case 'l': p[k] = &v[k].l; break;
        case 'u': p[k] = &v[k].u; break;
        case 'd': p[k] = &v[k].d; break;
        case 'f': p[k] = &v[k].f; break;
        case 's': case 'c': p[k] = v[k].s; break;
        default: return -1;
        }
        k++;
    }
    for (int j = k; j < 4; j++) p[j] = &v[j];
    /* Excess arguments are evaluated and ignored (C11 7.21.6.2p2). */
    int ret = sscanf(r->f[F_A1], r->f[F_A2], p[0], p[1], p[2], p[3]);
    tx_i(t, ret);
    tx_ch(t, ':');
    for (int j = 0; j < k; j++) {
        if (j) SEP(t);
        uint64_t bits;
        uint32_t fb;
        switch (types[j]) {
        case 'i': case 'n': tx_i(t, v[j].i); break;
        case 'l': tx_i(t, v[j].l); break;
        case 'u': tx_i(t, v[j].u); break;
        case 'd': memcpy(&bits, &v[j].d, 8); tx_hex64(t, bits); break;
        case 'f': memcpy(&fb, &v[j].f, 4); tx_hex64(t, fb); break;
        case 's': case 'c': tx_esc(t, v[j].s, strnlen(v[j].s, sizeof v[j].s)); break;
        }
    }
    return 0;
}

/* ---- procedural cases ------------------------------------------------ */

static char tmpdir[256];

/* A scratch file holding `content`; returns its path in `path`. */
static int scratch(char *path, size_t cap, const char *content) {
    static int seq;
    size_t dl = strlen(tmpdir);
    if (dl + 32 > cap) return -1;
    memcpy(path, tmpdir, dl);
    memcpy(path + dl, "/l053-XXXXXX", 13);
    (void)seq;
    int fd = mkstemp(path);
    if (fd < 0) return -1;
    size_t n = strlen(content);
    if (write(fd, content, n) != (ssize_t)n) { close(fd); return -1; }
    close(fd);
    return 0;
}

/* Bytes currently readable from a non-blocking pipe end (drained). */
static int drain(int fd, char *out, int cap) {
    int got = 0;
    for (;;) {
        ssize_t n = read(fd, out + got, (size_t)(cap - got));
        if (n <= 0) break;
        got += (int)n;
        if (got == cap) break;
    }
    return got;
}

static FILE *pipe_writer(int p[2]) {
    if (pipe(p)) return 0;
    fcntl(p[0], F_SETFL, O_NONBLOCK);
    return fdopen(p[1], "w");
}

static FILE *file_with(const char *content) {
    FILE *f = tmpfile();
    if (!f) return 0;
    fputs(content, f);
    fflush(f);
    rewind(f);
    return f;
}

/* setvbuf _IOFBF: output stays in the buffer until fflush. The buffer is
 * 1 KiB: glibc writes straight through when a user buffer is under 128
 * bytes, which ISO permits (buffering is only "intended", 7.21.3p3). */
static int p_setvbuf_full(Tx *t) {
    int p[2];
    static char sb[1024];
    char rb[16];
    FILE *w = pipe_writer(p);
    if (!w) return -1;
    tx_i(t, setvbuf(w, sb, _IOFBF, sizeof sb)); SEP(t);
    fputs("ab\n", w);
    tx_i(t, drain(p[0], rb, sizeof rb)); SEP(t);
    tx_i(t, fflush(w)); SEP(t);
    tx_i(t, drain(p[0], rb, sizeof rb));
    fclose(w); close(p[0]);
    return 0;
}

/* setvbuf _IOLBF: output is delivered when a newline is written. */
static int p_setvbuf_line(Tx *t) {
    int p[2];
    static char sb[1024];
    char rb[16];
    FILE *w = pipe_writer(p);
    if (!w) return -1;
    tx_i(t, setvbuf(w, sb, _IOLBF, sizeof sb)); SEP(t);
    fputs("ab", w);
    tx_i(t, drain(p[0], rb, sizeof rb)); SEP(t);
    fputs("c\n", w);
    tx_i(t, drain(p[0], rb, sizeof rb));
    fclose(w); close(p[0]);
    return 0;
}

/* setvbuf _IONBF: each byte is delivered as soon as it is written. */
static int p_setvbuf_none(Tx *t) {
    int p[2];
    char rb[16];
    FILE *w = pipe_writer(p);
    if (!w) return -1;
    tx_i(t, setvbuf(w, 0, _IONBF, 0)); SEP(t);
    fputc('a', w);
    tx_i(t, drain(p[0], rb, sizeof rb));
    fclose(w); close(p[0]);
    return 0;
}

/* setvbuf with an invalid mode returns nonzero. */
static int p_setvbuf_invalid(Tx *t) {
    FILE *f = tmpfile();
    if (!f) return -1;
    tx_i(t, setvbuf(f, 0, _IOFBF + _IOLBF + _IONBF + 7, 0) != 0);
    fclose(f);
    return 0;
}

/* ungetc pushback is read back before the file data. */
static int p_ungetc_read(Tx *t) {
    FILE *f = file_with("abc");
    if (!f) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, ungetc('X', f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f));
    fclose(f);
    return 0;
}

/* A successful fseek discards pushed-back characters. */
static int p_ungetc_fseek(Tx *t) {
    FILE *f = file_with("abc");
    if (!f) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, ungetc('X', f)); SEP(t);
    tx_i(t, fseek(f, 1, SEEK_SET)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f));
    fclose(f);
    return 0;
}

/* fseek relative to the current position counts the pushback (SEEK_CUR
 * after ungetc on a binary stream), then discards it. */
static int p_ungetc_fseek_cur(Tx *t) {
    FILE *f = file_with("abcd");
    if (!f) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, ungetc('X', f)); SEP(t);
    tx_i(t, fseek(f, 0, SEEK_CUR)); SEP(t);
    tx_c(t, fgetc(f));
    fclose(f);
    return 0;
}

/* ftell after ungetc on a binary stream is decremented. */
static int p_ungetc_ftell(Tx *t) {
    FILE *f = file_with("abc");
    if (!f) return -1;
    fgetc(f); fgetc(f);
    tx_c(t, ungetc('Q', f)); SEP(t);
    tx_i(t, ftell(f));
    fclose(f);
    return 0;
}

/* ungetc(EOF) fails and leaves the stream unchanged. */
static int p_ungetc_eof(Tx *t) {
    FILE *f = file_with("a");
    if (!f) return -1;
    tx_c(t, ungetc(EOF, f)); SEP(t);
    tx_c(t, fgetc(f));
    fclose(f);
    return 0;
}

/* ungetc clears the end-of-file indicator. */
static int p_ungetc_clears_eof(Tx *t) {
    FILE *f = file_with("a");
    if (!f) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_i(t, feof(f) != 0); SEP(t);
    tx_c(t, ungetc('z', f)); SEP(t);
    tx_i(t, feof(f) != 0); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f));
    fclose(f);
    return 0;
}

/* fflush on a seekable input stream sets the descriptor offset to the
 * stream position. */
static int p_fflush_input(Tx *t) {
    FILE *f = file_with("abcdef");
    if (!f) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    tx_i(t, fflush(f)); SEP(t);
    tx_i(t, (long long)lseek(fileno(f), 0, SEEK_CUR)); SEP(t);
    tx_c(t, fgetc(f));
    fclose(f);
    return 0;
}

/* fflush on an input stream discards ungetc pushback. */
static int p_fflush_input_ungetc(Tx *t) {
    FILE *f = file_with("abcdef");
    if (!f) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, ungetc('Z', f)); SEP(t);
    tx_i(t, fflush(f)); SEP(t);
    tx_i(t, (long long)lseek(fileno(f), 0, SEEK_CUR)); SEP(t);
    tx_c(t, fgetc(f));
    fclose(f);
    return 0;
}

/* End-of-file is sticky: data appended later is not read until clearerr. */
static int p_eof_sticky(Tx *t) {
    char path[300];
    if (scratch(path, sizeof path, "a")) return -1;
    FILE *f = fopen(path, "r");
    int w = open(path, O_WRONLY | O_APPEND);
    unlink(path);
    if (!f || w < 0) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_i(t, feof(f) != 0); SEP(t);
    tx_i(t, ferror(f) != 0); SEP(t);
    if (write(w, "b", 1) != 1) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    clearerr(f);
    tx_i(t, feof(f) != 0); SEP(t);
    tx_c(t, fgetc(f));
    fclose(f); close(w);
    return 0;
}

/* Writing to a read-only stream fails and sets the error indicator. */
static int p_ferror_readonly(Tx *t) {
    char path[300];
    if (scratch(path, sizeof path, "a")) return -1;
    FILE *f = fopen(path, "r");
    unlink(path);
    if (!f) return -1;
    tx_c(t, fputc('x', f)); SEP(t);
    tx_i(t, ferror(f) != 0); SEP(t);
    tx_i(t, feof(f) != 0); SEP(t);
    clearerr(f);
    tx_i(t, ferror(f) != 0);
    fclose(f);
    return 0;
}

static int p_fmemopen_read(Tx *t) {
    char b[] = "abc";
    FILE *f = fmemopen(b, 3, "r");
    if (!f) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_i(t, ftell(f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_i(t, feof(f) != 0);
    fclose(f);
    return 0;
}

/* Closing a write stream writes a NUL at the current position. */
static int p_fmemopen_write(Tx *t) {
    char b[8];
    memset(b, 'X', sizeof b);
    FILE *f = fmemopen(b, sizeof b, "w");
    if (!f) return -1;
    tx_i(t, fputs("hi", f) >= 0); SEP(t);
    tx_i(t, fclose(f)); SEP(t);
    tx_esc(t, b, 4);
    return 0;
}

static int p_open_memstream(Tx *t) {
    char *p = 0;
    size_t n = 99;
    FILE *f = open_memstream(&p, &n);
    if (!f) return -1;
    fputs("abc", f);
    tx_i(t, fflush(f)); SEP(t);
    tx_i(t, (long long)n); SEP(t);
    tx_esc(t, p, n + 1); SEP(t);
    fputs("de", f);
    tx_i(t, fclose(f)); SEP(t);
    tx_i(t, (long long)n); SEP(t);
    tx_esc(t, p, n + 1);
    free(p);
    return 0;
}

#ifdef HAVE_FGETLN
static int p_fgetln(Tx *t) {
    FILE *f = file_with("ab\ncd");
    if (!f) return -1;
    for (int i = 0; i < 3; i++) {
        size_t len = 77;
        char *l = fgetln(f, &len);
        if (i) SEP(t);
        if (!l) { tx_s(t, "NULL"); continue; }
        tx_i(t, (long long)len);
        tx_ch(t, ':');
        tx_esc(t, l, len);
    }
    SEP(t);
    tx_i(t, feof(f) != 0); SEP(t);
    tx_i(t, ferror(f) != 0);
    fclose(f);
    return 0;
}
#endif

#ifdef HAVE_FUNOPEN
typedef struct {
    char data[16];
    int pos, len, closed;
} Cookie;
static int ck_read(void *c, char *b, int n) {
    Cookie *k = c;
    int m = k->len - k->pos;
    if (m > n) m = n;
    memcpy(b, k->data + k->pos, (size_t)m);
    k->pos += m;
    return m;
}
static int ck_write(void *c, const char *b, int n) {
    Cookie *k = c;
    int m = (int)sizeof k->data - 1 - k->len;
    if (m > n) m = n;
    memcpy(k->data + k->len, b, (size_t)m);
    k->len += m;
    return m;
}
static int ck_close(void *c) { ((Cookie *)c)->closed++; return 0; }

static int p_funopen_read(Tx *t) {
    Cookie k = {"xyz", 0, 3, 0};
    FILE *f = funopen(&k, ck_read, 0, 0, ck_close);
    if (!f) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, fgetc(f)); SEP(t);
    tx_i(t, feof(f) != 0); SEP(t);
    tx_i(t, fclose(f)); SEP(t);
    tx_i(t, k.closed);
    return 0;
}

static int p_funopen_write(Tx *t) {
    Cookie k = {"", 0, 0, 0};
    FILE *f = funopen(&k, 0, ck_write, 0, ck_close);
    if (!f) return -1;
    fputs("hello", f);
    tx_i(t, k.closed); SEP(t);
    tx_i(t, fclose(f)); SEP(t);
    tx_i(t, k.closed); SEP(t);
    tx_esc(t, k.data, (size_t)k.len);
    return 0;
}

/* Omitting writefn makes writes fail. */
static int p_funopen_nowrite(Tx *t) {
    Cookie k = {"xyz", 0, 3, 0};
    FILE *f = funopen(&k, ck_read, 0, 0, ck_close);
    if (!f) return -1;
    tx_c(t, fputc('q', f)); SEP(t);
    tx_i(t, ferror(f) != 0);
    fclose(f);
    return 0;
}
#endif

#ifdef HAVE_FPURGE
/* fpurge discards buffered input, including ungetc pushback. */
static int p_fpurge_ungetc(Tx *t) {
    int p[2];
    if (pipe(p)) return -1;
    if (write(p[1], "abc", 3) != 3) return -1;
    close(p[1]);
    FILE *f = fdopen(p[0], "r");
    if (!f) return -1;
    tx_c(t, fgetc(f)); SEP(t);
    tx_c(t, ungetc('Z', f)); SEP(t);
    tx_i(t, fpurge(f)); SEP(t);
    tx_c(t, fgetc(f));
    fclose(f);
    return 0;
}

/* fpurge discards unwritten output. */
static int p_fpurge_output(Tx *t) {
    int p[2];
    static char sb[1024];
    char rb[16];
    FILE *w = pipe_writer(p);
    if (!w) return -1;
    setvbuf(w, sb, _IOFBF, sizeof sb);
    fputs("xy", w);
    tx_i(t, fpurge(w)); SEP(t);
    tx_i(t, fclose(w)); SEP(t);
    tx_i(t, drain(p[0], rb, sizeof rb));
    close(p[0]);
    return 0;
}
#endif

/* Darwin arm64: long double has the double format. */
static int p_long_double_format(Tx *t) {
    tx_i(t, (long long)sizeof(long double)); SEP(t);
    tx_i(t, LDBL_MANT_DIG); SEP(t);
    tx_i(t, LDBL_MAX_EXP);
    return 0;
}

/* %a output is exact: strtod of it gives back the same bits. a2 = value. */
static int p_a_roundtrip(Row *r, Tx *t) {
    char b[64];
    double v = strtod(r->f[F_A2], 0), w;
    int n = snprintf(b, sizeof b, "%a", v);
    w = strtod(b, 0);
    tx_i(t, n > 0 && (size_t)n < sizeof b); SEP(t);
    tx_i(t, memcmp(&v, &w, sizeof v) == 0);
    return 0;
}

typedef struct {
    const char *name;
    int (*fn)(Tx *);
} Proc;

static const Proc procs[] = {
    {"setvbuf_full", p_setvbuf_full},
    {"setvbuf_line", p_setvbuf_line},
    {"setvbuf_none", p_setvbuf_none},
    {"setvbuf_invalid", p_setvbuf_invalid},
    {"ungetc_read", p_ungetc_read},
    {"ungetc_fseek", p_ungetc_fseek},
    {"ungetc_fseek_cur", p_ungetc_fseek_cur},
    {"ungetc_ftell", p_ungetc_ftell},
    {"ungetc_eof", p_ungetc_eof},
    {"ungetc_clears_eof", p_ungetc_clears_eof},
    {"fflush_input", p_fflush_input},
    {"fflush_input_ungetc", p_fflush_input_ungetc},
    {"eof_sticky", p_eof_sticky},
    {"ferror_readonly", p_ferror_readonly},
    {"fmemopen_read", p_fmemopen_read},
    {"fmemopen_write", p_fmemopen_write},
    {"open_memstream", p_open_memstream},
#ifdef HAVE_FGETLN
    {"fgetln", p_fgetln},
#endif
#ifdef HAVE_FUNOPEN
    {"funopen_read", p_funopen_read},
    {"funopen_write", p_funopen_write},
    {"funopen_nowrite", p_funopen_nowrite},
#endif
#ifdef HAVE_FPURGE
    {"fpurge_ungetc", p_fpurge_ungetc},
    {"fpurge_output", p_fpurge_output},
#endif
    {"long_double_format", p_long_double_format},
    {0, 0}};

/* ---- report --------------------------------------------------------- */

static char out[1 << 16];
static size_t outn;
static void o_raw(const char *s, size_t n) {
    if (outn + n > sizeof out) {
        if (write(1, out, outn) < 0) _exit(3);
        outn = 0;
    }
    memcpy(out + outn, s, n);
    outn += n;
}
static void o_s(const char *s) { o_raw(s, strlen(s)); }
/* JSON string body; input is already printable (escaped transcript). */
static void o_js(const char *s) {
    o_s("\"");
    for (; *s; s++) {
        if (*s == '"' || *s == '\\') o_raw("\\", 1);
        if ((unsigned char)*s < 0x20) { o_s("?"); continue; }
        o_raw(s, 1);
    }
    o_s("\"");
}
static void o_flush(void) {
    if (outn && write(1, out, outn) < 0) _exit(3);
    outn = 0;
}

static int has_cap(const char *need) {
    for (int i = 0; caps[i]; i++)
        if (!strcmp(caps[i], need)) return 1;
    return 0;
}

/* Returns 0 if all needs are met, else stores the first missing one. */
static int needs_met(char *needs, const char **missing) {
    static char first[64];
    if (!*needs) return 1;
    char tmp[256];
    strncpy(tmp, needs, sizeof tmp - 1);
    tmp[sizeof tmp - 1] = 0;
    char *save = 0;
    for (char *n = strtok_r(tmp, ",", &save); n; n = strtok_r(0, ",", &save))
        if (!has_cap(n)) {
            strncpy(first, n, sizeof first - 1);
            *missing = first;
            return 0;
        }
    return 1;
}

static void report(Row *r, const char *status, const char *got, const char *reason) {
    o_s("{\"id\":"); o_js(r->f[F_ID]);
    o_s(",\"tag\":"); o_js(r->f[F_TAG]);
    o_s(",\"status\":"); o_js(status);
    o_s(",\"source\":"); o_js(r->f[F_SOURCE]);
    if (got) { o_s(",\"got\":"); o_js(got); o_s(",\"expect\":"); o_js(r->f[F_EXPECT]); }
    if (reason) { o_s(",\"reason\":"); o_js(reason); }
    o_s("}\n");
}

static char vec[1 << 17];

int main(int argc, char **argv) {
    if (argc < 2) {
        static const char u[] = "usage: runner vectors.tsv [id...]\n";
        return write(2, u, sizeof u - 1) < 0 ? 2 : 2;
    }
    const char *td = getenv("TMPDIR");
    strncpy(tmpdir, td && *td ? td : "/tmp", sizeof tmpdir - 1);
    int fd = open(argv[1], O_RDONLY);
    if (fd < 0) return 2;
    ssize_t vn = 0, m;
    while ((m = read(fd, vec + vn, sizeof vec - 1 - (size_t)vn)) > 0) vn += m;
    close(fd);
    if (vn <= 0 || (size_t)vn >= sizeof vec - 1) return 2;
    vec[vn] = 0;

    o_s("{\"runner\":\"L05-3 stdio\",\"v\":0,\"label\":"); o_js(RUNNER_LABEL);
#ifdef __GLIBC__
    o_s(",\"glibc\":"); o_js(gnu_get_libc_version());
#endif
    o_s(",\"caps\":[");
    for (int i = 0; caps[i]; i++) { if (i) o_s(","); o_js(caps[i]); }
    o_s("]}\n");

    int pass = 0, fail = 0, skip = 0, errs = 0;
    char *save = 0;
    for (char *line = strtok_r(vec, "\n", &save); line; line = strtok_r(0, "\n", &save)) {
        if (line[0] == '#' || !line[0]) continue;
        Row r;
        int k = 0;
        char *p = line;
        for (; k < NF; k++) {
            r.f[k] = p;
            char *tab = strchr(p, '\t');
            if (!tab) { k++; break; }
            *tab = 0;
            p = tab + 1;
        }
        if (k != NF) {
            static char bad[] = "?";
            r.f[F_ID] = k ? r.f[F_ID] : bad;
            for (int j = k; j < NF; j++) r.f[j] = bad;
            report(&r, "error", 0, "malformed row");
            errs++;
            continue;
        }
        if (argc > 2) {
            int want = 0;
            for (int i = 2; i < argc; i++) want |= !strcmp(argv[i], r.f[F_ID]);
            if (!want) continue;
        }
        const char *tag = r.f[F_TAG];
        if (strcmp(tag, "iso") && strcmp(tag, "posix") && strcmp(tag, "darwin")) {
            report(&r, "error", 0, "bad tag"); errs++; continue;
        }
        for (int j = F_NEEDS; j <= F_A3; j++) unescape(r.f[j]);
        if (!strcmp(r.f[F_EXPECT], "-")) r.f[F_EXPECT][0] = 0;
        const char *missing = 0;
        if (!needs_met(r.f[F_NEEDS], &missing)) {
            char why[96] = "needs ";
            strncat(why, missing, sizeof why - 8);
            if (strcmp(tag, "darwin")) { report(&r, "fail", 0, why); fail++; }
            else { report(&r, "skip", 0, why); skip++; }
            continue;
        }
        Tx t;
        t.n = 0; t.b[0] = 0;
        const char *op = r.f[F_OP];
        int rc = -2;
        if (!strcmp(op, "snprintf") || !strcmp(op, "vsnprintf") || !strcmp(op, "sprintf") || !strcmp(op, "asprintf"))
            rc = op_print(op, &r, &t);
        else if (!strcmp(op, "sscanf")) rc = op_sscanf(&r, &t);
        else if (!strcmp(op, "a_roundtrip")) rc = p_a_roundtrip(&r, &t);
        else
            for (const Proc *pr = procs; pr->name; pr++)
                if (!strcmp(pr->name, op)) { rc = pr->fn(&t); break; }
        if (rc == -2) { report(&r, "error", 0, "op not built"); errs++; continue; }
        if (rc) { report(&r, "error", t.b, "setup failed"); errs++; continue; }
        if (!strcmp(t.b, r.f[F_EXPECT])) { report(&r, "pass", 0, 0); pass++; }
        else { report(&r, "fail", t.b, 0); fail++; }
    }
    o_s("{\"summary\":{\"pass\":");
    char num[24]; Tx nt;
    nt.n = 0; tx_i(&nt, pass); memcpy(num, nt.b, nt.n + 1); o_s(num);
    o_s(",\"fail\":"); nt.n = 0; tx_i(&nt, fail); o_s(nt.b);
    o_s(",\"skip\":"); nt.n = 0; tx_i(&nt, skip); o_s(nt.b);
    o_s(",\"error\":"); nt.n = 0; tx_i(&nt, errs); o_s(nt.b);
    o_s("}}\n");
    o_flush();
    return (fail || errs) ? 1 : 0;
}
