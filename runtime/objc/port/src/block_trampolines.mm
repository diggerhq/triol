/* R01 (original, Apache-2.0). Builds objc4's objc-block-trampolines.mm
   against the trampolines linked into libobjc itself.

   Upstream dlopens /usr/lib/libobjc-trampolines.dylib, looks the trampoline
   symbols up with dlsym and remaps that image's whole __TEXT segment. Tirol
   links objc-blocktramps-arm64.s into libobjc instead, so the four calls that
   reach the separate dylib go to trampolines.c, which answers from the
   linked-in symbols with a two-page "segment": the page before
   _objc_blockTrampolineImpl (it stands in for the Mach-O header page that
   upstream's layout assumes) and the trampoline page. */
#include <dlfcn.h>
#include <mach-o/dyld_priv.h>
#include <mach-o/getsect.h>
#include "tirol_trampolines.h"
#define dlopen tirol_tramp_dlopen
#define dlsym tirol_tramp_dlsym
#define dyld_image_header_containing_address tirol_tramp_image
#define getsegmentdata tirol_tramp_segment
#include "objc-block-trampolines.mm"
