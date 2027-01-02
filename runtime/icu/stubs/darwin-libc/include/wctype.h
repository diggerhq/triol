#ifndef TIROL_SHIM_WCTYPE_H
#define TIROL_SHIM_WCTYPE_H
#include <_tirol_types.h>
#ifndef WEOF
#define WEOF ((wint_t)-1)
#endif
typedef unsigned long wctype_t;
typedef int wctrans_t;
__TIROL_BEGIN
int iswalnum(wint_t); int iswalpha(wint_t); int iswblank(wint_t); int iswcntrl(wint_t);
int iswdigit(wint_t); int iswgraph(wint_t); int iswlower(wint_t); int iswprint(wint_t);
int iswpunct(wint_t); int iswspace(wint_t); int iswupper(wint_t); int iswxdigit(wint_t);
int iswctype(wint_t, wctype_t); wctype_t wctype(const char *);
wint_t towlower(wint_t); wint_t towupper(wint_t);
wint_t towctrans(wint_t, wctrans_t); wctrans_t wctrans(const char *);
__TIROL_END
#endif
