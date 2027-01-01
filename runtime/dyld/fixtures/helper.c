/* L02 fixtures: libhelper.dylib, loaded through @loader_path. Apache-2.0.
 * The copy next to ObjcPlugin also needs @rpath/libhelper2.dylib (see objcplugin.c). */
#include "t.h"
#ifdef WITH_HELPER2
int helper2_zero(void);
int helper_twice(int x) { return 2 * x + helper2_zero(); }
#else
int helper_twice(int x) { return 2 * x; }
#endif
__attribute__((constructor)) static void helper_init(void) { t_line("init", "libhelper"); }
