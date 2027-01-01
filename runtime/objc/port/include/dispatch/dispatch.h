/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_DISPATCH_H
#define _TIROL_DISPATCH_H
#include <_tirol_cdefs.h>
__BEGIN_DECLS
typedef struct dispatch_queue_s *dispatch_queue_t;
typedef void (*dispatch_function_t)(void *);
extern struct dispatch_queue_s _dispatch_main_q;
#define dispatch_get_main_queue() (&_dispatch_main_q)
dispatch_queue_t dispatch_get_current_queue(void);
const char *dispatch_queue_get_label(dispatch_queue_t);
#define DISPATCH_CURRENT_QUEUE_LABEL ((dispatch_queue_t)0)
void dispatch_async_f(dispatch_queue_t, void *, dispatch_function_t);
void dispatch_barrier_async_f(dispatch_queue_t, void *, dispatch_function_t);
__END_DECLS
#endif
