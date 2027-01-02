/* N06 exported API on ICU: NSLocale, NSCalendar, NSNumberFormatter,
 * NSDateFormatter. Tirol-original, Apache-2.0. Strings are UTF-8, malloc'd and
 * owned by the caller. Dates are NSTimeInterval: seconds since
 * 2001-01-01T00:00:00Z (NSDate's reference date). */
#ifndef TK_FMT_H
#define TK_FMT_H
#include "tk_kvc.h"

typedef struct tk_locale tk_locale;
tk_locale *tk_locale_make(const char *identifier);   /* +localeWithLocaleIdentifier: */
void tk_locale_free(tk_locale *l);
char *tk_locale_identifier(const tk_locale *l);       /* -localeIdentifier */
/* -objectForKey: with the NSLocale key's string value: "kCFLocaleLanguageCodeKey",
 * "kCFLocaleCountryCodeKey", "decimal", "grouping", "currencySymbol",
 * "currencyCode", "kCFLocaleUsesMetricSystemKey" (as "1" / "0"). NULL when unknown. */
char *tk_locale_object(const tk_locale *l, const char *key);
/* -displayNameForKey:NSLocaleIdentifier value: */
char *tk_locale_display_name(const tk_locale *l, const char *identifier);

/* NSNumberFormatterStyle values */
enum { TK_NF_NONE = 0, TK_NF_DECIMAL = 1, TK_NF_CURRENCY = 2, TK_NF_PERCENT = 3,
       TK_NF_SCIENTIFIC = 4, TK_NF_SPELLOUT = 5, TK_NF_ORDINAL = 6 };
typedef struct tk_numfmt tk_numfmt;
tk_numfmt *tk_numfmt_make(const tk_locale *l, int style);
void tk_numfmt_free(tk_numfmt *f);
void tk_numfmt_set_fraction_digits(tk_numfmt *f, int min, int max);
void tk_numfmt_set_grouping(tk_numfmt *f, int on);
char *tk_numfmt_string(const tk_numfmt *f, double v);             /* -stringFromNumber: */
int tk_numfmt_number(const tk_numfmt *f, const char *s, double *out); /* -numberFromString:, 0 = nil */

/* NSDateFormatterStyle values */
enum { TK_DF_NONE = 0, TK_DF_SHORT = 1, TK_DF_MEDIUM = 2, TK_DF_LONG = 3, TK_DF_FULL = 4 };
typedef struct tk_datefmt tk_datefmt;
tk_datefmt *tk_datefmt_make(const tk_locale *l, int date_style, int time_style, const char *tz);
void tk_datefmt_free(tk_datefmt *f);
int tk_datefmt_set_format(tk_datefmt *f, const char *pattern);      /* -setDateFormat: */
int tk_datefmt_set_template(tk_datefmt *f, const char *tmpl);       /* -setLocalizedDateFormatFromTemplate: */
char *tk_datefmt_pattern(const tk_datefmt *f);                      /* -dateFormat */
char *tk_datefmt_string(const tk_datefmt *f, double t);             /* -stringFromDate: */
int tk_datefmt_date(const tk_datefmt *f, const char *s, double *t); /* -dateFromString:, 0 = nil */

/* NSCalendar (gregorian only; others trap as unsupported) */
typedef struct tk_calendar tk_calendar;
typedef struct tk_components {   /* NSDateComponents; -1 = NSDateComponentUndefined */
    long era, year, month, day, hour, minute, second, weekday, weekOfYear, yearForWeekOfYear;
} tk_components;
tk_calendar *tk_calendar_make(const char *identifier, const tk_locale *l, const char *tz);
void tk_calendar_free(tk_calendar *c);
int tk_calendar_first_weekday(const tk_calendar *c);        /* 1 = Sunday */
int tk_calendar_min_days_in_first_week(const tk_calendar *c);
int tk_calendar_components(const tk_calendar *c, double t, tk_components *out);
int tk_calendar_date(const tk_calendar *c, const tk_components *in, double *t);  /* -dateFromComponents: */
/* -dateByAddingComponents:toDate:options:0; fields left at 0 are not added. */
int tk_calendar_add(const tk_calendar *c, const tk_components *delta, double t, double *out);
/* -rangeOfUnit:NSCalendarUnitDay inUnit:NSCalendarUnitMonth forDate: */
int tk_calendar_days_in_month(const tk_calendar *c, double t, long *location, long *length);
#endif
