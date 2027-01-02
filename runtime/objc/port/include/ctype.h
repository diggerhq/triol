/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_CTYPE_H
#define _TIROL_CTYPE_H
#include <_tirol_cdefs.h>
__BEGIN_DECLS
int isalnum(int); int isalpha(int); int isdigit(int); int isspace(int); int isupper(int); int islower(int);
int isxdigit(int); int isprint(int); int ispunct(int); int iscntrl(int); int isgraph(int); int isblank(int);
int toupper(int); int tolower(int);
__END_DECLS
#endif
