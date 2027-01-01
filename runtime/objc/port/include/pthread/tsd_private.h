/* Tirol R01 port shim (original): direct TSD slot access on arm64.
   Layout per docs/decisions.md (L06 TSD row): TPIDRRO_EL0 holds the TSD base
   (low 3 bits masked off, as on Darwin arm64); slot 0 pthread_t, slot 1 errno
   pointer, slot 2 MIG reply port. libobjc's reserved framework slots are 40-49
   (Darwin __PTK_FRAMEWORK_OBJC_KEY0..9, public slot numbers). */
#ifndef _TIROL_PTHREAD_TSD_PRIVATE_H
#define _TIROL_PTHREAD_TSD_PRIVATE_H
#include <stdint.h>
#define _PTHREAD_TSD_SLOT_PTHREAD_SELF 0
#define _PTHREAD_TSD_SLOT_ERRNO 1
#define _PTHREAD_TSD_SLOT_MIG_REPLY 2
#define _PTHREAD_TSD_SLOT_MACH_THREAD_SELF 3
#define __PTK_FRAMEWORK_OBJC_KEY0 40
#define __PTK_FRAMEWORK_OBJC_KEY1 41
#define __PTK_FRAMEWORK_OBJC_KEY2 42
#define __PTK_FRAMEWORK_OBJC_KEY3 43
#define __PTK_FRAMEWORK_OBJC_KEY4 44
#define __PTK_FRAMEWORK_OBJC_KEY5 45
#define __PTK_FRAMEWORK_OBJC_KEY6 46
#define __PTK_FRAMEWORK_OBJC_KEY7 47
#define __PTK_FRAMEWORK_OBJC_KEY8 48
#define __PTK_FRAMEWORK_OBJC_KEY9 49
#define __PTK_LIBDISPATCH_KEY0 20
static inline void **_tirol_tsd_base(void) {
    uintptr_t v;
    __asm__ __volatile__("mrs %0, TPIDRRO_EL0" : "=r"(v));
    return (void **)(v & ~(uintptr_t)7);
}
__attribute__((always_inline)) static inline int _pthread_has_direct_tsd(void) { return 1; }
__attribute__((always_inline)) static inline void *_pthread_getspecific_direct(unsigned long slot) {
    return _tirol_tsd_base()[slot];
}
__attribute__((always_inline)) static inline int _pthread_setspecific_direct(unsigned long slot, const void *val) {
    _tirol_tsd_base()[slot] = (void *)(uintptr_t)val;
    return 0;
}
#define pthread_key_init_np pthread_key_init_np
#endif
