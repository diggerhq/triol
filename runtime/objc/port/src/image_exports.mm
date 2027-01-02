/* R01 (original, Apache-2.0). Export only the two image registration
   functions missing OBJC_VISIBLE, preserving objc4's types and linkage. */
#include "objc-private.h"

extern __typeof__(_objc_map_images) _objc_map_images OBJC_VISIBLE;
extern __typeof__(_objc_load_image) _objc_load_image OBJC_VISIBLE;

#include "objc-runtime-new.mm"
