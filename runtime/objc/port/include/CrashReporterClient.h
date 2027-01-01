/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_CRASHREPORTERCLIENT_H
#define _TIROL_CRASHREPORTERCLIENT_H
#include <_tirol_cdefs.h>
__BEGIN_DECLS
void CRSetCrashLogMessage(const char *);
void CRSetCrashLogMessage2(const char *);
const char *CRGetCrashLogMessage(void);
__END_DECLS
#endif
