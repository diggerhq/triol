#include "stub_core.h"
#include "trl.h"
#include <stdatomic.h>
static void *sc_retain(void *p) { __atomic_add_fetch(&((sc_obj *)p)->refs, 1, __ATOMIC_SEQ_CST); return p; }
static void sc_release(void *p) {
    sc_obj *o = p;
    if (__atomic_sub_fetch(&o->refs, 1, __ATOMIC_SEQ_CST) == 0) __atomic_add_fetch(&o->deallocs, 1, __ATOMIC_SEQ_CST);
}
int sc_refs(const sc_obj *o) { return __atomic_load_n(&o->refs, __ATOMIC_SEQ_CST); }
void sc_install(void) { trl_object_hooks h = {sc_retain, sc_release}; trl_set_object_hooks(&h); }
