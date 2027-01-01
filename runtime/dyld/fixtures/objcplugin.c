/* L02 fixtures: ObjcPlugin.bundle. It carries an Objective-C image-info section, so, as
 * on macOS, dlclose leaves it loaded. Original code, Apache-2.0. */
#include "t.h"
int objc_plugin_entry(void) { return 7; }
__attribute__((constructor)) static void objc_plugin_init(void) { t_line("init", "ObjcPlugin"); }
__attribute__((used, section("__DATA,__objc_imageinfo"))) static const unsigned int objc_info[2] = {0, 64};
