/* TEST STUB for R02 (runtime/dispatch): just the main queue, FIFO. Not product code. */
#ifndef N03_STUB_DISPATCH_H
#define N03_STUB_DISPATCH_H
#include <stddef.h>
void sd_install(void);                                   /* wires the hooks into trl */
void sd_main_async(void (*fn)(void *), void *ctx);       /* dispatch_async_f(main) */
size_t sd_main_drain(void);                              /* _dispatch_main_queue_callback_4CF */
#endif
