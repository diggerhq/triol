/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_NL_TYPES_H
#define _TIROL_NL_TYPES_H
#include <_tirol/types.h>
#define NL_SETD 1
#define NL_CAT_LOCALE 1
typedef struct __nl_cat_d *nl_catd;
typedef int nl_item;
__TIROL_BEGIN
nl_catd catopen(const char *, int);
char *catgets(nl_catd, int, int, const char *);
int catclose(nl_catd);
__TIROL_END
#endif
