/* L05-4: the functions under test, with Darwin signatures.
 * A provider fills a struct tgt; a NULL member means the row is unavailable.
 * The runner never calls these for its own parsing or bookkeeping. */
#ifndef TIROL_L054_TGT_H
#define TIROL_L054_TGT_H
#include <stddef.h>

typedef int (*tgt_cmp)(const void *, const void *);
typedef int (*tgt_cmp_r)(void *thunk, const void *, const void *);

#define TGT_NCTYPE 12
extern const char *const tgt_ctype_names[TGT_NCTYPE];

struct tgt {
    int host; /* Zero for the guest, which must exercise all Darwin rows. */
    const char *control_op; /* Optional host-only shim or adapter. */
    /* Provider name recorded for each function: "glibc", "musl", "libbsd", a shim name. */
#define TGT_FN(ret, name, args) ret (*name) args; const char *name##_from;
    TGT_FN(void *, memmem, (const void *, size_t, const void *, size_t))
    TGT_FN(char *, strnstr, (const char *, const char *, size_t))
    TGT_FN(size_t, strlcpy, (char *, const char *, size_t))
    TGT_FN(size_t, strlcat, (char *, const char *, size_t))
    TGT_FN(char *, strsep, (char **, const char *))
    TGT_FN(int, strcasecmp, (const char *, const char *))
    TGT_FN(int, strncasecmp, (const char *, const char *, size_t))
    TGT_FN(int, ffs, (int))
    TGT_FN(int, fls, (int))
    TGT_FN(double, strtod, (const char *, char **))
    TGT_FN(float, strtof, (const char *, char **))
    TGT_FN(long long, strtoll, (const char *, char **, int))
    TGT_FN(unsigned long long, strtoull, (const char *, char **, int))
    TGT_FN(long long, strtonum, (const char *, long long, long long, const char **))
    TGT_FN(void, qsort, (void *, size_t, size_t, tgt_cmp))
    TGT_FN(void, qsort_r, (void *, size_t, size_t, void *, tgt_cmp_r))
    TGT_FN(int, heapsort, (void *, size_t, size_t, tgt_cmp))
    TGT_FN(int, mergesort, (void *, size_t, size_t, tgt_cmp))
    TGT_FN(int, toupper, (int))
    TGT_FN(int, tolower, (int))
    TGT_FN(int *, errno_loc, (void))
#undef TGT_FN
    /* alnum alpha blank cntrl digit graph lower print punct space upper xdigit */
    int (*ctype[TGT_NCTYPE])(int);
    const char *ctype_from;
    int eof; /* value of EOF in the provider */
};

/* Fills every member the provider has; leaves the rest NULL. */
void tgt_provide(struct tgt *t);
/* Test configuration only: overrides applied after tgt_provide. */
void tgt_shim(struct tgt *t);

#endif
