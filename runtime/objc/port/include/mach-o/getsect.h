/* Tirol R01 (original) */
#ifndef _TIROL_MACHO_GETSECT_H
#define _TIROL_MACHO_GETSECT_H
#include <mach-o/loader.h>
#include <_tirol_cdefs.h>
__BEGIN_DECLS
uint8_t *getsectiondata(const struct mach_header_64 *, const char *, const char *, unsigned long *);
uint8_t *getsegmentdata(const struct mach_header_64 *, const char *, unsigned long *);
__END_DECLS
#endif
