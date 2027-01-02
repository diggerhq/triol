/* R04 ICU probe: calls uregex, ucol, udat, ucal directly (the way Mac apps call
 * libicucore) and prints one "key<TAB>value" line per observation. The same file
 * is built for the Mac (reference), the Linux host (candidate, same ICU sources)
 * and arm64 Tirol (guest); runtime/icu/tools/grade.py compares the outputs.
 * Original Tirol code. Only public ICU C API declarations are used; on the Mac
 * they are declared here, since Apple does not ship ICU headers. */
#include <stdio.h>
#include <string.h>
#include <stdint.h>

typedef uint16_t UChar;
typedef int8_t UBool;
typedef int UErrorCode;
typedef double UDate;
typedef uint8_t UVersionInfo[4];
typedef struct URegularExpression URegularExpression;
typedef void UCollator;
typedef void UDateFormat;
typedef void UCalendar;
#define U_FAILURE(e) ((e) > 0)

/* uregex / ustring (the corpus apps' 14 symbols, plus a few neighbours) */
const char *u_errorName(UErrorCode);
int32_t u_strlen(const UChar *);
UChar *u_uastrcpy(UChar *, const char *);
char *u_austrcpy(char *, const UChar *);
void u_getVersion(UVersionInfo);
void u_getUnicodeVersion(UVersionInfo);
void u_getDataVersion(UVersionInfo, UErrorCode *);
URegularExpression *uregex_open(const UChar *, int32_t, uint32_t, void *, UErrorCode *);
URegularExpression *uregex_clone(const URegularExpression *, UErrorCode *);
void uregex_close(URegularExpression *);
void uregex_setText(URegularExpression *, const UChar *, int32_t, UErrorCode *);
UBool uregex_find(URegularExpression *, int32_t, UErrorCode *);
UBool uregex_findNext(URegularExpression *, UErrorCode *);
int32_t uregex_start(URegularExpression *, int32_t, UErrorCode *);
int32_t uregex_end(URegularExpression *, int32_t, UErrorCode *);
int32_t uregex_groupCount(URegularExpression *, UErrorCode *);
void uregex_reset(URegularExpression *, int32_t, UErrorCode *);
int32_t uregex_appendReplacement(URegularExpression *, const UChar *, int32_t, UChar **, int32_t *, UErrorCode *);
int32_t uregex_appendTail(URegularExpression *, UChar **, int32_t *, UErrorCode *);
/* ucol */
UCollator *ucol_open(const char *, UErrorCode *);
void ucol_close(UCollator *);
int ucol_strcoll(const UCollator *, const UChar *, int32_t, const UChar *, int32_t);
void ucol_getUCAVersion(const UCollator *, UVersionInfo);
int32_t ucol_getSortKey(const UCollator *, const UChar *, int32_t, uint8_t *, int32_t);
/* udat / ucal */
UDateFormat *udat_open(int, int, const char *, const UChar *, int32_t, const UChar *, int32_t, UErrorCode *);
void udat_close(UDateFormat *);
int32_t udat_format(const UDateFormat *, UDate, UChar *, int32_t, void *, UErrorCode *);
UDate udat_parse(const UDateFormat *, const UChar *, int32_t, int32_t *, UErrorCode *);
UCalendar *ucal_open(const UChar *, int32_t, const char *, int, UErrorCode *);
void ucal_close(UCalendar *);
void ucal_setMillis(UCalendar *, UDate, UErrorCode *);
int32_t ucal_get(const UCalendar *, int, UErrorCode *);
const char *ucal_getTZDataVersion(UErrorCode *);

#define UDAT_FULL 0
#define UDAT_MEDIUM 2
#define UDAT_PATTERN (-2)
#define UCAL_GREGORIAN 1
#define UCAL_YEAR 1
#define UCAL_MONTH 2
#define UCAL_DAY_OF_MONTH 5
#define UCAL_HOUR_OF_DAY 11
#define UCAL_ZONE_OFFSET 15
#define UCAL_DST_OFFSET 16

static int failures;

static void ver(const char *k, const UVersionInfo v) {
    printf("%s\t%d.%d.%d.%d\n", k, v[0], v[1], v[2], v[3]);
}

static void err(const char *k, UErrorCode e) {
    if (U_FAILURE(e)) {
        printf("%s\terror %s\n", k, u_errorName(e));
        failures++;
    }
}

static void ustr(const char *k, const UChar *s, int32_t n) {
    /* UTF-16 as hex: byte-exact, locale-independent output */
    printf("%s\t", k);
    for (int32_t i = 0; i < n; i++) printf("%s%04x", i ? " " : "", s[i]);
    printf("\n");
}

static void regex(void) {
    UErrorCode e = 0;
    UChar pat[64], text[128], rep[32], out[256], *dest = out;
    int32_t cap = 256;
    u_uastrcpy(pat, "(\\w+)@(\\w+)\\.com");
    u_uastrcpy(text, "mail ann@example.com, bob@test.com; done");
    u_uastrcpy(rep, "<$2:$1>");
    URegularExpression *re = uregex_open(pat, u_strlen(pat), 0, NULL, &e);
    err("uregex_open", e);
    if (!re) return;
    printf("uregex_groupCount\t%d\n", uregex_groupCount(re, &e));
    uregex_setText(re, text, u_strlen(text), &e);
    int n = 0;
    while (uregex_findNext(re, &e)) {
        printf("uregex_match.%d\t%d-%d g1=%d-%d\n", n++, uregex_start(re, 0, &e), uregex_end(re, 0, &e),
               uregex_start(re, 1, &e), uregex_end(re, 1, &e));
        uregex_appendReplacement(re, rep, u_strlen(rep), &dest, &cap, &e);
    }
    uregex_appendTail(re, &dest, &cap, &e);
    err("uregex_replace", e);
    char a[256];
    u_austrcpy(a, out);
    printf("uregex_replaced\t%s\n", a);
    URegularExpression *c = uregex_clone(re, &e);
    uregex_setText(c, text, u_strlen(text), &e);
    int found = uregex_find(c, 10, &e); /* separate statements: argument order is unspecified */
    printf("uregex_clone_find\t%d %d\n", found, uregex_start(c, 0, &e));
    uregex_reset(c, 0, &e);
    found = uregex_findNext(c, &e);
    printf("uregex_reset_findNext\t%d %d\n", found, uregex_start(c, 0, &e));
    err("uregex_clone", e);
    uregex_close(c);
    uregex_close(re);
    /* Unicode-aware classes: Greek, Devanagari digits, an emoji */
    e = 0;
    u_uastrcpy(pat, "\\p{Script=Greek}+|\\p{Nd}+|\\p{Extended_Pictographic}");
    static const UChar t2[] = {0x03b1, 0x03b2, 0x0020, 0x0967, 0x0968, 0x0020, 0xd83d, 0xde00, 0};
    re = uregex_open(pat, u_strlen(pat), 0, NULL, &e);
    uregex_setText(re, t2, u_strlen(t2), &e);
    n = 0;
    while (uregex_findNext(re, &e))
        printf("uregex_uprop.%d\t%d-%d\n", n++, uregex_start(re, 0, &e), uregex_end(re, 0, &e));
    err("uregex_uprop", e);
    uregex_close(re);
    /* negative: a bad pattern names the error */
    e = 0;
    u_uastrcpy(pat, "(unclosed");
    re = uregex_open(pat, u_strlen(pat), 0, NULL, &e);
    printf("uregex_bad_pattern\t%s %s\n", u_errorName(e), re ? "handle" : "null");
    if (re) uregex_close(re);
}

static void collate(void) {
    static const char *locs[] = {"en_US", "de_DE", "sv_SE", "ja_JP", "root"};
    static const char *pairs[][2] = {{"a", "B"}, {"\xc3\xa4", "z"}, {"resume", "r\xc3\xa9sum\xc3\xa9"}};
    for (unsigned i = 0; i < sizeof locs / sizeof *locs; i++) {
        UErrorCode e = 0;
        UCollator *c = ucol_open(locs[i], &e);
        err("ucol_open", e);
        if (!c) continue;
        if (i == 0) {
            UVersionInfo v;
            ucol_getUCAVersion(c, v);
            ver("ucol_UCAVersion", v);
        }
        for (unsigned p = 0; p < 3; p++) {
            UChar a[32], b[32];
            /* UTF-8 literals -> UTF-16 via a tiny decoder (Latin-1 range only) */
            const char *src[2] = {pairs[p][0], pairs[p][1]};
            UChar *dst[2] = {a, b};
            for (int k = 0; k < 2; k++) {
                const unsigned char *s = (const unsigned char *)src[k];
                int32_t j = 0;
                while (*s) {
                    if (*s < 0x80) dst[k][j++] = *s++;
                    else { dst[k][j++] = (UChar)(((s[0] & 0x1f) << 6) | (s[1] & 0x3f)); s += 2; }
                }
                dst[k][j] = 0;
            }
            printf("ucol_strcoll.%s.%u\t%d\n", locs[i], p, ucol_strcoll(c, a, -1, b, -1));
        }
        ucol_close(c);
    }
}

static void dates(void) {
    static const char *locs[] = {"en_US", "de_DE", "ja_JP", "ar_EG"};
    UChar tz[32], buf[256], pat[64];
    const UDate when = 1767225600000.0 + 13.5 * 3600000.0; /* 2026-01-01 13:30 UTC */
    u_uastrcpy(tz, "America/Los_Angeles");
    for (unsigned i = 0; i < sizeof locs / sizeof *locs; i++) {
        UErrorCode e = 0;
        UDateFormat *f = udat_open(UDAT_MEDIUM, UDAT_FULL, locs[i], tz, -1, NULL, 0, &e);
        err("udat_open", e);
        if (!f) continue;
        int32_t n = udat_format(f, when, buf, 256, NULL, &e);
        err("udat_format", e);
        char k[64];
        snprintf(k, sizeof k, "udat_format.%s", locs[i]);
        ustr(k, buf, n);
        udat_close(f);
    }
    UErrorCode e = 0;
    u_uastrcpy(pat, "yyyy-MM-dd'T'HH:mm:ssXXX");
    u_uastrcpy(tz, "UTC");
    UDateFormat *f = udat_open(UDAT_PATTERN, UDAT_PATTERN, "en_US_POSIX", tz, -1, pat, -1, &e);
    err("udat_open_pattern", e);
    if (!f) return;
    int32_t n = udat_format(f, when, buf, 256, NULL, &e);
    char a[128];
    buf[n] = 0;
    u_austrcpy(a, buf);
    printf("udat_iso\t%s\n", a);
    int32_t pos = 0;
    UDate back = udat_parse(f, buf, n, &pos, &e);
    printf("udat_parse_roundtrip\t%d\n", back == when);
    err("udat_iso", e);
    udat_close(f);

    e = 0;
    u_uastrcpy(tz, "Europe/Berlin");
    UCalendar *c = ucal_open(tz, -1, "de_DE", UCAL_GREGORIAN, &e);
    ucal_setMillis(c, 1782864000000.0, &e); /* 2026-07-01 00:00 UTC */
    printf("ucal_fields\t%d-%02d-%02d %02d zone=%d dst=%d\n", ucal_get(c, UCAL_YEAR, &e),
           ucal_get(c, UCAL_MONTH, &e) + 1, ucal_get(c, UCAL_DAY_OF_MONTH, &e),
           ucal_get(c, UCAL_HOUR_OF_DAY, &e), ucal_get(c, UCAL_ZONE_OFFSET, &e),
           ucal_get(c, UCAL_DST_OFFSET, &e));
    err("ucal", e);
    ucal_close(c);
    e = 0;
    printf("ucal_tzdata\t%s\n", ucal_getTZDataVersion(&e));
    err("ucal_tzdata", e);
}

int main(void) {
    UVersionInfo v;
    UErrorCode e = 0;
    u_getVersion(v);
    ver("icu_version", v);
    u_getUnicodeVersion(v);
    ver("unicode_version", v);
    u_getDataVersion(v, &e);
    err("data_version", e);
    if (!U_FAILURE(e)) ver("data_version", v);
    regex();
    collate();
    dates();
    printf("failures\t%d\n", failures);
    return failures != 0;
}
