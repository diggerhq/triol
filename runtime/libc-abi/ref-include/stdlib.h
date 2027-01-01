#ifndef _TIROL_REF_STDLIB_H
#define _TIROL_REF_STDLIB_H
#include <_tirol_ref.h>
char *realpath(const char *, char *) __asm("_realpath$DARWIN_EXTSN");
int setenv(const char *, const char *, int);
#endif
