/* NSLocale, NSCalendar, NSNumberFormatter and NSDateFormatter on ICU's C API.
 * Tirol-original, Apache-2.0. ICU itself (Unicode license) is R04's; this file
 * only calls its public C API, and host tests link the system ICU as R04's
 * stand-in.
 *
 * Foundation behaviour layered on ICU, from Apple's public documentation:
 * NSNumberFormatterNoStyle has no fraction digits and no grouping; the default
 * rounding mode is half-even; NSDateFormatter styles map short/medium/long/full
 * to ICU's; dates are seconds since 2001 rather than ICU's milliseconds since 1970. */
#include "tk_fmt.h"
#include "internal.h"
#include <unicode/ucal.h>
#include <unicode/ucurr.h>
#include <unicode/udat.h>
#include <unicode/udatpg.h>
#include <unicode/uloc.h>
#include <unicode/ulocdata.h>
#include <unicode/unum.h>
#include <unicode/ustring.h>

#ifdef TK_MUTANT_UNIX_EPOCH   /* negative control: forget NSDate's 2001 epoch */
#define REF_1970 0.0
#else
#define REF_1970 978307200.0  /* seconds from 1970 to 2001 */
#endif
static UDate to_udate(double t) { return (t + REF_1970) * 1000.0; }
static double from_udate(UDate d) { return d / 1000.0 - REF_1970; }

static char *u8(const UChar *u, int32_t n) {
    UErrorCode e = U_ZERO_ERROR;
    int32_t len = 0;
    u_strToUTF8(0, 0, &len, u, n, &e);
    e = U_ZERO_ERROR;
    char *s = tk_xalloc((tk_size)len + 1);
    u_strToUTF8(s, len + 1, 0, u, n, &e);
    return U_FAILURE(e) ? (free(s), (char *)0) : s;
}
static UChar *u16(const char *s, int32_t *n) {
    UErrorCode e = U_ZERO_ERROR;
    int32_t len = 0;
    u_strFromUTF8(0, 0, &len, s, -1, &e);
    e = U_ZERO_ERROR;
    UChar *u = tk_xalloc(((tk_size)len + 1) * sizeof(UChar));
    u_strFromUTF8(u, len + 1, 0, s, -1, &e);
    if (n) *n = len;
    return u;
}

/* ---- NSLocale */
struct tk_locale { char id[ULOC_FULLNAME_CAPACITY]; };

tk_locale *tk_locale_make(const char *identifier) {
    tk_locale *l = tk_xalloc(sizeof *l);
    UErrorCode e = U_ZERO_ERROR;
    uloc_canonicalize(identifier, l->id, sizeof l->id, &e);
    if (U_FAILURE(e)) { free(l); tk_raise("NSInvalidArgumentException", "bad locale identifier"); return 0; }
    return l;
}
void tk_locale_free(tk_locale *l) { free(l); }
char *tk_locale_identifier(const tk_locale *l) { return tk_strdup(l->id); }

static char *symbol(const tk_locale *l, UNumberFormatStyle st, UNumberFormatSymbol sym) {
    UErrorCode e = U_ZERO_ERROR;
    UNumberFormat *f = unum_open(st, 0, 0, l->id, 0, &e);
    if (U_FAILURE(e)) return 0;
    UChar b[64];
    int32_t n = unum_getSymbol(f, sym, b, 64, &e);
    unum_close(f);
    return U_FAILURE(e) ? 0 : u8(b, n);
}

char *tk_locale_object(const tk_locale *l, const char *key) {
    char b[ULOC_FULLNAME_CAPACITY];
    UErrorCode e = U_ZERO_ERROR;
    if (tk_streq(key, "kCFLocaleLanguageCodeKey")) { uloc_getLanguage(l->id, b, sizeof b, &e); return U_FAILURE(e) ? 0 : tk_strdup(b); }
    if (tk_streq(key, "kCFLocaleCountryCodeKey")) { uloc_getCountry(l->id, b, sizeof b, &e); return U_FAILURE(e) || !*b ? 0 : tk_strdup(b); }
    if (tk_streq(key, "decimal")) return symbol(l, UNUM_DECIMAL, UNUM_DECIMAL_SEPARATOR_SYMBOL);
    if (tk_streq(key, "grouping")) return symbol(l, UNUM_DECIMAL, UNUM_GROUPING_SEPARATOR_SYMBOL);
    if (tk_streq(key, "currencySymbol")) return symbol(l, UNUM_CURRENCY, UNUM_CURRENCY_SYMBOL);
    if (tk_streq(key, "currencyCode")) {
        UChar c[8];
        int32_t n = ucurr_forLocale(l->id, c, 8, &e);
        return U_FAILURE(e) || !n ? 0 : u8(c, n);
    }
    if (tk_streq(key, "kCFLocaleUsesMetricSystemKey")) {
        UMeasurementSystem m = ulocdata_getMeasurementSystem(l->id, &e);
        return U_FAILURE(e) ? 0 : tk_strdup(m == UMS_SI ? "1" : "0");
    }
    tk_unsupported("nslocale_key");
    return 0;
}

char *tk_locale_display_name(const tk_locale *l, const char *identifier) {
    UChar b[256];
    UErrorCode e = U_ZERO_ERROR;
    int32_t n = uloc_getDisplayName(identifier, l->id, b, 256, &e);
    return U_FAILURE(e) ? 0 : u8(b, n);
}

/* ---- NSNumberFormatter */
struct tk_numfmt { UNumberFormat *f; };

tk_numfmt *tk_numfmt_make(const tk_locale *l, int style) {
    static const UNumberFormatStyle map[] = {UNUM_DECIMAL, UNUM_DECIMAL, UNUM_CURRENCY, UNUM_PERCENT,
                                             UNUM_SCIENTIFIC, UNUM_SPELLOUT, UNUM_ORDINAL};
    if (style < 0 || style > TK_NF_ORDINAL) { tk_unsupported("nsnumberformatter_style"); return 0; }
    UErrorCode e = U_ZERO_ERROR;
    tk_numfmt *f = tk_xalloc(sizeof *f);
    f->f = unum_open(map[style], 0, 0, l->id, 0, &e);
    if (U_FAILURE(e)) { free(f); tk_raise("NSInvalidArgumentException", u_errorName(e)); return 0; }
    unum_setAttribute(f->f, UNUM_ROUNDING_MODE, UNUM_ROUND_HALFEVEN);
    if (style == TK_NF_NONE) {
        unum_setAttribute(f->f, UNUM_MAX_FRACTION_DIGITS, 0);
        unum_setAttribute(f->f, UNUM_GROUPING_USED, 0);
    }
    return f;
}
void tk_numfmt_free(tk_numfmt *f) { if (f) { unum_close(f->f); free(f); } }
void tk_numfmt_set_fraction_digits(tk_numfmt *f, int min, int max) {
    unum_setAttribute(f->f, UNUM_MIN_FRACTION_DIGITS, min);
    unum_setAttribute(f->f, UNUM_MAX_FRACTION_DIGITS, max);
}
void tk_numfmt_set_grouping(tk_numfmt *f, int on) { unum_setAttribute(f->f, UNUM_GROUPING_USED, on); }
char *tk_numfmt_string(const tk_numfmt *f, double v) {
    UChar b[512];
    UErrorCode e = U_ZERO_ERROR;
    int32_t n = unum_formatDouble(f->f, v, b, 512, 0, &e);
    return U_FAILURE(e) ? 0 : u8(b, n);
}
int tk_numfmt_number(const tk_numfmt *f, const char *s, double *out) {
    int32_t n, pos = 0;
    UChar *u = u16(s, &n);
    UErrorCode e = U_ZERO_ERROR;
    double v = unum_parseDouble(f->f, u, n, &pos, &e);
    free(u);
    if (U_FAILURE(e) || pos != n) return 0;  /* Foundation rejects trailing garbage */
    *out = v;
    return 1;
}

/* ---- NSDateFormatter */
struct tk_datefmt { UDateFormat *f; char id[ULOC_FULLNAME_CAPACITY]; };
static UDateFormatStyle dstyle(int s) {
    switch (s) {
    case TK_DF_SHORT: return UDAT_SHORT;
    case TK_DF_MEDIUM: return UDAT_MEDIUM;
    case TK_DF_LONG: return UDAT_LONG;
    case TK_DF_FULL: return UDAT_FULL;
    default: return UDAT_NONE;
    }
}
tk_datefmt *tk_datefmt_make(const tk_locale *l, int ds, int ts, const char *tz) {
    int32_t n;
    UChar *z = u16(tz ? tz : "GMT", &n);
    UErrorCode e = U_ZERO_ERROR;
    tk_datefmt *f = tk_xalloc(sizeof *f);
    f->f = udat_open(dstyle(ts), dstyle(ds), l->id, z, n, 0, -1, &e);
    free(z);
    if (U_FAILURE(e)) { free(f); tk_raise("NSInvalidArgumentException", u_errorName(e)); return 0; }
    memcpy(f->id, l->id, sizeof f->id);
    udat_setLenient(f->f, 0);  /* Foundation's dateFromString: is strict by default */
    return f;
}
void tk_datefmt_free(tk_datefmt *f) { if (f) { udat_close(f->f); free(f); } }
int tk_datefmt_set_format(tk_datefmt *f, const char *pattern) {
    int32_t n;
    UChar *u = u16(pattern, &n);
    udat_applyPattern(f->f, 0, u, n);
    free(u);
    return 1;
}
int tk_datefmt_set_template(tk_datefmt *f, const char *tmpl) {
    UErrorCode e = U_ZERO_ERROR;
    UDateTimePatternGenerator *g = udatpg_open(f->id, &e);
    if (U_FAILURE(e)) return 0;
    int32_t n;
    UChar *u = u16(tmpl, &n), best[256];
    int32_t bn = udatpg_getBestPattern(g, u, n, best, 256, &e);
    free(u);
    udatpg_close(g);
    if (U_FAILURE(e)) return 0;
    udat_applyPattern(f->f, 0, best, bn);
    return 1;
}
char *tk_datefmt_pattern(const tk_datefmt *f) {
    UChar b[256];
    UErrorCode e = U_ZERO_ERROR;
    int32_t n = udat_toPattern(f->f, 0, b, 256, &e);
    return U_FAILURE(e) ? 0 : u8(b, n);
}
char *tk_datefmt_string(const tk_datefmt *f, double t) {
    UChar b[256];
    UErrorCode e = U_ZERO_ERROR;
    int32_t n = udat_format(f->f, to_udate(t), b, 256, 0, &e);
    return U_FAILURE(e) ? 0 : u8(b, n);
}
int tk_datefmt_date(const tk_datefmt *f, const char *s, double *t) {
    int32_t n, pos = 0;
    UChar *u = u16(s, &n);
    UErrorCode e = U_ZERO_ERROR;
    UDate d = udat_parse(f->f, u, n, &pos, &e);
    free(u);
    if (U_FAILURE(e) || pos != n) return 0;
    *t = from_udate(d);
    return 1;
}

/* ---- NSCalendar */
struct tk_calendar { UCalendar *c; };

tk_calendar *tk_calendar_make(const char *identifier, const tk_locale *l, const char *tz) {
    if (!tk_streq(identifier, "gregorian")) { tk_unsupported("nscalendar_identifier"); return 0; }
    int32_t n;
    UChar *z = u16(tz ? tz : "GMT", &n);
    UErrorCode e = U_ZERO_ERROR;
    tk_calendar *c = tk_xalloc(sizeof *c);
    char id[ULOC_FULLNAME_CAPACITY + 32];
    tk_size k = tk_strlen(l->id);
    memcpy(id, l->id, k);
    memcpy(id + k, "@calendar=gregorian", 20);
    c->c = ucal_open(z, n, id, UCAL_GREGORIAN, &e);
    free(z);
    if (U_FAILURE(e)) { free(c); tk_raise("NSInvalidArgumentException", u_errorName(e)); return 0; }
    /* NSCalendar's gregorian calendar is proleptic: no Julian cutover */
    ucal_setGregorianChange(c->c, -8.64e15, &e);
    return c;
}
void tk_calendar_free(tk_calendar *c) { if (c) { ucal_close(c->c); free(c); } }
int tk_calendar_first_weekday(const tk_calendar *c) { return ucal_getAttribute(c->c, UCAL_FIRST_DAY_OF_WEEK); }
int tk_calendar_min_days_in_first_week(const tk_calendar *c) { return ucal_getAttribute(c->c, UCAL_MINIMAL_DAYS_IN_FIRST_WEEK); }

int tk_calendar_components(const tk_calendar *c, double t, tk_components *o) {
    UErrorCode e = U_ZERO_ERROR;
    ucal_setMillis(c->c, to_udate(t), &e);
    o->era = ucal_get(c->c, UCAL_ERA, &e);
    o->year = ucal_get(c->c, UCAL_YEAR, &e);
    o->month = ucal_get(c->c, UCAL_MONTH, &e) + 1;   /* ICU months are 0-based */
    o->day = ucal_get(c->c, UCAL_DATE, &e);
    o->hour = ucal_get(c->c, UCAL_HOUR_OF_DAY, &e);
    o->minute = ucal_get(c->c, UCAL_MINUTE, &e);
    o->second = ucal_get(c->c, UCAL_SECOND, &e);
    o->weekday = ucal_get(c->c, UCAL_DAY_OF_WEEK, &e);
    o->weekOfYear = ucal_get(c->c, UCAL_WEEK_OF_YEAR, &e);
    o->yearForWeekOfYear = ucal_get(c->c, UCAL_YEAR_WOY, &e);
    return U_SUCCESS(e);
}

int tk_calendar_date(const tk_calendar *c, const tk_components *in, double *t) {
    UErrorCode e = U_ZERO_ERROR;
    ucal_clear(c->c);
    ucal_set(c->c, UCAL_ERA, in->era < 0 ? 1 : (int32_t)in->era);
    ucal_setDateTime(c->c, (int32_t)in->year, (int32_t)(in->month < 0 ? 0 : in->month - 1),
                     (int32_t)(in->day < 0 ? 1 : in->day), (int32_t)(in->hour < 0 ? 0 : in->hour),
                     (int32_t)(in->minute < 0 ? 0 : in->minute), (int32_t)(in->second < 0 ? 0 : in->second), &e);
    UDate d = ucal_getMillis(c->c, &e);
    if (U_FAILURE(e)) return 0;
    *t = from_udate(d);
    return 1;
}

int tk_calendar_add(const tk_calendar *c, const tk_components *dl, double t, double *out) {
    UErrorCode e = U_ZERO_ERROR;
    ucal_setMillis(c->c, to_udate(t), &e);
    /* largest unit first, as Foundation documents for dateByAddingComponents: */
    if (dl->year) ucal_add(c->c, UCAL_YEAR, (int32_t)dl->year, &e);
    if (dl->month) ucal_add(c->c, UCAL_MONTH, (int32_t)dl->month, &e);
    if (dl->day) ucal_add(c->c, UCAL_DATE, (int32_t)dl->day, &e);
    if (dl->hour) ucal_add(c->c, UCAL_HOUR_OF_DAY, (int32_t)dl->hour, &e);
    if (dl->minute) ucal_add(c->c, UCAL_MINUTE, (int32_t)dl->minute, &e);
    if (dl->second) ucal_add(c->c, UCAL_SECOND, (int32_t)dl->second, &e);
    UDate d = ucal_getMillis(c->c, &e);
    if (U_FAILURE(e)) return 0;
    *out = from_udate(d);
    return 1;
}

int tk_calendar_days_in_month(const tk_calendar *c, double t, long *loc, long *len) {
    UErrorCode e = U_ZERO_ERROR;
    ucal_setMillis(c->c, to_udate(t), &e);
    *loc = ucal_getLimit(c->c, UCAL_DATE, UCAL_ACTUAL_MINIMUM, &e);
    *len = ucal_getLimit(c->c, UCAL_DATE, UCAL_ACTUAL_MAXIMUM, &e) - *loc + 1;
    return U_SUCCESS(e);
}
