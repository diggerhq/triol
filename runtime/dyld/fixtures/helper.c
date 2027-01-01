/* L02 fixtures: libhelper.dylib, loaded by the plugin through @loader_path. Apache-2.0. */
#include "t.h"
int helper_twice(int x) { return 2 * x; }
__attribute__((constructor)) static void helper_init(void) { t_line("init", "libhelper"); }
