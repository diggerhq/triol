/* Internal helpers shared by the N06 core. Tirol-original, Apache-2.0. */
#ifndef TK_INTERNAL_H
#define TK_INTERNAL_H
#include "tk_kvc.h"

/* growable UTF-8 buffer */
typedef struct tk_buf { char *p; tk_size n, cap; } tk_buf;
void tk_buf_putn(tk_buf *b, const char *s, tk_size n);
void tk_buf_puts(tk_buf *b, const char *s);
void tk_buf_putc(tk_buf *b, char c);
char *tk_buf_take(tk_buf *b); /* NUL-terminated, owned by the caller */

/* growable id array */
typedef struct tk_vec { id *p; tk_size n, cap; } tk_vec;
void tk_vec_push(tk_vec *v, id x);

void *tk_xalloc(tk_size n);   /* zeroed; aborts via tk_raise when out of memory */
void *tk_grow(void *p, tk_size old_bytes, tk_size new_bytes);
int tk_streq(const char *a, const char *b);
int tk_strneq(const char *a, const char *b, tk_size n);
char *tk_concat3(const char *a, const char *b, const char *c);

/* KVC <-> KVO */
int tk_kvo_auto_notifies(id obj, const char *key);  /* +automaticallyNotifiesObserversForKey: */
int tk_kvo_is_observed(id obj);
#endif
