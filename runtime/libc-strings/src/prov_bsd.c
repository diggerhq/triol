/* L05-4 provider: BSD functions looked up in libbsd by name at run time.
 * dlsym keeps the binding explicit: a glibc symbol of the same name
 * (strlcpy, strlcat since 2.38) never stands in for the libbsd one. */
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include "tgt.h"

#ifndef LIBBSD_SO
#define LIBBSD_SO "libbsd.so.0"
#endif

void prov_bsd(struct tgt *t) {
    void *h = dlopen(LIBBSD_SO, RTLD_NOW | RTLD_LOCAL);
    if (!h) {
        fprintf(stderr, "prov_bsd: %s\n", dlerror());
        exit(2);
    }
#define BSD(name) do { void *p = dlsym(h, #name); \
        if (p) { *(void **)&t->name = p; t->name##_from = "libbsd"; } } while (0)
    BSD(strlcpy);
    BSD(strlcat);
    BSD(strnstr);
    BSD(strtonum);
    BSD(heapsort);
    BSD(mergesort);
    BSD(fls);
    /* libbsd has no qsort_r: glibc's is thunk-last and is never bound here. */
#undef BSD
}
