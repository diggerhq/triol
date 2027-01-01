/* L02 fixtures: ObjcPlugin.bundle. It carries an Objective-C image-info section, so, as
 * on macOS, dlclose leaves it loaded (and its dependencies). Original code, Apache-2.0. */
#include "t.h"
/* libhelper.dylib (a copy next to this bundle) needs @rpath/libhelper2.dylib and has no
 * rpath of its own: only this bundle's @loader_path rpath, one level up the chain, finds it. */
int helper_twice(int);
int objc_plugin_entry(void) { return helper_twice(3) + 1; }
__attribute__((constructor)) static void objc_plugin_init(void) { t_line("init", "ObjcPlugin"); }
__attribute__((used, section("__DATA,__objc_imageinfo"))) static const unsigned int objc_info[2] = {0, 64};
