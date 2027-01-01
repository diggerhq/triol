/* N06 formatting test: NSLocale, NSCalendar, NSNumberFormatter, NSDateFormatter
 * in en_US, de_DE and fr_FR. Expected strings are hand-written from public CLDR
 * data and Apple's documented Foundation behaviour; they were NOT captured on a
 * Mac (no Mac access for this ticket). Note the spacing code points: U+00A0
 * (no-break space) and U+202F (narrow no-break space) appear as escapes. */
#include "stub_rt.h"
#include "tk_fmt.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int checks, failures;
#define NBSP "\xc2\xa0"
#define NNBSP "\xe2\x80\xaf"

static void expect_str(int line, const char *what, char *got, const char *want) {
    checks++;
    if (!got || strcmp(got, want)) {
        failures++;
        printf("FAIL line %d: %s got \"%s\" want \"%s\"\n", line, what, got ? got : "(nil)", want);
    } else {
        printf("%s = \"%s\"\n", what, got);
    }
    free(got);
}
#define STR(what, expr, want) expect_str(__LINE__, what, (expr), want)
#define CHECK(c) do { checks++; if (!(c)) { failures++; printf("FAIL line %d: %s\n", __LINE__, #c); } } while (0)

static const double T = 731340429;        /* 2024-03-05T14:07:09Z, a Tuesday */
static const double JAN31 = 728352000;    /* 2024-01-31T00:00:00Z */
static const double FEB29 = 730857600;    /* 2024-02-29T00:00:00Z */

typedef struct {
    const char *id, *lang, *country, *dec, *grp, *cursym, *curcode, *metric;
    const char *display_of, *display;
    const char *decimal, *currency, *percent, *none;
    const char *d_short, *d_medium, *d_long, *d_full, *t_short, *tmpl_yMMMd;
    const char *parse_decimal;
    int first_weekday, min_days, week_of_year;
} locale_case;

static const locale_case cases[] = {
    {"en_US", "en", "US", ".", ",", "$", "USD", "0", "de_DE", "German (Germany)",
     "1,234,567.891", "$1,234.50", "26%", "1234",
     "3/5/24", "Mar 5, 2024", "March 5, 2024", "Tuesday, March 5, 2024", "2:07" NNBSP "PM", "Mar 5, 2024",
     "1,234.5", 1, 1, 10},
    {"de_DE", "de", "DE", ",", ".", "\xe2\x82\xac", "EUR", "1", "fr_FR", "Franz\xc3\xb6sisch (Frankreich)",
     "1.234.567,891", "1.234,50" NBSP "\xe2\x82\xac", "26" NBSP "%", "1234",
     "05.03.24", "05.03.2024", "5. M\xc3\xa4rz 2024", "Dienstag, 5. M\xc3\xa4rz 2024", "14:07", "5. M\xc3\xa4rz 2024",
     "1.234,5", 2, 4, 10},
    {"fr_FR", "fr", "FR", ",", NNBSP, "\xe2\x82\xac", "EUR", "1", "en_US", "anglais (\xc3\x89tats-Unis)",
     "1" NNBSP "234" NNBSP "567,891", "1" NNBSP "234,50" NBSP "\xe2\x82\xac", "26" NBSP "%", "1234",  /* revised from NNBSP: CLDR 48 via ICU 78.3; Mac unverified */
     "05/03/2024", "5 mars 2024", "5 mars 2024", "mardi 5 mars 2024", "14:07", "5 mars 2024",
     "1" NNBSP "234,5", 2, 4, 10},
};

static void run_locale(const locale_case *c) {
    char w[96];
    printf("== %s\n", c->id);
    tk_locale *l = tk_locale_make(c->id);
    STR("localeIdentifier", tk_locale_identifier(l), c->id);
    STR("languageCode", tk_locale_object(l, "kCFLocaleLanguageCodeKey"), c->lang);
    STR("countryCode", tk_locale_object(l, "kCFLocaleCountryCodeKey"), c->country);
    STR("decimalSeparator", tk_locale_object(l, "decimal"), c->dec);
    STR("groupingSeparator", tk_locale_object(l, "grouping"), c->grp);
    STR("currencySymbol", tk_locale_object(l, "currencySymbol"), c->cursym);
    STR("currencyCode", tk_locale_object(l, "currencyCode"), c->curcode);
    STR("usesMetricSystem", tk_locale_object(l, "kCFLocaleUsesMetricSystemKey"), c->metric);
    snprintf(w, sizeof w, "displayName(%s)", c->display_of);
    STR(w, tk_locale_display_name(l, c->display_of), c->display);

    tk_numfmt *f = tk_numfmt_make(l, TK_NF_DECIMAL);
    STR("decimal 1234567.891", tk_numfmt_string(f, 1234567.891), c->decimal);
    double v = 0;
    CHECK(tk_numfmt_number(f, c->parse_decimal, &v) && v == 1234.5);
    CHECK(!tk_numfmt_number(f, "12abc", &v));          /* trailing garbage is nil */
    tk_numfmt_free(f);
    f = tk_numfmt_make(l, TK_NF_CURRENCY);
    STR("currency 1234.5", tk_numfmt_string(f, 1234.5), c->currency);
    tk_numfmt_free(f);
    f = tk_numfmt_make(l, TK_NF_PERCENT);
    STR("percent 0.256", tk_numfmt_string(f, 0.256), c->percent);
    tk_numfmt_free(f);
    f = tk_numfmt_make(l, TK_NF_NONE);
    STR("nostyle 1234.5 (half-even)", tk_numfmt_string(f, 1234.5), c->none);
    tk_numfmt_free(f);

    struct { int ds, ts; const char *want, *what; } ds[] = {
        {TK_DF_SHORT, TK_DF_NONE, c->d_short, "date short"},
        {TK_DF_MEDIUM, TK_DF_NONE, c->d_medium, "date medium"},
        {TK_DF_LONG, TK_DF_NONE, c->d_long, "date long"},
        {TK_DF_FULL, TK_DF_NONE, c->d_full, "date full"},
        {TK_DF_NONE, TK_DF_SHORT, c->t_short, "time short"},
    };
    for (unsigned i = 0; i < sizeof ds / sizeof ds[0]; i++) {
        tk_datefmt *d = tk_datefmt_make(l, ds[i].ds, ds[i].ts, "GMT");
        STR(ds[i].what, tk_datefmt_string(d, T), ds[i].want);
        tk_datefmt_free(d);
    }
    tk_datefmt *d = tk_datefmt_make(l, TK_DF_NONE, TK_DF_NONE, "GMT");
    CHECK(tk_datefmt_set_template(d, "yMMMd"));
    STR("template yMMMd", tk_datefmt_string(d, T), c->tmpl_yMMMd);
    tk_datefmt_free(d);

    tk_calendar *cal = tk_calendar_make("gregorian", l, "GMT");
    CHECK(tk_calendar_first_weekday(cal) == c->first_weekday);
    CHECK(tk_calendar_min_days_in_first_week(cal) == c->min_days);
    tk_components k;
    CHECK(tk_calendar_components(cal, T, &k));
    CHECK(k.year == 2024 && k.month == 3 && k.day == 5 && k.hour == 14 && k.minute == 7 && k.second == 9);
    CHECK(k.weekday == 3 && k.era == 1);
    CHECK(k.weekOfYear == c->week_of_year && k.yearForWeekOfYear == 2024);
    printf("firstWeekday=%d minimumDaysInFirstWeek=%d weekday=%ld weekOfYear=%ld\n",
           tk_calendar_first_weekday(cal), tk_calendar_min_days_in_first_week(cal), k.weekday, k.weekOfYear);
    tk_calendar_free(cal);
    tk_locale_free(l);
}

int main(void) {
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) run_locale(&cases[i]);

    printf("== shared\n");
    tk_locale *l = tk_locale_make("en_US");
    tk_numfmt *f = tk_numfmt_make(l, TK_NF_SCIENTIFIC);
    STR("scientific 12345", tk_numfmt_string(f, 12345), "1.2345E4");
    tk_numfmt_free(f);
    f = tk_numfmt_make(l, TK_NF_SPELLOUT);
    STR("spellout 42", tk_numfmt_string(f, 42), "forty-two");
    tk_numfmt_free(f);
    f = tk_numfmt_make(l, TK_NF_DECIMAL);
    tk_numfmt_set_fraction_digits(f, 2, 2);
    tk_numfmt_set_grouping(f, 0);
    STR("decimal min=max=2 no grouping", tk_numfmt_string(f, 1234.5), "1234.50");
    tk_numfmt_free(f);

    /* the NSDate reference epoch: 0 is 2001-01-01T00:00:00Z */
    tk_datefmt *d = tk_datefmt_make(l, TK_DF_NONE, TK_DF_NONE, "GMT");
    tk_datefmt_set_format(d, "yyyy-MM-dd'T'HH:mm:ss");
    STR("dateFormat", tk_datefmt_pattern(d), "yyyy-MM-dd'T'HH:mm:ss");
    STR("reference date", tk_datefmt_string(d, 0), "2001-01-01T00:00:00");
    STR("fixed format", tk_datefmt_string(d, T), "2024-03-05T14:07:09");
    double t = -1;
    CHECK(tk_datefmt_date(d, "2024-03-05T14:07:09", &t) && t == T);
    CHECK(!tk_datefmt_date(d, "2024-13-05T14:07:09", &t));   /* month 13: nil, not lenient */
    tk_datefmt_free(d);
    d = tk_datefmt_make(l, TK_DF_NONE, TK_DF_NONE, "America/New_York");
    tk_datefmt_set_format(d, "yyyy-MM-dd HH:mm zzz");
    STR("time zone America/New_York", tk_datefmt_string(d, T), "2024-03-05 09:07 EST");
    tk_datefmt_free(d);

    tk_calendar *cal = tk_calendar_make("gregorian", l, "GMT");
    tk_components c = {-1, 2001, 1, 1, 0, 0, 0, -1, -1, -1};
    CHECK(tk_calendar_date(cal, &c, &t) && t == 0);
    tk_components one_month = {0};
    one_month.month = 1;
    CHECK(tk_calendar_add(cal, &one_month, JAN31, &t) && t == FEB29);   /* clamps to Feb 29 */
    long loc = 0, len = 0;
    CHECK(tk_calendar_days_in_month(cal, FEB29, &loc, &len) && loc == 1 && len == 29);
    printf("Jan 31 + 1 month = %.0f; February 2024 range = {%ld, %ld}\n", t, loc, len);
    tk_calendar_free(cal);

    /* unimplemented entry points trap as unsupported, not as wrong answers */
    int before = stub_unsupported;
    CHECK(tk_calendar_make("hebrew", l, "GMT") == 0);
    CHECK(stub_unsupported == before + 1 && !strcmp(stub_last_unsupported, "nscalendar_identifier"));
    tk_locale_free(l);

    printf("checks=%d failures=%d\n", checks, failures);
    return failures != 0;
}
