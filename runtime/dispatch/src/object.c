/* R02: dispatch objects (retain/release, context, finalizer, suspend/resume).
 * Apache-2.0, original code. */
#include "internal.h"

void *r02_alloc(unsigned long n) {
  void *p = calloc(1, n);
  if (!p) r02_crash(C_NO_MEMORY);
  return p;
}

EXPORT void dispatch_retain(dispatch_object_t obj) {
  struct dispatch_object_s *o = obj._do;
  if (o->kind & OBJ_STATIC) return;
  if (ADD(&o->ref, 1) <= 1) r02_crash(C_OVER_RELEASE); /* resurrection */
}

EXPORT void dispatch_release(dispatch_object_t obj) {
  struct dispatch_object_s *o = obj._do;
  if (o->kind & OBJ_STATIC) return;
  i32 r = SUB(&o->ref, 1);
  if (r > 0) return;
  if (r < 0) r02_crash(C_OVER_RELEASE);
  /* Last reference: the finalizer runs asynchronously on the target queue (the
   * default root queue for groups and semaphores), only when a context is set. */
  dispatch_function_t fin = o->finalizer;
  void *ctxt = o->ctxt;
  struct dispatch_queue_s *tq = &r02_roots[3];
  switch (o->kind) {
  case K_QUEUE: {
    struct dispatch_queue_s *q = (struct dispatch_queue_s *)o;
    tq = &r02_roots[q->root];
    r02_queue_dispose(q);
    break;
  }
  case K_TIMER: dispatch_release(obj._ds->target); break;
  case K_GROUP: r02_group_dispose((struct dispatch_group_s *)o); break;
  case K_SEMA: r02_sema_dispose((struct dispatch_semaphore_s *)o); break;
  }
  free(o);
  if (fin && ctxt) dispatch_async_f(tq, ctxt, fin);
}

EXPORT void *dispatch_get_context(dispatch_object_t obj) { return obj._do->ctxt; }

EXPORT void dispatch_set_context(dispatch_object_t obj, void *ctxt) {
  if (obj._do->kind & OBJ_STATIC) return;
  obj._do->ctxt = ctxt;
}

EXPORT void dispatch_set_finalizer_f(dispatch_object_t obj, dispatch_function_t fin) {
  if (obj._do->kind & OBJ_STATIC) return;
  obj._do->finalizer = fin;
}

EXPORT void dispatch_suspend(dispatch_object_t obj) {
  struct dispatch_object_s *o = obj._do;
  if (o->kind == K_TIMER) r02_unsupported(U_SOURCE);
  if ((o->kind & ~OBJ_STATIC) != K_QUEUE || (o->kind & OBJ_STATIC)) return;
  struct dispatch_queue_s *q = obj._dq;
  r02_lock(&q->lock);
  q->suspend++;
  r02_unlock(&q->lock);
}

EXPORT void dispatch_resume(dispatch_object_t obj) {
  struct dispatch_object_s *o = obj._do;
  if (o->kind == K_TIMER) {
    if (LOAD(&obj._ds->active)) r02_crash(C_OVER_RESUME);
    r02_timer_activate(obj._ds);
    return;
  }
  if ((o->kind & ~OBJ_STATIC) != K_QUEUE || (o->kind & OBJ_STATIC)) return;
  struct dispatch_queue_s *q = obj._dq;
  r02_lock(&q->lock);
  if (q->suspend == 0) r02_crash(C_OVER_RESUME);
  q->suspend--;
  r02_unlock(&q->lock);
  /* Pushing nothing re-runs the scheduling step. */
  r02_queue_push(q, 0);
}

EXPORT void dispatch_activate(dispatch_object_t obj) {
  if (obj._do->kind == K_TIMER) r02_timer_activate(obj._ds);
}
