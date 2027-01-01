/*
 * K05 reference probe: runs a scenario file from vectors/ with the real Darwin calls and prints
 * the same lines as src/script.rs does on Tirol, so the outputs compare byte for byte.
 *
 *   cc -O1 -Wall -Wextra -o attrprobe tools/attrprobe.c
 *   rm -rf /private/tmp/k05 && ./attrprobe vectors/ops.txt > darwin.out
 *
 * Original code (Apache-2.0, see PROVENANCE.json). It includes only the system headers of the
 * machine it is built on; nothing Apple-derived is stored in Git. On Linux the declarations
 * come from tools/shim/darwin.h, which exists only so CI can syntax-check this file.
 *
 * Keep in step with src/script.rs: same language, same masking, same output.
 */
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include <dirent.h>

#ifdef __APPLE__
#include <sys/attr.h>
#include <sys/clonefile.h>
#include <sys/mount.h>
#include <sys/xattr.h>
#define ST_FLAGS(st) ((st).st_flags)
#define SF_MNTON(sf) ((sf).f_mntonname)
#define SF_LOCAL(sf) (((sf).f_flags & MNT_LOCAL) != 0)
#else
#include "shim/darwin.h"
#endif

#define BAND_LO 100000000LL
#define BAND_HI 200000000LL
#define LINE_MAX_ 12288
#define REC_MAX 4096
#define HANDLES 10
#define MAX_NAMES 64
#define BULK_POOL (24 * 1024)
#define BULK_MAX 64
#define PATHMAX 1024

enum { G_CMN, G_VOL, G_DIR, G_FILE };
enum { S_INVALID, S_FIXED, S_REF, S_TIME };

/* ---- output line */

static char line[LINE_MAX_];
static size_t ln;

static void s(const void *p, size_t k) {
    if (k > LINE_MAX_ - ln) k = LINE_MAX_ - ln;
    memcpy(line + ln, p, k);
    ln += k;
}
static void ss(const char *p) { s(p, strlen(p)); }
static void radix(uint64_t v, unsigned r) {
    char t[24];
    int i = sizeof t;
    do {
        t[--i] = "0123456789abcdef"[v % r];
        v /= r;
    } while (v);
    s(t + i, sizeof t - i);
}
static void dec(uint64_t v) { radix(v, 10); }
static void hex(const uint8_t *b, size_t k) {
    for (size_t i = 0; i < k; i++) {
        char h[2] = {"0123456789abcdef"[b[i] >> 4], "0123456789abcdef"[b[i] & 15]};
        s(h, 2);
    }
}
static void text(const uint8_t *b, size_t k) {
    for (size_t i = 0; i < k; i++) {
        uint8_t c = b[i];
        if (c > 0x20 && c < 0x7f && c != '\\' && c != ',') {
            s(&c, 1);
        } else {
            ss("\\x");
            hex(&c, 1);
        }
    }
}
static void flush(void) {
    fwrite(line, 1, ln, stdout);
    fputc('\n', stdout);
}

/* ---- tokens */

static int num(const char *t, uint64_t *out) {
    const char *d = t;
    unsigned r = 10;
    if (t[0] == '0' && t[1] == 'x') {
        d = t + 2;
        r = 16;
    } else if (t[0] == '0' && t[1]) {
        d = t + 1;
        r = 8;
    }
    if (!*d) return 0;
    uint64_t v = 0;
    for (; *d; d++) {
        unsigned x;
        if (*d >= '0' && *d <= '9') x = *d - '0';
        else if (*d >= 'a' && *d <= 'f') x = *d - 'a' + 10;
        else if (*d >= 'A' && *d <= 'F') x = *d - 'A' + 10;
        else return 0;
        if (x >= r) return 0;
        if (v > (UINT64_MAX - x) / r) return 0;
        v = v * r + x;
    }
    *out = v;
    return 1;
}

static int hexval(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* Returns the decoded length, or -1. */
static long unescape(const char *t, uint8_t *out, size_t cap) {
    size_t n = 0, len = strlen(t);
    if (strcmp(t, "-") == 0) return 0;
    if (strncmp(t, "hex:", 4) == 0) {
        const char *h = t + 4;
        size_t hl = len - 4;
        if (hl % 2 || hl / 2 > cap) return -1;
        for (size_t i = 0; i < hl; i += 2) {
            int a = hexval(h[i]), b = hexval(h[i + 1]);
            if (a < 0 || b < 0) return -1;
            out[n++] = (uint8_t)(a * 16 + b);
        }
        return (long)n;
    }
    for (size_t i = 0; i < len;) {
        if (n >= cap) return -1;
        if (t[i] == '\\' && t[i + 1] == 'x' && i + 3 < len) {
            int a = hexval(t[i + 2]), b = hexval(t[i + 3]);
            if (a < 0 || b < 0) return -1;
            out[n] = (uint8_t)(a * 16 + b);
            i += 4;
        } else {
            out[n] = (uint8_t)t[i++];
        }
        n++;
    }
    return (long)n;
}

/* ---- attribute shapes and masking (as src/attr.rs shape() and src/script.rs) */

static int shape(int g, unsigned b, size_t *k) {
    switch (g) {
    case G_CMN:
        if (b == 0 || b == 22 || b == 27) return S_REF;
        if (b == 1 || b == 3 || b == 4 || b == 8 || (b >= 15 && b <= 21) || b == 29 || b == 30)
            return *k = 4, S_FIXED;
        if (b == 2 || (b >= 5 && b <= 7) || b == 25 || b == 26) return *k = 8, S_FIXED;
        if ((b >= 9 && b <= 13) || b == 28) return S_TIME;
        if (b == 14) return *k = 32, S_FIXED;
        if (b == 23 || b == 24) return *k = 16, S_FIXED;
        if (b == 31) return *k = 20, S_FIXED;
        return S_INVALID;
    case G_VOL:
        if (b == 0 || b == 1 || (b >= 7 && b <= 11) || b == 14 || b == 21) return *k = 4, S_FIXED;
        if ((b >= 2 && b <= 6) || b == 16 || b == 23 || b == 28 || b == 29) return *k = 8, S_FIXED;
        if (b == 12 || b == 13 || b == 15 || b == 20) return S_REF;
        if (b == 17) return *k = 32, S_FIXED;
        if (b == 18) return *k = 16, S_FIXED;
        if (b == 30) return *k = 40, S_FIXED;
        if (b == 31) return *k = 0, S_FIXED;
        return S_INVALID;
    case G_DIR:
        if (b <= 2 || b == 4) return *k = 4, S_FIXED;
        if (b == 3 || b == 5) return *k = 8, S_FIXED;
        return S_INVALID;
    default:
        if (b == 0 || (b >= 3 && b <= 7)) return *k = 4, S_FIXED;
        if (b == 1 || b == 2 || b == 9 || b == 10 || b == 12 || b == 13) return *k = 8, S_FIXED;
        if (b == 8) return S_REF;
        return S_INVALID;
    }
}

static int hidden(int g, unsigned b) {
    switch (g) {
    case G_CMN:
        return b == 1 || b == 2 || (b >= 4 && b <= 8) || b == 11 || b == 15 || b == 16 ||
               (b >= 19 && b <= 21) || (b >= 23 && b <= 26) || b == 30;
    case G_VOL: return 1;
    case G_DIR: return b == 0 || b == 3 || b == 4;
    default: return b == 2 || b == 3 || b == 10 || b == 13;
    }
}

static uint32_t rd32(const uint8_t *r, size_t n, size_t at, int *ok) {
    if (at + 4 > n) return *ok = 0, 0;
    *ok = 1;
    return (uint32_t)r[at] | (uint32_t)r[at + 1] << 8 | (uint32_t)r[at + 2] << 16 |
           (uint32_t)r[at + 3] << 24;
}

static uint8_t masked[REC_MAX * 2];

static void mark(size_t from, size_t len, size_t n) {
    for (size_t i = from; i < from + len && i < n; i++) masked[i] = 1;
}

/* req[4] = common, vol, dir, file */
static void mask_record(const uint8_t *rec, size_t n, const uint32_t req[4], int inval) {
    if (n > sizeof masked) n = sizeof masked;
    memset(masked, 0, n);
    size_t at = 4;
    uint32_t ret[4] = {req[0], req[1], req[2], req[3]};
    int ok, a, b, c, d;
    if (req[0] & ATTR_CMN_RETURNED_ATTRS) {
        uint32_t x0 = rd32(rec, n, 4, &a), x1 = rd32(rec, n, 8, &b);
        uint32_t x2 = rd32(rec, n, 12, &c), x3 = rd32(rec, n, 16, &d);
        if (a && b && c && d) {
            ret[0] = x0, ret[1] = x1, ret[2] = x2, ret[3] = x3;
        }
        at += 20;
    }
    for (int g = G_CMN; g <= G_FILE; g++) {
        uint32_t walk = ((g == G_DIR || g == G_FILE) && inval) ? req[g] : ret[g];
        for (unsigned bit = 0; bit < 31; bit++) {
            if (!(walk & (1u << bit))) continue;
            int hide = hidden(g, bit);
            size_t k = 0;
            switch (shape(g, bit, &k)) {
            case S_INVALID: return;
            case S_FIXED:
                if (hide) mark(at, k, n);
                at += (k + 3) & ~(size_t)3;
                break;
            case S_TIME: {
                int shown = 0;
                if (at + 8 <= n) {
                    int64_t sec = 0;
                    memcpy(&sec, rec + at, 8); /* little-endian hosts only */
                    shown = sec >= BAND_LO && sec < BAND_HI;
                }
                if (hide || !shown) mark(at, 16, n);
                at += 16;
                break;
            }
            case S_REF:
                if (hide) {
                    mark(at, 8, n);
                    uint32_t off = rd32(rec, n, at, &a), len = rd32(rec, n, at + 4, &b);
                    if (a && b) mark((size_t)((int64_t)at + (int32_t)off), (len + 3) & ~3u, n);
                }
                at += 8;
                break;
            }
        }
    }
    (void)ok;
}

static void emit_record(const uint8_t *rec, size_t n, const uint32_t req[4], int inval) {
    mask_record(rec, n, req, inval);
    for (size_t i = 0; i < n; i++) {
        if (i < sizeof masked && masked[i]) ss("xx");
        else hex(rec + i, 1);
    }
}

static size_t record_name(const uint8_t *rec, size_t n, const uint8_t **out) {
    int a, b;
    uint32_t off = rd32(rec, n, 24, &a), len = rd32(rec, n, 28, &b);
    *out = rec;
    if (!a || !b) return 0;
    int64_t start = 24 + (int64_t)(int32_t)off;
    size_t l = len ? len - 1 : 0;
    if (start < 0 || (size_t)start + l > n) return 0;
    *out = rec + start;
    return l;
}

/* ---- names */

static char names[MAX_NAMES][256];
static size_t name_len[MAX_NAMES];

static int name_cmp(const void *x, const void *y) {
    int i = *(const int *)x, j = *(const int *)y;
    size_t m = name_len[i] < name_len[j] ? name_len[i] : name_len[j];
    int c = memcmp(names[i], names[j], m);
    if (c) return c;
    return (name_len[i] > name_len[j]) - (name_len[i] < name_len[j]);
}

static void emit_names(int cnt) {
    int order[MAX_NAMES];
    for (int i = 0; i < cnt; i++) order[i] = i;
    qsort(order, (size_t)cnt, sizeof order[0], name_cmp);
    ss(" ");
    if (cnt == 0) ss("-");
    for (int k = 0; k < cnt; k++) {
        if (k) ss(",");
        text((const uint8_t *)names[order[k]], name_len[order[k]]);
    }
}

/* ---- errors */

static const char *errname(int e) {
    switch (e) {
    case EPERM: return "EPERM";
    case ENOENT: return "ENOENT";
    case E2BIG: return "E2BIG";
    case EBADF: return "EBADF";
    case EACCES: return "EACCES";
    case EFAULT: return "EFAULT";
    case EBUSY: return "EBUSY";
    case EEXIST: return "EEXIST";
    case EXDEV: return "EXDEV";
    case ENOTDIR: return "ENOTDIR";
    case EISDIR: return "EISDIR";
    case EINVAL: return "EINVAL";
    case ENFILE: return "ENFILE";
    case EMFILE: return "EMFILE";
    case EFBIG: return "EFBIG";
    case ENOSPC: return "ENOSPC";
    case EMLINK: return "EMLINK";
    case ERANGE: return "ERANGE";
    case ENOTSUP: return "ENOTSUP";
    case ELOOP: return "ELOOP";
    case ENAMETOOLONG: return "ENAMETOOLONG";
    case ENOTEMPTY: return "ENOTEMPTY";
    case ENOATTR: return "ENOATTR";
    default: return "E?";
    }
}

/* ---- interpreter */

static int handles[HANDLES] = {-1, -1, -1, -1, -1, -1, -1, -1, -1, -1};
static uint8_t buf[REC_MAX * 2];
static uint8_t bulk_pool[BULK_POOL];
static uint32_t bulk_off[BULK_MAX], bulk_len[BULK_MAX];

#define FAIL(e) return (errno = (e), -1)
#define CHECK(x) do { if ((x) < 0) return -1; } while (0)

static int handle(const char *t, int *idx) {
    if (t[0] != 'h' || t[1] < '0' || t[1] > '9' || t[2]) FAIL(EINVAL);
    *idx = t[1] - '0';
    return 0;
}

static int path(const char *t, char *out) {
    char tmp[PATHMAX];
    size_t n = 0;
    for (size_t i = 0; t[i];) {
        if (t[i] == '@' && t[i + 1] == 'h' && t[i + 2]) {
            char h[3] = {'h', t[i + 2], 0};
            int idx;
            CHECK(handle(h, &idx));
            int fd = handles[idx] < 0 ? 0 : handles[idx];
            n += (size_t)snprintf(tmp + n, sizeof tmp - n, "%d", fd);
            i += 3;
        } else {
            if (n >= PATHMAX - 1) FAIL(ENAMETOOLONG);
            tmp[n++] = t[i++];
        }
    }
    tmp[n] = 0;
    long m = unescape(tmp, (uint8_t *)out, PATHMAX - 1);
    if (m < 0) FAIL(EINVAL);
    out[m] = 0;
    return 0;
}

static int setattr(const char *p, uint32_t cmn, const void *data, size_t len) {
    struct attrlist al;
    memset(&al, 0, sizeof al);
    al.bitmapcount = ATTR_BIT_MAP_COUNT;
    al.commonattr = cmn;
    return setattrlist(p, &al, (void *)data, len, 0);
}

static void attrs(struct attrlist *al, uint64_t c, uint64_t v, uint64_t d, uint64_t f, uint32_t r[4]) {
    memset(al, 0, sizeof *al);
    al->bitmapcount = ATTR_BIT_MAP_COUNT;
    al->commonattr = r[0] = (uint32_t)c;
    al->volattr = r[1] = (uint32_t)v;
    al->dirattr = r[2] = (uint32_t)d;
    al->fileattr = r[3] = (uint32_t)f;
}

static void sort_bulk(int cnt) {
    for (int i = 1; i < cnt; i++) {
        for (int j = i; j > 0; j--) {
            const uint8_t *a, *b;
            size_t al = record_name(bulk_pool + bulk_off[j - 1], bulk_len[j - 1], &a);
            size_t bl = record_name(bulk_pool + bulk_off[j], bulk_len[j], &b);
            size_t m = al < bl ? al : bl;
            int c = memcmp(a, b, m);
            if (c < 0 || (c == 0 && al <= bl)) break;
            uint32_t to = bulk_off[j], tl = bulk_len[j];
            bulk_off[j] = bulk_off[j - 1], bulk_len[j] = bulk_len[j - 1];
            bulk_off[j - 1] = to, bulk_len[j - 1] = tl;
        }
    }
}

static int do_bulk(int fd, struct attrlist *al, size_t size, uint64_t opts) {
    size_t used = 0;
    int cnt = 0;
    for (;;) {
        int k = getattrlistbulk(fd, al, buf, size, opts);
        if (k < 0) return -1;
        if (k == 0) return cnt;
        size_t at = 0;
        for (int i = 0; i < k; i++) {
            int ok;
            uint32_t len = rd32(buf, size, at, &ok);
            if (!ok || len < 4 || at + len > size || cnt >= BULK_MAX || used + len > BULK_POOL)
                FAIL(ERANGE);
            memcpy(bulk_pool + used, buf + at, len);
            bulk_off[cnt] = (uint32_t)used, bulk_len[cnt] = len;
            used += len, cnt++, at += len;
        }
    }
}

#define ARG(i) ((i) < nt ? t[i] : NULL)
#define NEED(i) do { if ((i) >= nt) FAIL(EINVAL); } while (0)
#define N(i, var) do { NEED(i); if (!num(t[i], &(var))) FAIL(EINVAL); } while (0)
#define PATH(i, out) do { NEED(i); CHECK(path(t[i], out)); } while (0)

/* Returns 0 with the result appended to `line`, or -1 with errno set. */
static int op(char **t, int nt, uint64_t no) {
    static char pa[PATHMAX], pb[PATHMAX];
    uint64_t a1, a2, a3, a4, a5, a6;
    const char *o = t[0];
    if (!strcmp(o, "umask")) {
        N(1, a1);
        umask((mode_t)a1);
    } else if (!strcmp(o, "mkdir")) {
        PATH(1, pa); N(2, a1);
        CHECK(mkdir(pa, (mode_t)a1));
    } else if (!strcmp(o, "file")) {
        uint8_t body[1024];
        PATH(1, pa); N(2, a1); NEED(3);
        long k = unescape(t[3], body, sizeof body);
        if (k < 0) FAIL(EINVAL);
        int fd = open(pa, O_CREAT | O_EXCL | O_WRONLY, (mode_t)a1);
        CHECK(fd);
        ssize_t w = write(fd, body, (size_t)k);
        int e = errno;
        CHECK(close(fd));
        if (w < 0) FAIL(e);
    } else if (!strcmp(o, "symlink")) {
        PATH(1, pa); PATH(2, pb);
        CHECK(symlink(pa, pb));
    } else if (!strcmp(o, "settimes")) {
        int64_t d[8] = {0};
        PATH(1, pa); N(2, a1); N(3, a2); N(4, a3); N(5, a4);
        d[0] = (int64_t)a1, d[2] = (int64_t)a2, d[4] = (int64_t)a3, d[6] = (int64_t)a4;
        CHECK(setattr(pa, ATTR_CMN_CRTIME | ATTR_CMN_MODTIME | ATTR_CMN_ACCTIME | ATTR_CMN_BKUPTIME,
                      d, sizeof d));
    } else if (!strcmp(o, "setflags") || !strcmp(o, "setmode")) {
        PATH(1, pa); N(2, a1);
        uint32_t v = (uint32_t)a1;
        CHECK(setattr(pa, !strcmp(o, "setflags") ? ATTR_CMN_FLAGS : ATTR_CMN_ACCESSMASK, &v, 4));
    } else if (!strcmp(o, "setfinder")) {
        uint8_t v[32];
        PATH(1, pa); NEED(2);
        if (unescape(t[2], v, sizeof v) != 32) FAIL(EINVAL);
        CHECK(setattr(pa, ATTR_CMN_FNDRINFO, v, 32));
    } else if (!strcmp(o, "setx")) {
        uint8_t name[256];
        PATH(1, pa); NEED(2); N(3, a1); N(4, a2); NEED(5);
        long nl = unescape(t[2], name, sizeof name - 1);
        long vl = unescape(t[5], buf, sizeof buf);
        if (nl < 0 || vl < 0) FAIL(EINVAL);
        name[nl] = 0;
        CHECK(setxattr(pa, (char *)name, buf, (size_t)vl, (uint32_t)a1, (int)a2));
    } else if (!strcmp(o, "getx")) {
        uint8_t name[256];
        PATH(1, pa); NEED(2); N(3, a1); N(4, a2); N(5, a3);
        long nl = unescape(t[2], name, sizeof name - 1);
        if (nl < 0 || a2 > sizeof buf) FAIL(EINVAL);
        name[nl] = 0;
        ssize_t k = getxattr(pa, (char *)name, a2 ? buf : NULL, (size_t)a2, (uint32_t)a1, (int)a3);
        CHECK(k);
        ss(" ");
        dec((uint64_t)k);
        if (a2) {
            ss(" ");
            hex(buf, (size_t)k);
        }
    } else if (!strcmp(o, "lsx")) {
        PATH(1, pa); N(2, a1);
        ssize_t k = listxattr(pa, (char *)buf, sizeof buf, (int)a1);
        CHECK(k);
        int cnt = 0;
        for (ssize_t i = 0; i < k;) {
            size_t l = strnlen((char *)buf + i, (size_t)(k - i));
            if (l && cnt < MAX_NAMES && l < 256) {
                memcpy(names[cnt], buf + i, l);
                name_len[cnt++] = l;
            }
            i += (ssize_t)l + 1;
        }
        emit_names(cnt);
    } else if (!strcmp(o, "rmx")) {
        uint8_t name[256];
        PATH(1, pa); NEED(2); N(3, a1);
        long nl = unescape(t[2], name, sizeof name - 1);
        if (nl < 0) FAIL(EINVAL);
        name[nl] = 0;
        CHECK(removexattr(pa, (char *)name, (int)a1));
    } else if (!strcmp(o, "gal")) {
        struct attrlist al;
        uint32_t req[4];
        PATH(1, pa); N(2, a1); N(3, a2); N(4, a3); N(5, a4); N(6, a5); N(7, a6);
        if (a6 > sizeof buf) FAIL(EINVAL);
        attrs(&al, a2, a3, a4, a5, req);
        memset(buf, 0, sizeof buf);
        CHECK(getattrlist(pa, &al, buf, (size_t)a6, (uint32_t)a1));
        /* The record says how much was written (or, with REPORT_FULLSIZE, needed). */
        int ok;
        size_t k = rd32(buf, (size_t)a6, 0, &ok);
        if (!ok) FAIL(ERANGE);
        if (k > a6) k = (size_t)a6;
        ss(" ");
        emit_record(buf, k, req, (a1 & FSOPT_PACK_INVAL_ATTRS) != 0);
    } else if (!strcmp(o, "bulk")) {
        struct attrlist al;
        uint32_t req[4];
        PATH(1, pa); N(2, a1); N(3, a2); N(4, a3); N(5, a4); N(6, a5);
        if (a5 > sizeof buf) FAIL(EINVAL);
        attrs(&al, a2, 0, a3, a4, req);
        int fd = open(pa, O_RDONLY | O_DIRECTORY);
        CHECK(fd);
        int cnt = do_bulk(fd, &al, (size_t)a5, a1);
        int e = errno;
        CHECK(close(fd));
        if (cnt < 0) FAIL(e);
        ss(" n=");
        dec((uint64_t)cnt);
        sort_bulk(cnt);
        for (int i = 0; i < cnt; i++) {
            flush();
            ln = 0;
            dec(no);
            ss(" e ");
            emit_record(bulk_pool + bulk_off[i], bulk_len[i], req, (a1 & FSOPT_PACK_INVAL_ATTRS) != 0);
        }
    } else if (!strcmp(o, "same") || !strcmp(o, "sameh")) {
        struct stat x, y;
        if (!strcmp(o, "same")) {
            PATH(1, pa);
            CHECK(stat(pa, &x));
        } else {
            int i;
            NEED(1);
            CHECK(handle(t[1], &i));
            CHECK(fstat(handles[i], &x));
        }
        PATH(2, pb);
        CHECK(stat(pb, &y));
        ss(x.st_ino == y.st_ino && x.st_dev == y.st_dev ? " same" : " diff");
    } else if (!strcmp(o, "open")) {
        int i;
        NEED(1);
        CHECK(handle(t[1], &i));
        PATH(2, pa); N(3, a1); N(4, a2);
        int fd = open(pa, (int)a1, (mode_t)a2);
        CHECK(fd);
        handles[i] = fd;
    } else if (!strcmp(o, "close")) {
        int i;
        NEED(1);
        CHECK(handle(t[1], &i));
        CHECK(close(handles[i])); /* the number stays: later uses see EBADF */
    } else if (!strcmp(o, "fcntl")) {
        int i;
        NEED(1);
        CHECK(handle(t[1], &i));
        N(2, a1); N(3, a2);
        int v = fcntl(handles[i], (int)a1, (int)a2);
        CHECK(v);
        ss(" ");
        dec((uint64_t)v);
    } else if (!strcmp(o, "getpath")) {
        int i;
        NEED(1);
        CHECK(handle(t[1], &i));
        N(2, a1);
        if (a1 != 50 && a1 != 102) FAIL(EINVAL);
        memset(pa, 0, sizeof pa);
        CHECK(fcntl(handles[i], (int)a1, pa));
        ss(" ");
        text((const uint8_t *)pa, strnlen(pa, sizeof pa));
    } else if (!strcmp(o, "clone")) {
        PATH(1, pa); PATH(2, pb); N(3, a1);
        CHECK(clonefile(pa, pb, (uint32_t)a1));
    } else if (!strcmp(o, "stat")) {
        struct stat st;
        PATH(1, pa); N(2, a1);
        CHECK(a1 ? stat(pa, &st) : lstat(pa, &st));
        ss(" mode=");
        radix(st.st_mode, 8);
        ss(" nlink=");
        dec(st.st_nlink);
        ss(" size=");
        dec((uint64_t)st.st_size);
        ss(" flags=");
        radix(ST_FLAGS(st), 16);
    } else if (!strcmp(o, "statfs")) {
        struct statfs sf;
        PATH(1, pa);
        CHECK(statfs(pa, &sf));
        ss(" bsize=");
        dec((uint64_t)sf.f_bsize);
        ss(" local=");
        dec(SF_LOCAL(sf));
    } else if (!strcmp(o, "volcaps")) {
        struct statfs sf;
        struct attrlist al;
        uint32_t req[4];
        PATH(1, pa);
        CHECK(statfs(pa, &sf));
        attrs(&al, 0, ATTR_VOL_INFO | ATTR_VOL_CAPABILITIES, 0, 0, req);
        memset(buf, 0, 256);
        CHECK(getattrlist(SF_MNTON(sf), &al, buf, 256, 0));
        int ok;
        uint32_t len = rd32(buf, 256, 0, &ok);
        if (len < 4 + 32) FAIL(ERANGE);
        uint32_t fmt = rd32(buf, 256, 4, &ok), valid = rd32(buf, 256, 20, &ok);
        ss(" cs=");
        dec((valid & VOL_CAP_FMT_CASE_SENSITIVE) && (fmt & VOL_CAP_FMT_CASE_SENSITIVE));
        ss(" cp=");
        dec((valid & VOL_CAP_FMT_CASE_PRESERVING) && (fmt & VOL_CAP_FMT_CASE_PRESERVING));
    } else if (!strcmp(o, "pathconf")) {
        PATH(1, pa); N(2, a1);
        errno = 0;
        long v = pathconf(pa, (int)a1);
        if (v < 0 && errno) return -1;
        ss(" ");
        dec((uint64_t)v);
    } else if (!strcmp(o, "cat")) {
        PATH(1, pa);
        int fd = open(pa, O_RDONLY);
        CHECK(fd);
        ssize_t k = read(fd, buf, 1024);
        int e = errno;
        CHECK(close(fd));
        if (k < 0) FAIL(e);
        ss(" ");
        text(buf, (size_t)k);
    } else if (!strcmp(o, "rename")) {
        PATH(1, pa); PATH(2, pb);
        CHECK(rename(pa, pb));
    } else if (!strcmp(o, "unlink")) {
        PATH(1, pa);
        CHECK(unlink(pa));
    } else if (!strcmp(o, "rmdir")) {
        PATH(1, pa);
        CHECK(rmdir(pa));
    } else if (!strcmp(o, "lsdir")) {
        PATH(1, pa);
        DIR *d = opendir(pa);
        if (!d) return -1;
        int cnt = 0;
        struct dirent *e;
        while ((e = readdir(d))) {
            size_t l = strlen(e->d_name);
            if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
            if (cnt < MAX_NAMES && l < 256) {
                memcpy(names[cnt], e->d_name, l);
                name_len[cnt++] = l;
            }
        }
        closedir(d);
        emit_names(cnt);
    } else {
        FAIL(EINVAL);
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: attrprobe <scenario.txt>\n");
        return 2;
    }
    FILE *f = fopen(argv[1], "rb");
    if (!f) {
        perror(argv[1]);
        return 2;
    }
    static char src[64 * 1024];
    size_t len = fread(src, 1, sizeof src - 1, f);
    fclose(f);
    src[len] = 0;
    uint64_t no = 0;
    for (char *p = src; p <= src + len;) {
        char *nl = memchr(p, '\n', (size_t)(src + len - p));
        char *end = nl ? nl : src + len;
        no++;
        *end = 0;
        if (end > p && end[-1] == '\r') end[-1] = 0;
        char *t[12];
        int nt = 0;
        for (char *q = strtok(p, " \t"); q && nt < 12; q = strtok(NULL, " \t")) t[nt++] = q;
        p = end + 1;
        if (nt == 0 || t[0][0] == '#') {
            if (!nl) break;
            continue;
        }
        ln = 0;
        dec(no);
        ss(" ");
        size_t head = ln;
        ss("ok");
        if (op(t, nt, no) < 0) {
            ln = head;
            ss("err ");
            ss(errname(errno));
        }
        flush();
        if (!nl) break;
    }
    return 0;
}
