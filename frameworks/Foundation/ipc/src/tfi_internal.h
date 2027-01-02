/* Tirol N08 internals. Original code, Apache-2.0. */
#ifndef TIROL_TFI_INTERNAL_H
#define TIROL_TFI_INTERNAL_H

#include "tfi.h"

#include <pthread.h>

/* Set the thread's last status and reason; returns s. */
tfi_status tfi_fail(tfi_status s, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
tfi_status tfi_fail_error(const char *domain, long code, const char *reason);

const tfi_spawn_ops *tfi_spawn(void);
const tfi_xpc_ops *tfi_xpc(void);
void tfi_perform_main(void (*fn)(void *), void *ctx);

void *tfi_xmalloc(size_t n);
void *tfi_xcalloc(size_t n, size_t size);
char *tfi_xstrdup(const char *s);

/* Growable buffer append on a tfi_data; false on overflow of TFI_MAX_MESSAGE. */
bool tfi_buf_put(tfi_data *b, const void *p, size_t n);
bool tfi_buf_u8(tfi_data *b, uint8_t v);
bool tfi_buf_u32(tfi_data *b, uint32_t v);
bool tfi_buf_u64(tfi_data *b, uint64_t v);
bool tfi_buf_str(tfi_data *b, const char *s);

/* Bounded reader. */
typedef struct tfi_rd {
    const uint8_t *p;
    size_t len, off;
} tfi_rd;
bool tfi_rd_u8(tfi_rd *r, uint8_t *v);
bool tfi_rd_u32(tfi_rd *r, uint32_t *v);
bool tfi_rd_u64(tfi_rd *r, uint64_t *v);
/* A u32-length string; NUL-free, copied. */
bool tfi_rd_str(tfi_rd *r, char **out);

/* Messages shared by NSXPCConnection and distnoted.
 *   "TFX0" u8 kind u64 seq [kind INVOKE: str selector u8 wants_reply] u32 argc values...
 */
enum { TFI_MSG_INVOKE = 1, TFI_MSG_REPLY = 2 };
typedef struct tfi_msg {
    uint8_t kind;
    uint64_t seq;
    char *sel;          /* INVOKE only */
    bool wants_reply;   /* INVOKE only */
    size_t argc;
    tfi_val **args;
} tfi_msg;
bool tfi_msg_encode(const tfi_msg *m, tfi_data *out);
/* NULL-safe free of the fields (not m itself). */
void tfi_msg_clear(tfi_msg *m);
/* false on malformed input; m is cleared on failure. */
bool tfi_msg_decode(const uint8_t *b, size_t n, tfi_msg *m);

void tfi_xpc_note_drop(const char *why);

#endif
