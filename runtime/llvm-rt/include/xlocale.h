/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
/* Darwin exposes the POSIX-2008 locale_t API and the BSD *_l variants here. */
#ifndef _TIROL_XLOCALE_H
#define _TIROL_XLOCALE_H
#include <_tirol/types.h>
#include <stddef.h>
#include <stdarg.h>
#define LC_COLLATE_MASK (1 << 0)
#define LC_CTYPE_MASK (1 << 1)
#define LC_MESSAGES_MASK (1 << 2)
#define LC_MONETARY_MASK (1 << 3)
#define LC_NUMERIC_MASK (1 << 4)
#define LC_TIME_MASK (1 << 5)
#define _LC_NUM_MASK 6
#define LC_ALL_MASK (LC_COLLATE_MASK | LC_CTYPE_MASK | LC_MESSAGES_MASK | LC_MONETARY_MASK | LC_NUMERIC_MASK | LC_TIME_MASK)
#define LC_GLOBAL_LOCALE ((locale_t)-1)
#define LC_C_LOCALE ((locale_t)0)
struct lconv; struct tm; typedef struct __sFILE FILE;
__TIROL_BEGIN
locale_t duplocale(locale_t);
int freelocale(locale_t);
struct lconv *localeconv_l(locale_t);
locale_t newlocale(int, const char *, locale_t);
const char *querylocale(int, locale_t);
locale_t uselocale(locale_t);
int ___mb_cur_max_l(locale_t);
#define MB_CUR_MAX_L(x) ((size_t)___mb_cur_max_l(x))
/* ctype */
int isalnum_l(int, locale_t); int isalpha_l(int, locale_t); int isblank_l(int, locale_t);
int iscntrl_l(int, locale_t); int isdigit_l(int, locale_t); int isgraph_l(int, locale_t);
int islower_l(int, locale_t); int isprint_l(int, locale_t); int ispunct_l(int, locale_t);
int isspace_l(int, locale_t); int isupper_l(int, locale_t); int isxdigit_l(int, locale_t);
int tolower_l(int, locale_t); int toupper_l(int, locale_t);
/* wctype */
int iswalnum_l(__darwin_wint_t, locale_t); int iswalpha_l(__darwin_wint_t, locale_t);
int iswblank_l(__darwin_wint_t, locale_t); int iswcntrl_l(__darwin_wint_t, locale_t);
int iswdigit_l(__darwin_wint_t, locale_t); int iswgraph_l(__darwin_wint_t, locale_t);
int iswlower_l(__darwin_wint_t, locale_t); int iswprint_l(__darwin_wint_t, locale_t);
int iswpunct_l(__darwin_wint_t, locale_t); int iswspace_l(__darwin_wint_t, locale_t);
int iswupper_l(__darwin_wint_t, locale_t); int iswxdigit_l(__darwin_wint_t, locale_t);
int iswctype_l(__darwin_wint_t, __uint32_t, locale_t); __uint32_t wctype_l(const char *, locale_t);
__darwin_wint_t towlower_l(__darwin_wint_t, locale_t); __darwin_wint_t towupper_l(__darwin_wint_t, locale_t);
/* stdio */
int asprintf_l(char **, locale_t, const char *, ...);
int snprintf_l(char *, size_t, locale_t, const char *, ...);
int sprintf_l(char *, locale_t, const char *, ...);
int sscanf_l(const char *, locale_t, const char *, ...);
int vasprintf_l(char **, locale_t, const char *, va_list);
int vsnprintf_l(char *, size_t, locale_t, const char *, va_list);
int vsscanf_l(const char *, locale_t, const char *, va_list);
int fprintf_l(FILE *, locale_t, const char *, ...);
/* stdlib */
double strtod_l(const char *, char **, locale_t);
float strtof_l(const char *, char **, locale_t);
long double strtold_l(const char *, char **, locale_t);
long strtol_l(const char *, char **, int, locale_t);
long long strtoll_l(const char *, char **, int, locale_t);
unsigned long strtoul_l(const char *, char **, int, locale_t);
unsigned long long strtoull_l(const char *, char **, int, locale_t);
int mbtowc_l(wchar_t *, const char *, size_t, locale_t);
int wctomb_l(char *, wchar_t, locale_t);
size_t mbstowcs_l(wchar_t *, const char *, size_t, locale_t);
size_t wcstombs_l(char *, const wchar_t *, size_t, locale_t);
/* string */
int strcoll_l(const char *, const char *, locale_t);
size_t strxfrm_l(char *, const char *, size_t, locale_t);
int strcasecmp_l(const char *, const char *, locale_t);
int strncasecmp_l(const char *, const char *, size_t, locale_t);
/* time */
size_t strftime_l(char *, size_t, const char *, const struct tm *, locale_t);
char *strptime_l(const char *, const char *, struct tm *, locale_t);
/* wchar */
__darwin_wint_t btowc_l(int, locale_t);
int wctob_l(__darwin_wint_t, locale_t);
size_t mbrlen_l(const char *, size_t, __darwin_mbstate_t *, locale_t);
size_t mbrtowc_l(wchar_t *, const char *, size_t, __darwin_mbstate_t *, locale_t);
int mbsinit_l(const __darwin_mbstate_t *, locale_t);
size_t mbsrtowcs_l(wchar_t *, const char **, size_t, __darwin_mbstate_t *, locale_t);
size_t mbsnrtowcs_l(wchar_t *, const char **, size_t, size_t, __darwin_mbstate_t *, locale_t);
size_t wcrtomb_l(char *, wchar_t, __darwin_mbstate_t *, locale_t);
size_t wcsrtombs_l(char *, const wchar_t **, size_t, __darwin_mbstate_t *, locale_t);
size_t wcsnrtombs_l(char *, const wchar_t **, size_t, size_t, __darwin_mbstate_t *, locale_t);
int wcscoll_l(const wchar_t *, const wchar_t *, locale_t);
size_t wcsxfrm_l(wchar_t *, const wchar_t *, size_t, locale_t);
size_t wcsftime_l(wchar_t *, size_t, const wchar_t *, const struct tm *, locale_t);
__TIROL_END
#endif
