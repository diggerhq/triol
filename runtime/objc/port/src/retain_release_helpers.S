/* R01 (original, Apache-2.0). Builds objc4's retain-release-helpers-arm64.s
   with the isa mask Tirol needs.

   isa.h picks ISA_MASK_NOSIG 0x00007ffffffffff8 for TARGET_OS_OSX. That value
   fits macOS arm64e, where class pointers carry a signature. On plain arm64
   the packed isa keeps the class in bits 3..35 and the magic value in 36..41
   (ISA_MASK 0x0000000ffffffff8), so the wider mask turned every nonpointer isa
   into a wild class pointer and objc_retain/objc_release faulted.
   isa.h has an include guard, so the override below survives the helper's own
   #include "isa.h". tests/rr checks the fast paths. */
#include "isa.h"
#undef ISA_MASK_NOSIG
#define ISA_MASK_NOSIG ISA_MASK
#include "retain-release-helpers-arm64.s"
