/* L02 fixtures: Broken.bundle, linked (strongly) against /usr/lib/libgone.dylib, which is
 * not installed: dlopen must fail with a dlerror, map nothing and run no initialiser. */
#include "t.h"
int gone_fn(void);
int broken_entry(void) { return gone_fn(); }
__attribute__((constructor)) static void broken_init(void) { t_line("init", "Broken"); }
