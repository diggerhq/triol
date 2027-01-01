/* Tirol R01 port (original code, Apache-2.0): Apple-private services libobjc
   calls that Tirol does not have, answered the way objc4 behaves when the
   service is absent. Hidden: resolved inside libobjc, never exported.

   - CrashReporterClient: Tirol writes no crash reports; the message is kept so
     CRGetCrashLogMessage returns what was set (objc-errors.mm reads it back).
   - sandbox_check: Tirol has no sandbox, so every operation is allowed (0);
     objc4 then writes its console messages to stderr (objc-errors.mm).
   - _simple_asl_log: unreachable once sandbox_check allows; traps if reached.
   - dispatch_queue_get_label: Tirol has no libdispatch; only the
     OBJC_DEBUG_ALT_HANDLERS debug path asks, and gets "". */
#include <sys/types.h>
#include "tirol_objc_port.h"

#define HIDDEN __attribute__((visibility("hidden")))

static const char *crash_msg, *crash_msg2;
HIDDEN void CRSetCrashLogMessage(const char *m) { crash_msg = m; }
HIDDEN void CRSetCrashLogMessage2(const char *m) { crash_msg2 = m; }
HIDDEN const char *CRGetCrashLogMessage(void) { return crash_msg; }

HIDDEN int sandbox_check(pid_t pid, const char *op, int type, ...) {
    (void)pid; (void)op; (void)type;
    return 0;
}

HIDDEN void _simple_asl_log(int level, const char *facility, const char *msg) {
    (void)level; (void)facility; (void)msg;
    tirol_objc_unsupported("objc_asl_log");
}

HIDDEN const char *dispatch_queue_get_label(void *q) { (void)q; return ""; }
