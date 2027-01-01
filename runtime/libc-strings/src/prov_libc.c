/* L05-4 provider: the host C library (glibc or musl), plus libbsd on glibc.
 * Built with -DPROV_LIBC=\"glibc\" or \"musl\"; -DWITH_LIBBSD adds prov_bsd. */
#define _DEFAULT_SOURCE 1
#include <ctype.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include "tgt.h"

#ifndef PROV_LIBC
#error define PROV_LIBC
#endif

/* Compatible redeclarations; glibc declares these only under _GNU_SOURCE,
 * which would also switch strtoll to its C23 form. */
void *memmem(const void *, size_t, const void *, size_t);
char *strsep(char **, const char *);

static int *host_errno(void) { return &errno; }

#ifdef WITH_LIBBSD
void prov_bsd(struct tgt *t);
#endif

void tgt_provide(struct tgt *t) {
#define SET(name) do { t->name = name; t->name##_from = PROV_LIBC; } while (0)
    SET(memmem);
    SET(strsep);
    SET(strcasecmp);
    SET(strncasecmp);
    SET(ffs);
    SET(strtod);
    SET(strtof);
    SET(strtoll);
    SET(strtoull);
    SET(qsort);
    SET(toupper);
    SET(tolower);
#ifdef PROV_LIBC_STRLCPY
    /* musl: BSD strlcpy/strlcat are native; used when libbsd is absent. */
    SET(strlcpy);
    SET(strlcat);
#endif
#undef SET
    t->errno_loc = host_errno;
    t->errno_loc_from = PROV_LIBC;
    t->ctype[0] = isalnum; t->ctype[1] = isalpha; t->ctype[2] = isblank;
    t->ctype[3] = iscntrl; t->ctype[4] = isdigit; t->ctype[5] = isgraph;
    t->ctype[6] = islower; t->ctype[7] = isprint; t->ctype[8] = ispunct;
    t->ctype[9] = isspace; t->ctype[10] = isupper; t->ctype[11] = isxdigit;
    t->ctype_from = PROV_LIBC;
    t->eof = EOF;
#ifdef WITH_LIBBSD
    prov_bsd(t);
#endif
}
