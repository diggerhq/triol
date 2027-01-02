/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_STRINGS_H
#define _TIROL_STRINGS_H
#include <string.h>
__TIROL_BEGIN
int strcasecmp(const char *, const char *);
int strncasecmp(const char *, const char *, size_t);
int ffs(int);
__TIROL_END
#endif
