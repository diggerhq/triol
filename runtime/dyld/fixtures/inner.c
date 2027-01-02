/* L02 fixtures: Inner.framework, re-exported by Umbrella. Original code, Apache-2.0.
 * -DDROP_INNER_VALUE / -DDROP_INNER_NAME build negative variants lacking that symbol
 * (_inner_name is only called by the app, through a lazy stub in the classic build). */
#include "t.h"
#ifndef DROP_INNER_VALUE
int inner_value(void) { return 42; }
#endif
#ifndef DROP_INNER_NAME
const char *inner_name(void) { return "inner"; }
#endif
__attribute__((weak)) int coalesced = 2; /* the app defines it too; the app's copy wins */
int *inner_coalesced_addr(void) { return &coalesced; }
/* Weak here and in the app, strong in Umbrella (loaded between them): the first non-weak
 * definition in load order wins over the app's earlier weak one. */
__attribute__((weak)) int wk_later = 2;
int *inner_wk_later_addr(void) { return &wk_later; }
__attribute__((constructor)) static void inner_init(void) { t_line("init", "Inner"); }
/* An Objective-C image-info section: makes this an image _dyld_objc_notify_register sees. */
__attribute__((used, section("__DATA,__objc_imageinfo"))) static const unsigned int objc_info[2] = {0, 64};
