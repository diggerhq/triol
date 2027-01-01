/* L02 fixtures: Plugin.bundle, flat namespace (no MH_TWOLEVEL): host_cb and t_* are found
 * at run time in whatever is loaded. Original code, Apache-2.0. */
#include "t.h"
int host_cb(int);
int helper_twice(int);
int plugin_entry(int x) { return helper_twice(host_cb(x)) + 1; }
__attribute__((constructor)) static void plugin_init(void) { t_line("init", "Plugin"); }
