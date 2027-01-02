/* Negative control (L05-3): an ungetc byte survives fseek. The shim
 * remembers the last byte pushed back on each stream until it is read and
 * pushes it back again after every successful fseek. LD_PRELOAD only;
 * test configuration. Apache-2.0. */
#define _GNU_SOURCE 1
#include <dlfcn.h>
#include <stdio.h>

static FILE *held_f;
static int held_c = EOF;

int ungetc(int c, FILE *f) {
    static int (*real)(int, FILE *);
    if (!real) real = (int (*)(int, FILE *))dlsym(RTLD_NEXT, "ungetc");
    int r = real(c, f);
    if (r != EOF) { held_f = f; held_c = r; }
    return r;
}

int fgetc(FILE *f) {
    static int (*real)(FILE *);
    if (!real) real = (int (*)(FILE *))dlsym(RTLD_NEXT, "fgetc");
    if (f == held_f) held_c = EOF;
    return real(f);
}

int fseek(FILE *f, long off, int whence) {
    static int (*real)(FILE *, long, int);
    static int (*unget)(int, FILE *);
    if (!real) real = (int (*)(FILE *, long, int))dlsym(RTLD_NEXT, "fseek");
    if (!unget) unget = (int (*)(int, FILE *))dlsym(RTLD_NEXT, "ungetc");
    int c = f == held_f ? held_c : EOF;
    int r = real(f, off, whence);
    if (r == 0 && c != EOF) unget(c, f);
    return r;
}
