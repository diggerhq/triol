/* Tirol R01 (original): linker-defined header symbols. */
#ifndef _TIROL_MACHO_LDSYMS_H
#define _TIROL_MACHO_LDSYMS_H
#include <mach-o/loader.h>
#define _MH_DYLIB_SYM "__mh_dylib_header"
#ifdef __cplusplus
extern "C" {
#endif
extern const struct mach_header_64 _mh_dylib_header;
extern const struct mach_header_64 _mh_execute_header;
extern const struct mach_header_64 _mh_bundle_header;
#ifdef __cplusplus
}
#endif
#endif
