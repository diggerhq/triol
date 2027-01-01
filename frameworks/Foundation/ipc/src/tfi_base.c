/* Tirol N08: status, hooks, allocation, unsupported entry points. Apache-2.0. */
#include "tfi_internal.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static _Thread_local tfi_status last_status;
static _Thread_local char last_reason[256];
static _Thread_local tfi_error last_error;

tfi_status tfi_fail(tfi_status s, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(last_reason, sizeof last_reason, fmt, ap);
    va_end(ap);
    last_status = s;
    return s;
}

tfi_status tfi_fail_error(const char *domain, long code, const char *reason) {
    last_error.domain = domain;
    last_error.code = code;
    return tfi_fail(TFI_ERROR, "%s", reason);
}

const char *tfi_last_reason(void) { return last_reason; }
tfi_error tfi_last_error(void) { return last_error; }

const char *tfi_exception_name(tfi_status s) {
    switch (s) {
    case TFI_EXC_INVALID_ARGUMENT: return "NSInvalidArgumentException";
    case TFI_EXC_FILE_HANDLE_OP: return "NSFileHandleOperationException";
    case TFI_EXC_INCONSISTENT_ARCHIVE: return "NSInvalidUnarchiveOperationException";
    default: return NULL;
    }
}

_Noreturn void tfi_unsupported(const char *what) {
    fprintf(stderr, "T0 UNSUPPORTED 0 ipc_%s\n", what);
    fflush(stderr);
    abort();
}

void tfi_task_set_qos(tfi_task *t, int qos) { (void)t; (void)qos; tfi_unsupported("task_qos"); }
void tfi_task_set_pty(tfi_task *t) { (void)t; tfi_unsupported("task_pty"); }
void tfi_fh_read_in_background(tfi_fh *h) { (void)h; tfi_unsupported("fh_background_read"); }
void tfi_conn_set_endpoint(tfi_conn *c, void *e) { (void)c; (void)e; tfi_unsupported("xpc_endpoint"); }
void tfi_conn_set_code_signing_requirement(tfi_conn *c, const char *r) {
    (void)c; (void)r; tfi_unsupported("xpc_code_signing");
}
void tfi_dnc_post_to_sandboxed(tfi_dnc *c) { (void)c; tfi_unsupported("dnc_sandbox"); }

/* ---- hooks ---------------------------------------------------------------- */

static const tfi_spawn_ops *spawn_ops;
static const tfi_xpc_ops *xpc_ops;
static const tfi_main_ops *main_ops;

void tfi_set_spawn_ops(const tfi_spawn_ops *ops) { spawn_ops = ops; }
void tfi_set_xpc_ops(const tfi_xpc_ops *ops) { xpc_ops = ops; }
void tfi_set_main_ops(const tfi_main_ops *ops) { main_ops = ops; }

const tfi_spawn_ops *tfi_spawn(void) {
    if (!spawn_ops) tfi_unsupported("no_spawn");
    return spawn_ops;
}
const tfi_xpc_ops *tfi_xpc(void) {
    if (!xpc_ops) tfi_unsupported("no_xpc");
    return xpc_ops;
}
void tfi_perform_main(void (*fn)(void *), void *ctx) {
    if (!main_ops) tfi_unsupported("no_runloop");
    main_ops->perform_main(fn, ctx);
}

/* ---- allocation ----------------------------------------------------------- */

void *tfi_xmalloc(size_t n) {
    void *p = malloc(n ? n : 1);
    if (!p) tfi_unsupported("out_of_memory");
    return p;
}
void *tfi_xcalloc(size_t n, size_t size) {
    void *p = calloc(n ? n : 1, size ? size : 1);
    if (!p) tfi_unsupported("out_of_memory");
    return p;
}
char *tfi_xstrdup(const char *s) {
    size_t n = strlen(s);
    char *p = tfi_xmalloc(n + 1);
    memcpy(p, s, n + 1);
    return p;
}

void tfi_data_free(tfi_data *d) {
    if (!d) return;
    free(d->bytes);
    d->bytes = NULL;
    d->len = 0;
}

/* ---- buffers -------------------------------------------------------------- */

bool tfi_buf_put(tfi_data *b, const void *p, size_t n) {
    if (n > TFI_MAX_MESSAGE || b->len > TFI_MAX_MESSAGE - n) return false;
    uint8_t *nb = realloc(b->bytes, b->len + n + 1);
    if (!nb) return false;
    if (n) memcpy(nb + b->len, p, n);
    b->bytes = nb;
    b->len += n;
    nb[b->len] = 0;
    return true;
}
bool tfi_buf_u8(tfi_data *b, uint8_t v) { return tfi_buf_put(b, &v, 1); }
bool tfi_buf_u32(tfi_data *b, uint32_t v) {
    uint8_t x[4] = {v, v >> 8, v >> 16, v >> 24};
    return tfi_buf_put(b, x, 4);
}
bool tfi_buf_u64(tfi_data *b, uint64_t v) {
    uint8_t x[8];
    for (int i = 0; i < 8; i++) x[i] = (uint8_t)(v >> (8 * i));
    return tfi_buf_put(b, x, 8);
}
bool tfi_buf_str(tfi_data *b, const char *s) {
    size_t n = strlen(s);
    if (n > UINT32_MAX) return false;
    return tfi_buf_u32(b, (uint32_t)n) && tfi_buf_put(b, s, n);
}

bool tfi_rd_u8(tfi_rd *r, uint8_t *v) {
    if (r->len - r->off < 1) return false;
    *v = r->p[r->off++];
    return true;
}
bool tfi_rd_u32(tfi_rd *r, uint32_t *v) {
    if (r->len - r->off < 4) return false;
    const uint8_t *p = r->p + r->off;
    *v = (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
    r->off += 4;
    return true;
}
bool tfi_rd_u64(tfi_rd *r, uint64_t *v) {
    if (r->len - r->off < 8) return false;
    uint64_t x = 0;
    for (int i = 0; i < 8; i++) x |= (uint64_t)r->p[r->off + i] << (8 * i);
    r->off += 8;
    *v = x;
    return true;
}
bool tfi_rd_str(tfi_rd *r, char **out) {
    uint32_t n;
    if (!tfi_rd_u32(r, &n) || r->len - r->off < n) return false;
    if (memchr(r->p + r->off, 0, n)) return false;
    char *s = tfi_xmalloc((size_t)n + 1);
    memcpy(s, r->p + r->off, n);
    s[n] = 0;
    r->off += n;
    *out = s;
    return true;
}
