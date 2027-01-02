/* Internal layout shared by the tcoding sources. Not a public interface. */
#ifndef TC_INTERNAL_H
#define TC_INTERNAL_H

#include "../include/tcoding.h"

/* Nesting limit for every reader and the validators. */
#define TC_MAX_DEPTH 512

struct tc_value {
    tc_type type;
    unsigned refs;
    union {
        int b;
        struct { int64_t hi; uint64_t lo; int is128; } i;
        struct { double d; int is32; } r;
        double date;
        struct { uint8_t *p; size_t n; } data;
        struct { uint16_t *u; size_t n; } str;
        struct { tc_value **items; size_t n, cap; } arr;
        struct { tc_value **keys, **vals; size_t n, cap; } dict;
        uint64_t uid;
    } u;
};

void tc_seterr(tc_error *err, int code, const char *fmt, ...)
#if defined(__GNUC__)
    __attribute__((format(printf, 3, 4)))
#endif
    ;
int tc_buf_put(tc_buf *b, const void *p, size_t n);
int tc_buf_putc(tc_buf *b, uint8_t c);
int tc_buf_puts(tc_buf *b, const char *s);
int tc_buf_printf(tc_buf *b, const char *fmt, ...);

size_t tc_utf8_decode(const uint8_t *s, size_t n, uint32_t *cp);
size_t tc_utf8_encode(uint32_t cp, uint8_t *o);
int tc_number_equal(const tc_value *a, const tc_value *b);
double tc_int_as_double(const tc_value *v);
int tc_string_compare(const tc_value *a, const tc_value *b);
int tc_plist_is_valid_depth(const tc_value *v, int depth);

/* Proleptic Gregorian conversion for CFAbsoluteTime (UTC). */
void tc_abs_to_gregorian(double t, int64_t *y, int *mo, int *d, int *h, int *mi, int *s);
int tc_gregorian_to_abs(int64_t y, int mo, int d, int h, int mi, int s, double *out);

/* Decimal spelling of a TC_INT (out holds >= 42 bytes), CF XML real spelling. */
void tc_format_int(const tc_value *v, char *out);
void tc_format_real_cf(double d, char *out, size_t n);

#endif
