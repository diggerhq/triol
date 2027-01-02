// Test declarations for R02's dispatch subset.
#pragma once
#include <stdint.h>
typedef struct dispatch_queue_s *dispatch_queue_t;
extern struct dispatch_queue_s _dispatch_main_q;
#define dispatch_get_main_queue() (&_dispatch_main_q)
#define DISPATCH_QUEUE_PRIORITY_DEFAULT 0
dispatch_queue_t dispatch_get_global_queue(intptr_t, uintptr_t);
void dispatch_async_f(dispatch_queue_t, void *, void (*)(void *));
