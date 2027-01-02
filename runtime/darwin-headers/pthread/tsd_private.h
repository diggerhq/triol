#pragma once
#include <pthread.h>
/* L04 TSD convention. A bare launch may have no table yet. */
static inline void **__tirol_tsd(void) {
    unsigned long address;
    __asm__ volatile("mrs %0, TPIDRRO_EL0" : "=r"(address));
    return (void **)(address & ~7UL);
}
static inline int _pthread_has_direct_tsd(void) { return __tirol_tsd() != 0; }
static inline void *_pthread_getspecific_direct(pthread_key_t key) {
    return __tirol_tsd()[key];
}
static inline void _pthread_setspecific_direct(pthread_key_t key, void *value) {
    __tirol_tsd()[key] = value;
}
