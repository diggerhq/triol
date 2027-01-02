/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_DISPATCH_H
#define _TIROL_DISPATCH_H
#include <_tirol/types.h>
#include <stddef.h>
#include <stdbool.h>
__TIROL_BEGIN
typedef long dispatch_once_t;
typedef void (*dispatch_function_t)(void *);
void dispatch_once_f(dispatch_once_t *, void *, dispatch_function_t);
typedef struct dispatch_queue_s *dispatch_queue_t;
typedef struct dispatch_queue_global_s *dispatch_queue_global_t;
dispatch_queue_global_t dispatch_get_global_queue(long, unsigned long);
void dispatch_apply_f(size_t, dispatch_queue_t, void *, void (*)(void *, size_t));
#define DISPATCH_APPLY_AUTO ((dispatch_queue_t)0)
#define DISPATCH_QUEUE_PRIORITY_DEFAULT 0
__TIROL_END
#endif
