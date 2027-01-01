/* Tirol R01 (original): minimal shim for building objc4 on Tirol. */
#ifndef _TIROL_ROSETTA_H
#define _TIROL_ROSETTA_H
#include <stdbool.h>
#include <_tirol_cdefs.h>
__BEGIN_DECLS
/* Weak: Tirol has no Rosetta, so the symbol is absent and the caller's
   address check skips it. */
extern bool rosetta_is_current_process_translated(void) __attribute__((weak_import));
__END_DECLS
#endif
