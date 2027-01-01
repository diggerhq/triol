/* Tirol R01 (original): minimal shim for building objc4 on Tirol. */
/* Tirol has no dyld shared cache, so libobjc never enables preoptimization;
   only the header-table layout (which objc-sel-table.s fills) is described. */
#ifndef _TIROL_OBJC_SHARED_CACHE_H
#define _TIROL_OBJC_SHARED_CACHE_H
#include <stdint.h>
namespace objc_opt {
enum { VERSION = 16 };
enum : uint32_t { IsProduction = 1u << 0, NoMissingWeakSuperclasses = 1u << 1, LargeSharedCache = 1u << 2 };
struct objc_opt_t {
    uint32_t version;
    uint32_t flags;
    int32_t selopt_offset, headeropt_ro_offset, unused_clsopt_offset, unused_protocolopt_offset;
    int32_t headeropt_rw_offset, unused_protocolopt2_offset, largeSharedCachesClassOffset, largeSharedCachesProtocolOffset;
};
}
#endif
