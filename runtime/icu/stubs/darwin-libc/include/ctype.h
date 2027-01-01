#ifndef TIROL_SHIM_CTYPE_H
#define TIROL_SHIM_CTYPE_H
#include <_tirol_types.h>
__TIROL_BEGIN
int isalnum(int); int isalpha(int); int isblank(int); int iscntrl(int); int isdigit(int);
int isgraph(int); int islower(int); int isprint(int); int ispunct(int); int isspace(int);
int isupper(int); int isxdigit(int); int tolower(int); int toupper(int);
__TIROL_END
#endif
