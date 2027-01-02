/* TEST STUBS for N08's missing prerequisites. Not product code. Apache-2.0. */
#ifndef TIROL_TFI_STUB_H
#define TIROL_TFI_STUB_H
#include "tfi.h"

const tfi_xpc_ops *stub_xpc_ops(void);      /* L14 stand-in: in-process channels */
int stub_xpc_refused(void);                 /* connects to undeclared services */
const tfi_spawn_ops *stub_spawn_ops(void);  /* K11 stand-in: host posix_spawn */
const tfi_main_ops *stub_main_ops(void);    /* N03 stand-in: a main-thread queue */
/* Run queued main-thread work until `until` returns true or `seconds` pass. Returns
 * the number of items run. Call on the main thread only. */
int stub_main_run(double seconds, bool (*until)(void *), void *arg);
#endif
