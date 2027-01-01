/* Tirol R01 (original) */
#ifndef _TIROL_STRINGS_H
#define _TIROL_STRINGS_H
#include <sys/types.h>
__BEGIN_DECLS
void bzero(void *, size_t);
void bcopy(const void *, void *, size_t);
int bcmp(const void *, const void *, size_t);
int strcasecmp(const char *, const char *);
int strncasecmp(const char *, const char *, size_t);
int ffs(int); int fls(int);
__END_DECLS
#endif
