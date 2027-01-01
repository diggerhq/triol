/* L05-2 SDK-free layout probe for arm64 Darwin libc (original, Apache-2.0).
 *
 * Compile against whichever headers are under test: a Mac's SDK, an L05
 * libc build or ../ref-include. Two ways to read the result:
 *   - any host: clang --target=arm64-apple-macos11 -S -emit-llvm; every fact
 *     is a constant global named tirol$<key> (tools/extract.py reads them);
 *   - a Mac: build with -DTIROL_PROBE_RUN and run it; it prints "<key> <value>"
 *     lines plus dynamic checks (tools/mac-capture.sh).
 * No libc calls are made in IR mode; nothing here is Apple code. */
#if !defined(_DARWIN_C_SOURCE) && !defined(TIROL_PROBE_SYMBOLS_ONLY)
#define _DARWIN_C_SOURCE 1
#endif
#include <sys/types.h>
#include <sys/stat.h>
#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/select.h>
#include <time.h>
#include <locale.h>
#include <xlocale.h>
#include <syslog.h>

/* T: type size/align. F: field offset/size. I: F plus integer signedness. */
#define T(X, T_, n) \
    X(n##$size, #n ".size", sizeof(T_)) \
    X(n##$align, #n ".align", _Alignof(T_))
#define F(X, T_, n, f) \
    X(n##$##f##$offset, #n "." #f ".offset", __builtin_offsetof(T_, f)) \
    X(n##$##f##$size, #n "." #f ".size", sizeof(((T_ *)0)->f))
#define I(X, T_, n, f) \
    F(X, T_, n, f) \
    X(n##$##f##$signed, #n "." #f ".signed", ((__typeof__(((T_ *)0)->f))-1 < 0))
#define C(X, n, e) X(const$##n, "const." #n, (e))

#define STAT_FIELDS(X, T_, n) \
    T(X, T_, n) \
    I(X, T_, n, st_dev) I(X, T_, n, st_mode) I(X, T_, n, st_nlink) \
    I(X, T_, n, st_ino) I(X, T_, n, st_uid) I(X, T_, n, st_gid) \
    I(X, T_, n, st_rdev) F(X, T_, n, st_atimespec) F(X, T_, n, st_mtimespec) \
    F(X, T_, n, st_ctimespec) F(X, T_, n, st_birthtimespec) \
    I(X, T_, n, st_size) I(X, T_, n, st_blocks) I(X, T_, n, st_blksize) \
    I(X, T_, n, st_flags) I(X, T_, n, st_gen) I(X, T_, n, st_lspare) \
    F(X, T_, n, st_qspare)

#ifdef TIROL_PROBE_STAT64
#define STAT64(X) STAT_FIELDS(X, struct stat64, stat64)
#else
#define STAT64(X)
#endif

#define PROBE_VALUES(X) \
    STAT_FIELDS(X, struct stat, stat) \
    STAT64(X) \
    T(X, struct timespec, timespec) \
    I(X, struct timespec, timespec, tv_sec) I(X, struct timespec, timespec, tv_nsec) \
    T(X, struct dirent, dirent) \
    I(X, struct dirent, dirent, d_ino) I(X, struct dirent, dirent, d_seekoff) \
    I(X, struct dirent, dirent, d_reclen) I(X, struct dirent, dirent, d_namlen) \
    I(X, struct dirent, dirent, d_type) F(X, struct dirent, dirent, d_name) \
    C(X, DT_UNKNOWN, DT_UNKNOWN) C(X, DT_FIFO, DT_FIFO) C(X, DT_CHR, DT_CHR) \
    C(X, DT_DIR, DT_DIR) C(X, DT_BLK, DT_BLK) C(X, DT_REG, DT_REG) \
    C(X, DT_LNK, DT_LNK) C(X, DT_SOCK, DT_SOCK) C(X, DT_WHT, DT_WHT) \
    T(X, struct __sbuf, __sbuf) \
    F(X, struct __sbuf, __sbuf, _base) I(X, struct __sbuf, __sbuf, _size) \
    T(X, FILE, FILE) \
    F(X, FILE, FILE, _p) I(X, FILE, FILE, _r) I(X, FILE, FILE, _w) \
    I(X, FILE, FILE, _flags) I(X, FILE, FILE, _file) F(X, FILE, FILE, _bf) \
    I(X, FILE, FILE, _lbfsize) F(X, FILE, FILE, _cookie) F(X, FILE, FILE, _close) \
    F(X, FILE, FILE, _read) F(X, FILE, FILE, _seek) F(X, FILE, FILE, _write) \
    F(X, FILE, FILE, _ub) F(X, FILE, FILE, _extra) I(X, FILE, FILE, _ur) \
    F(X, FILE, FILE, _ubuf) F(X, FILE, FILE, _nbuf) F(X, FILE, FILE, _lb) \
    I(X, FILE, FILE, _blksize) I(X, FILE, FILE, _offset) \
    T(X, FILE *, FILE_ptr) \
    T(X, fd_set, fd_set) F(X, fd_set, fd_set, fds_bits) \
    X(fd_set$fds_bits$elem_size, "fd_set.fds_bits.elem_size", sizeof(((fd_set *)0)->fds_bits[0])) \
    X(fd_set$fds_bits$elem_signed, "fd_set.fds_bits.elem_signed", ((__typeof__(((fd_set *)0)->fds_bits[0]))-1 < 0)) \
    C(X, FD_SETSIZE, FD_SETSIZE) \
    T(X, struct tm, tm) \
    I(X, struct tm, tm, tm_sec) I(X, struct tm, tm, tm_min) I(X, struct tm, tm, tm_hour) \
    I(X, struct tm, tm, tm_mday) I(X, struct tm, tm, tm_mon) I(X, struct tm, tm, tm_year) \
    I(X, struct tm, tm, tm_wday) I(X, struct tm, tm, tm_yday) I(X, struct tm, tm, tm_isdst) \
    I(X, struct tm, tm, tm_gmtoff) F(X, struct tm, tm, tm_zone) \
    T(X, locale_t, locale_t) \
    C(X, LC_C_LOCALE, (unsigned long long)(__UINTPTR_TYPE__)LC_C_LOCALE) \
    C(X, LC_GLOBAL_LOCALE, (unsigned long long)(__UINTPTR_TYPE__)LC_GLOBAL_LOCALE) \
    C(X, LC_ALL, LC_ALL) C(X, LC_COLLATE, LC_COLLATE) C(X, LC_CTYPE, LC_CTYPE) \
    C(X, LC_MONETARY, LC_MONETARY) C(X, LC_NUMERIC, LC_NUMERIC) C(X, LC_TIME, LC_TIME) \
    C(X, LC_MESSAGES, LC_MESSAGES) \
    C(X, LC_COLLATE_MASK, LC_COLLATE_MASK) C(X, LC_CTYPE_MASK, LC_CTYPE_MASK) \
    C(X, LC_MESSAGES_MASK, LC_MESSAGES_MASK) C(X, LC_MONETARY_MASK, LC_MONETARY_MASK) \
    C(X, LC_NUMERIC_MASK, LC_NUMERIC_MASK) C(X, LC_TIME_MASK, LC_TIME_MASK) \
    C(X, LC_ALL_MASK, LC_ALL_MASK)

/* Symbols whose link name the headers choose. The IR records the name the
 * compiler will reference, including any $-suffix. */
#define PROBE_SYMBOLS(S) \
    S(stat) S(fstat) S(lstat) S(opendir) S(readdir) S(closedir) \
    S(fopen) S(fdopen) S(popen) S(fputs) S(fwrite) \
    S(__stdinp) S(__stdoutp) S(__stderrp) \
    S(realpath) S(setenv) S(select) \
    S(strftime) S(strptime) S(mktime) S(localtime_r) \
    S(setlocale) S(newlocale) S(uselocale) S(freelocale) S(syslog)

#ifndef TIROL_PROBE_RUN
#ifndef TIROL_PROBE_SYMBOLS_ONLY /* for other feature-macro modes on a Mac */
#define EMIT(id, key, e) \
    __attribute__((used)) const unsigned long long tirol$##id = (unsigned long long)(e);
PROBE_VALUES(EMIT)
#endif
#define EMIT_SYM(s) __attribute__((used)) void *const tirol_sym$##s = (void *)&s;
PROBE_SYMBOLS(EMIT_SYM)
/* The stream macros must name the same objects as the exported pointers. */
__attribute__((used)) void *const tirol_sym$stdin = (void *)&stdin;
__attribute__((used)) void *const tirol_sym$stdout = (void *)&stdout;
__attribute__((used)) void *const tirol_sym$stderr = (void *)&stderr;
#else
#define ROW(id, key, e) { key, (unsigned long long)(e) },
static const struct { const char *key; unsigned long long value; } rows[] = {
    PROBE_VALUES(ROW)
};

int main(void)
{
    for (unsigned i = 0; i < sizeof rows / sizeof rows[0]; i++)
        printf("%s %llu\n", rows[i].key, rows[i].value);
    /* Dynamic facts: where FD_SET puts fd 33, and stream identity. */
    fd_set s;
    FD_ZERO(&s);
    FD_SET(33, &s);
    for (unsigned w = 0; w < sizeof s.fds_bits / sizeof s.fds_bits[0]; w++)
        if (s.fds_bits[w])
            printf("dyn.fd_set.fd33.word %u\ndyn.fd_set.fd33.mask %llu\n", w,
                   (unsigned long long)(unsigned)s.fds_bits[w]);
    printf("dyn.stdin_is___stdinp %d\n", stdin == __stdinp);
    printf("dyn.stdout_is___stdoutp %d\n", stdout == __stdoutp);
    printf("dyn.stderr_is___stderrp %d\n", stderr == __stderrp);
    printf("dyn.stderr_fileno %d\n", (int)__stderrp->_file);
    return 0;
}
#endif
