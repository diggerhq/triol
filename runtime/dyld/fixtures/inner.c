/* L02 fixtures: Inner.framework, re-exported by Umbrella. Original code, Apache-2.0.
 * -DDROP_INNER_VALUE builds the negative variant that lacks _inner_value. */
#include "t.h"
#ifndef DROP_INNER_VALUE
int inner_value(void) { return 42; }
#endif
const char *inner_name(void) { return "inner"; }
__attribute__((weak)) int coalesced = 2; /* the app defines it too; the app's copy wins */
int *inner_coalesced_addr(void) { return &coalesced; }
__attribute__((constructor)) static void inner_init(void) { t_line("init", "Inner"); }
/* An Objective-C image-info section: makes this an image _dyld_objc_notify_register sees. */
__attribute__((used, section("__DATA,__objc_imageinfo"))) static const unsigned int objc_info[2] = {0, 64};
