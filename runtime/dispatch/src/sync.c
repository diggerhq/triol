/* R02: groups, semaphores and once. Apache-2.0, original code.
 * All sleeping is ulock_wait on a word that changes when the sleeper may go on. */
#include "internal.h"

/* ---- time: no clock until the kernel serves one (README "Unsupported") ---- */

EXPORT dispatch_time_t dispatch_time(dispatch_time_t when, int64_t delta) {
  if (when == DISPATCH_TIME_FOREVER) return DISPATCH_TIME_FOREVER;
  if (when == DISPATCH_TIME_NOW && delta == 0) return DISPATCH_TIME_NOW;
  r02_unsupported(U_DISPATCH_TIME);
}

/* ---- semaphores ---- */

EXPORT dispatch_semaphore_t dispatch_semaphore_create(intptr_t value) {
  if (value < 0) return 0;
  struct dispatch_semaphore_s *s = r02_alloc(sizeof *s);
  s->o.kind = K_SEMA;
  s->o.ref = 1;
  s->value = value;
  s->orig = value;
  return s;
}

void r02_sema_dispose(struct dispatch_semaphore_s *s) {
  if (LOAD(&s->value) < s->orig) r02_crash(C_SEMA_IN_USE);
}

EXPORT intptr_t dispatch_semaphore_signal(dispatch_semaphore_t s) {
  if (ADD(&s->value, 1) > 0) return 0;
  /* A waiter is counted in value: hand it one wakeup. */
  ADD(&s->signals, 1);
  r02_ulock_wake(UL_COMPARE_AND_WAIT, &s->signals, 0);
  return 1;
}

static int take_signal(struct dispatch_semaphore_s *s) {
  u32 n = LOAD(&s->signals);
  while (n > 0)
    if (CAS(&s->signals, &n, n - 1)) return 1;
  return 0;
}

EXPORT intptr_t dispatch_semaphore_wait(dispatch_semaphore_t s, dispatch_time_t timeout) {
  if (SUB(&s->value, 1) >= 0) return 0;
  if (timeout == DISPATCH_TIME_NOW) {
    for (;;) {
      if (take_signal(s)) return 0;
      i64 v = LOAD(&s->value);
      if (v < 0 && CAS(&s->value, &v, v + 1)) return DISPATCH_TIMEOUT_RESULT;
    }
  }
  if (timeout != DISPATCH_TIME_FOREVER) r02_unsupported(U_TIMED_WAIT);
  for (;;) {
    if (take_signal(s)) return 0;
    int r = r02_ulock_wait(UL_COMPARE_AND_WAIT, &s->signals, 0);
    if (r < 0 && r != -EINTR && r != -EFAULT) r02_unsupported(U_KERNEL);
  }
}

/* ---- groups ---- */

EXPORT dispatch_group_t dispatch_group_create(void) {
  struct dispatch_group_s *g = r02_alloc(sizeof *g);
  g->o.kind = K_GROUP;
  g->o.ref = 1;
  return g;
}

void r02_group_dispose(struct dispatch_group_s *g) { (void)g; }

EXPORT void dispatch_group_enter(dispatch_group_t g) {
  /* The group keeps itself alive while entered (as on Darwin). */
  if (ADD(&g->count, 1) == 1) dispatch_retain(g);
}

EXPORT void dispatch_group_leave(dispatch_group_t g) {
  i64 n = SUB(&g->count, 1);
  if (n > 0) return;
  if (n < 0) r02_crash(C_GROUP_LEAVE);
  r02_lock(&g->lock);
  struct dc *list = g->notify_head;
  g->notify_head = g->notify_tail = 0;
  ADD(&g->gen, 1);
  r02_unlock(&g->lock);
  r02_ulock_wake(UL_COMPARE_AND_WAIT, &g->gen, 1);
  while (list) {
    struct dc *next = list->next;
    list->next = 0;
    struct dispatch_queue_s *q = list->q;
    list->q = 0;
    r02_queue_push(q, list);
    dispatch_release(q);
    list = next;
  }
  dispatch_release(g);
}

EXPORT intptr_t dispatch_group_wait(dispatch_group_t g, dispatch_time_t timeout) {
  for (;;) {
    u32 gen = LOAD(&g->gen);
    if (LOAD(&g->count) == 0) return 0;
    if (timeout == DISPATCH_TIME_NOW) return DISPATCH_TIMEOUT_RESULT;
    if (timeout != DISPATCH_TIME_FOREVER) r02_unsupported(U_TIMED_WAIT);
    int r = r02_ulock_wait(UL_COMPARE_AND_WAIT, &g->gen, gen);
    if (r < 0 && r != -EINTR && r != -EFAULT) r02_unsupported(U_KERNEL);
  }
}

EXPORT void dispatch_group_notify_f(dispatch_group_t g, dispatch_queue_t q, void *ctxt,
                                    dispatch_function_t fn) {
  struct dc *dc = r02_dc(fn, ctxt, 0);
  r02_lock(&g->lock);
  if (LOAD(&g->count) != 0) {
    dispatch_retain(q);
    dc->q = q;
    if (g->notify_tail) g->notify_tail->next = dc;
    else g->notify_head = dc;
    g->notify_tail = dc;
    r02_unlock(&g->lock);
    return;
  }
  r02_unlock(&g->lock);
  r02_queue_push(q, dc);
}

EXPORT void dispatch_group_async_f(dispatch_group_t g, dispatch_queue_t q, void *ctxt,
                                   dispatch_function_t fn) {
  dispatch_group_enter(g);
  struct dc *dc = r02_dc(fn, ctxt, DC_GROUP);
  dc->group = g;
  r02_queue_push(q, dc);
}

/* ---- once: 0 = never run, 1 = running, 2 = running with waiters, ~0 = done ---- */

EXPORT void dispatch_once_f(dispatch_once_t *pred, void *ctxt, dispatch_function_t fn) {
  long v = LOAD(pred);
  if (v == ~0l) return;
  long z = 0;
  if (CAS(pred, &z, 1)) {
    fn(ctxt);
    if (XCHG(pred, ~0l) == 2) r02_ulock_wake(UL_COMPARE_AND_WAIT64, pred, 1);
    return;
  }
  for (;;) {
    v = LOAD(pred);
    if (v == ~0l) return;
    if (v == 1 && !CAS(pred, &v, 2)) continue;
    int r = r02_ulock_wait(UL_COMPARE_AND_WAIT64, pred, 2);
    if (r < 0 && r != -EINTR && r != -EFAULT) r02_unsupported(U_KERNEL);
  }
}
