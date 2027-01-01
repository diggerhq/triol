/* R02: queues, the workqueue worker, sync, apply, the main queue, specifics and the
 * block entry points. Apache-2.0, original code. */
#include "internal.h"

/* Root queues in priority order, high to low. Labels are the Darwin ones. */
#define ROOT(i, l)                                                                    \
  {.o = {.kind = K_QUEUE | OBJ_STATIC, .ref = 1}, .qkind = Q_ROOT, .label = l, .root = i}
struct dispatch_queue_s r02_roots[NROOTS] = {
    ROOT(0, "com.apple.root.user-interactive-qos"), ROOT(1, "com.apple.root.user-initiated-qos"),
    ROOT(2, "com.apple.root.default-qos.overcommit"), ROOT(3, "com.apple.root.default-qos"),
    ROOT(4, "com.apple.root.utility-qos"), ROOT(5, "com.apple.root.background-qos"),
};
/* The pthread priority each root asks threads with (QoS class << 8, relative 0 is -1 in
 * the low byte; Darwin _pthread_qos_class_encode shape). K01 records it. */
static const pthread_priority_t root_prio[NROOTS] = {
    0x21u << 8 | 0xff, 0x19u << 8 | 0xff, 0x15u << 8 | 0xff,
    0x15u << 8 | 0xff, 0x11u << 8 | 0xff, 0x09u << 8 | 0xff,
};

EXPORT struct dispatch_queue_s _dispatch_main_q = {
    .o = {.kind = K_QUEUE | OBJ_STATIC, .ref = 1},
    .qkind = Q_MAIN,
    .label = "com.apple.main-thread",
    .root = 3,
};
EXPORT struct dispatch_queue_attr_s _dispatch_queue_attr_concurrent = {1};

/* Thread requests made and not yet started; a root push asks for a thread only
 * while fewer than this many are outstanding. */
#define MAX_PENDING 8
static u32 pending;
static u32 init_once;

static void worker(pthread_priority_t prio);

void r02_init(void) {
  u32 v = LOAD(&init_once);
  if (v == 2) return;
  u32 z = 0;
  if (CAS(&init_once, &z, 1)) {
    if (_pthread_workqueue_init(worker, TSD_DISPATCH_QUEUE * 8, 0) != 0)
      r02_unsupported(U_KERNEL);
    STORE(&init_once, 2);
    r02_ulock_wake(UL_COMPARE_AND_WAIT, &init_once, 1);
    return;
  }
  while (LOAD(&init_once) != 2) r02_ulock_wait(UL_COMPARE_AND_WAIT, &init_once, 1);
}

struct dispatch_queue_s *r02_current(void) { return (struct dispatch_queue_s *)r02_tsd()[TSD_DISPATCH_QUEUE]; }
void r02_set_current(struct dispatch_queue_s *q) { r02_tsd()[TSD_DISPATCH_QUEUE] = (u64)q; }

struct dc *r02_dc(dispatch_function_t fn, void *ctxt, u32 flags) {
  struct dc *dc = r02_alloc(sizeof *dc);
  dc->fn = fn;
  dc->ctxt = ctxt;
  dc->flags = flags;
  return dc;
}

static void append(struct dispatch_queue_s *q, struct dc *dc) {
  dc->next = 0;
  if (q->tail) q->tail->next = dc;
  else q->head = dc;
  q->tail = dc;
}

static void root_push(struct dispatch_queue_s *r, struct dc *dc) {
  r02_init();
  r02_lock(&r->lock);
  append(r, dc);
  r02_unlock(&r->lock);
  u32 p = LOAD(&pending);
  while (p < MAX_PENDING) {
    if (CAS(&pending, &p, p + 1)) {
      if (_pthread_workqueue_addthreads(1, root_prio[r->root]) != 0) r02_unsupported(U_KERNEL);
      return;
    }
  }
}

/* Items the main thread may run now (handed out by pump, drained by dispatch_main). */
static struct dc *main_ready_head, *main_ready_tail;

/* Hand out what the queue's width allows. Called with q->lock held; `out` collects
 * items for the root queue so the push happens after the lock is dropped. */
static void pump(struct dispatch_queue_s *q, struct dc **out) {
  while (q->head && q->suspend == 0 && !q->exclusive) {
    struct dc *dc = q->head;
    int excl = q->qkind != Q_CONCURRENT || (dc->flags & DC_BARRIER);
    if (excl && q->running) break;
    q->head = dc->next;
    if (!q->head) q->tail = 0;
    dc->next = 0;
    if (excl) q->exclusive = 1;
    else q->running++;
    if (dc->flags & DC_SYNC) {
      STORE(&dc->event, 1);
      r02_ulock_wake(UL_COMPARE_AND_WAIT, &dc->event, 0);
      continue;
    }
    if (q->qkind == Q_MAIN) {
      if (main_ready_tail) main_ready_tail->next = dc;
      else main_ready_head = dc;
      main_ready_tail = dc;
      ADD(&q->event, 1);
      r02_ulock_wake(UL_COMPARE_AND_WAIT, &q->event, 0);
      continue;
    }
    dc->next = *out;
    *out = dc;
  }
}

static void flush(struct dispatch_queue_s *q, struct dc *out) {
  /* `out` is in reverse order; reverse so FIFO order reaches the root queue. */
  struct dc *rev = 0;
  while (out) {
    struct dc *n = out->next;
    out->next = rev;
    rev = out;
    out = n;
  }
  while (rev) {
    struct dc *n = rev->next;
    root_push(&r02_roots[q->root], rev);
    rev = n;
  }
}

void r02_queue_push(struct dispatch_queue_s *q, struct dc *dc) {
  if (q->qkind == Q_ROOT) {
    if (dc) {
      dc->q = 0;
      root_push(q, dc);
    }
    return;
  }
  struct dc *out = 0;
  r02_lock(&q->lock);
  if (dc) {
    dc->q = q;
    dispatch_retain(q); /* each queued item keeps its queue alive */
    append(q, dc);
  }
  pump(q, &out);
  r02_unlock(&q->lock);
  flush(q, out);
}

/* An item of q finished: free its slot and hand out more. */
static void complete(struct dispatch_queue_s *q, struct dc *dc) {
  struct dc *out = 0;
  r02_lock(&q->lock);
  if (q->qkind != Q_CONCURRENT || (dc->flags & DC_BARRIER)) q->exclusive = 0;
  else q->running--;
  pump(q, &out);
  r02_unlock(&q->lock);
  flush(q, out);
}

static void run(struct dc *dc, struct dispatch_queue_s *root) {
  struct dispatch_queue_s *q = dc->q;
  struct dispatch_queue_s *prev = r02_current();
  r02_set_current(q ? q : root);
  dc->fn(dc->ctxt);
  r02_set_current(prev);
  struct dispatch_group_s *g = (dc->flags & DC_GROUP) ? dc->group : 0;
  if (dc->flags & DC_ON_DRAINER) {
    /* sync to the main queue: the waiter owns dc and completes it. */
    STORE(&dc->event, 1);
    r02_ulock_wake(UL_COMPARE_AND_WAIT, &dc->event, 0);
    return;
  }
  if (q) {
    complete(q, dc);
    dispatch_release(q);
  }
  free(dc);
  if (g) dispatch_group_leave(g);
}

/* The workqueue thread body (registered with _pthread_workqueue_init). Runs every
 * item it can find, highest root first, then returns the thread to the kernel. */
static void worker(pthread_priority_t prio) {
  (void)prio; /* K01 serves requests without QoS: scan every root */
  u32 p = LOAD(&pending);
  while (p > 0 && !CAS(&pending, &p, p - 1)) {
  }
  for (;;) {
    struct dc *dc = 0;
    int i;
    for (i = 0; i < NROOTS && !dc; i++) {
      struct dispatch_queue_s *r = &r02_roots[i];
      if (!LOAD(&r->head)) continue;
      r02_lock(&r->lock);
      dc = r->head;
      if (dc) {
        r->head = dc->next;
        if (!r->head) r->tail = 0;
      }
      r02_unlock(&r->lock);
      if (dc) run(dc, r);
    }
    if (!dc) return;
  }
}

/* ---- public queue API ---- */

EXPORT dispatch_queue_global_t dispatch_get_global_queue(intptr_t id, uintptr_t flags) {
  if (flags == 4) return 0; /* Swift probes for cooperative pools. */
  if (flags != 0) r02_unsupported(U_GLOBAL_QUEUE_FLAGS);
  switch (id) {
  case QOS_CLASS_USER_INTERACTIVE: return &r02_roots[0];
  case QOS_CLASS_USER_INITIATED:
  case DISPATCH_QUEUE_PRIORITY_HIGH: return &r02_roots[1];
  case QOS_CLASS_DEFAULT:
  case DISPATCH_QUEUE_PRIORITY_DEFAULT: return &r02_roots[3];
  case QOS_CLASS_UTILITY:
  case DISPATCH_QUEUE_PRIORITY_LOW: return &r02_roots[4];
  case QOS_CLASS_BACKGROUND:
  case DISPATCH_QUEUE_PRIORITY_BACKGROUND: return &r02_roots[5];
  }
  return 0;
}

static unsigned long slen(const char *s) {
  unsigned long n = 0;
  while (s[n]) n++;
  return n;
}

EXPORT dispatch_queue_t dispatch_queue_create(const char *label, dispatch_queue_attr_t attr) {
  if (attr && attr != &_dispatch_queue_attr_concurrent) r02_unsupported(U_QUEUE_ATTR);
  struct dispatch_queue_s *q = r02_alloc(sizeof *q);
  q->o.kind = K_QUEUE;
  q->o.ref = 1;
  q->qkind = attr ? Q_CONCURRENT : Q_SERIAL;
  q->root = 3;
  if (label) {
    unsigned long n = slen(label);
    char *c = r02_alloc(n + 1);
    for (unsigned long i = 0; i < n; i++) c[i] = label[i];
    q->label = c;
  }
  return q;
}

void r02_queue_dispose(struct dispatch_queue_s *q) {
  if (q->suspend) r02_crash(C_RELEASE_SUSPENDED);
  struct specific *s = q->specific;
  while (s) {
    struct specific *n = s->next;
    if (s->destructor) s->destructor(s->ctxt);
    free(s);
    s = n;
  }
  free((void *)q->label);
}

EXPORT const char *dispatch_queue_get_label(dispatch_queue_t q) {
  if (!q) q = r02_current();
  if (!q) return "";
  return q->label ? q->label : "";
}

EXPORT void dispatch_set_target_queue(dispatch_object_t obj, dispatch_queue_t tq) {
  struct dispatch_queue_s *q = obj._dq;
  if ((q->o.kind & OBJ_STATIC) || (q->o.kind != K_QUEUE)) return;
  if (!tq) tq = &r02_roots[3];
  if (tq->qkind != Q_ROOT) r02_unsupported(U_SET_TARGET_QUEUE); /* queue hierarchies: R02 child */
  r02_lock(&q->lock);
  q->root = tq->root;
  r02_unlock(&q->lock);
}

EXPORT void dispatch_async_f(dispatch_queue_t q, void *ctxt, dispatch_function_t fn) {
  r02_queue_push(q, r02_dc(fn, ctxt, 0));
}

EXPORT void dispatch_barrier_async_f(dispatch_queue_t q, void *ctxt, dispatch_function_t fn) {
  r02_queue_push(q, r02_dc(fn, ctxt, DC_BARRIER));
}

/* A synchronous caller still owns its outer queue. The thread-local chain
 * borrows stack frames and queue references only until the call returns. */
#define TSD_SYNC_FRAME 22
struct sync_frame {
  struct sync_frame *outer;
  dispatch_queue_t queue;
};

static void call_sync(dispatch_queue_t q, void *ctxt, dispatch_function_t fn) {
  u64 *slot = &r02_tsd()[TSD_SYNC_FRAME];
  struct sync_frame frame = {(struct sync_frame *)*slot, r02_current()};
  *slot = (u64)&frame;
  r02_set_current(q);
  fn(ctxt);
  r02_set_current(frame.queue);
  *slot = (u64)frame.outer;
}

static bool matches(dispatch_queue_t current, dispatch_queue_t expected) {
  if (!current) return false;
  if (current == expected) return true;
  if (expected->qkind != Q_ROOT || current->qkind == Q_ROOT) return false;
  r02_lock(&current->lock);
  bool result = &r02_roots[current->root] == expected;
  r02_unlock(&current->lock);
  return result;
}

extern int pthread_main_np(void);
EXPORT bool dispatch_verify_current_queue_4swiftonly(dispatch_queue_t q) {
  if (!q) return false;
  if (q == &_dispatch_main_q && pthread_main_np()) return true;
  if (matches(r02_current(), q)) return true;
  struct sync_frame *f = (struct sync_frame *)r02_tsd()[TSD_SYNC_FRAME];
  for (; f; f = f->outer)
    if (matches(f->queue, q)) return true;
  return false;
}

static void sync_slow(struct dispatch_queue_s *q, void *ctxt, dispatch_function_t fn, u32 flags) {
  struct dc dc = {.fn = fn, .ctxt = ctxt, .flags = flags};
  if (q->qkind == Q_MAIN) {
    if (r02_current() == q) r02_crash(C_SYNC_DEADLOCK);
    dc.flags |= DC_ON_DRAINER;
  } else {
    dc.flags |= DC_SYNC;
  }
  struct dc *out = 0;
  r02_lock(&q->lock);
  dc.q = q;
  append(q, &dc);
  pump(q, &out);
  r02_unlock(&q->lock);
  flush(q, out);
  while (LOAD(&dc.event) == 0) {
    int r = r02_ulock_wait(UL_COMPARE_AND_WAIT, &dc.event, 0);
    if (r < 0 && r != -EINTR && r != -EFAULT) r02_unsupported(U_KERNEL);
  }
  if (dc.flags & DC_SYNC) {
    /* Handed the queue: run on this thread, as Darwin does. */
    call_sync(q, ctxt, fn);
  }
  complete(q, &dc);
}

EXPORT void dispatch_sync_f(dispatch_queue_t q, void *ctxt, dispatch_function_t fn) {
  if (q->qkind == Q_ROOT) {
    call_sync(q, ctxt, fn);
    return;
  }
  /* A serial queue synced from its own item would wait for itself forever. */
  if (q->qkind != Q_CONCURRENT && r02_current() == q) r02_crash(C_SYNC_DEADLOCK);
  sync_slow(q, ctxt, fn, 0);
}

EXPORT void dispatch_barrier_sync_f(dispatch_queue_t q, void *ctxt, dispatch_function_t fn) {
  if (q->qkind == Q_ROOT) {
    dispatch_sync_f(q, ctxt, fn);
    return;
  }
  if (r02_current() == q) r02_crash(C_SYNC_DEADLOCK);
  sync_slow(q, ctxt, fn, DC_BARRIER);
}

EXPORT void dispatch_main(void) {
  /* Only the main thread (the launch TSD, not a workqueue thread) may drain it. */
  struct dispatch_queue_s *m = &_dispatch_main_q;
  r02_set_current(m);
  for (;;) {
    r02_lock(&m->lock);
    u32 ev = m->event;
    struct dc *out = 0;
    pump(m, &out); /* main-queue items go to main_ready, never to `out` */
    struct dc *dc = main_ready_head;
    if (dc) {
      main_ready_head = dc->next;
      if (!main_ready_head) main_ready_tail = 0;
      dc->next = 0;
      ev = m->event;
    }
    r02_unlock(&m->lock);
    if (!dc) {
      r02_ulock_wait(UL_COMPARE_AND_WAIT, &m->event, ev);
      continue;
    }
    run(dc, m);
  }
}

EXPORT void dispatch_after_f(dispatch_time_t when, dispatch_queue_t q, void *ctxt,
                             dispatch_function_t fn) {
  (void)when, (void)q, (void)ctxt, (void)fn;
  r02_unsupported(U_DISPATCH_AFTER); /* timers need K04 EVFILT_TIMER: child ticket */
}

/* ---- apply ---- */

struct apply {
  void (*fn)(void *, size_t);
  void *ctxt;
  size_t n;
  size_t next;
  u32 helpers; /* helpers still running */
  struct dispatch_queue_s *q;
};

static void apply_loop(struct apply *a) {
  for (;;) {
    size_t i = __atomic_fetch_add(&a->next, 1, __ATOMIC_SEQ_CST);
    if (i >= a->n) return;
    a->fn(a->ctxt, i);
  }
}

static void apply_helper(void *p) {
  struct apply *a = p;
  apply_loop(a);
  if (SUB(&a->helpers, 1) == 0) r02_ulock_wake(UL_COMPARE_AND_WAIT, &a->helpers, 0);
}

static void apply_serial(void *p) {
  struct apply *a = p;
  for (size_t i = 0; i < a->n; i++) a->fn(a->ctxt, i);
}

#define APPLY_HELPERS 2

EXPORT void dispatch_apply_f(size_t n, dispatch_queue_t q, void *ctxt, void (*fn)(void *, size_t)) {
  if (n == 0) return;
  if (!q) q = &r02_roots[3];
  struct apply a = {.fn = fn, .ctxt = ctxt, .n = n, .q = q};
  if (q->qkind == Q_SERIAL || q->qkind == Q_MAIN) {
    dispatch_sync_f(q, &a, apply_serial);
    return;
  }
  u32 h = n - 1 < APPLY_HELPERS ? (u32)(n - 1) : APPLY_HELPERS;
  a.helpers = h;
  for (u32 i = 0; i < h; i++) dispatch_async_f(q, &a, apply_helper);
  struct dispatch_queue_s *prev = r02_current();
  r02_set_current(q);
  apply_loop(&a);
  r02_set_current(prev);
  for (;;) {
    u32 left = LOAD(&a.helpers);
    if (left == 0) break;
    r02_ulock_wait(UL_COMPARE_AND_WAIT, &a.helpers, left);
  }
}

/* ---- specifics ---- */

EXPORT void dispatch_queue_set_specific(dispatch_queue_t q, const void *key, void *ctxt,
                                        dispatch_function_t destructor) {
  if (!key || (q->o.kind & OBJ_STATIC)) return;
  r02_lock(&q->lock);
  struct specific *s = q->specific;
  while (s && s->key != key) s = s->next;
  if (!s) {
    s = r02_alloc(sizeof *s);
    s->key = key;
    s->next = q->specific;
    q->specific = s;
  } else if (s->destructor && s->ctxt) {
    /* Darwin runs the old destructor on the target queue. */
    dispatch_async_f(&r02_roots[q->root], s->ctxt, s->destructor);
  }
  s->ctxt = ctxt;
  s->destructor = destructor;
  r02_unlock(&q->lock);
}

EXPORT void *dispatch_queue_get_specific(dispatch_queue_t q, const void *key) {
  if (!key || (q->o.kind & OBJ_STATIC)) return 0;
  void *r = 0;
  r02_lock(&q->lock);
  for (struct specific *s = q->specific; s; s = s->next)
    if (s->key == key) r = s->ctxt;
  r02_unlock(&q->lock);
  return r;
}

EXPORT void *dispatch_get_specific(const void *key) {
  struct dispatch_queue_s *q = r02_current();
  return q ? dispatch_queue_get_specific(q, key) : 0;
}

/* ---- blocks (Block ABI: invoke pointer at offset 16) ---- */

struct block_layout {
  void *isa;
  int flags;
  int reserved;
  void (*invoke)(void *, ...);
};

static void call_block_and_release(void *b) {
  ((void (*)(void *))((struct block_layout *)b)->invoke)(b);
  _Block_release(b);
}

static void call_block(void *b) { ((void (*)(void *))((struct block_layout *)b)->invoke)(b); }

static void call_apply_block(void *b, size_t i) {
  ((void (*)(void *, size_t))((struct block_layout *)b)->invoke)(b, i);
}

EXPORT void dispatch_async(dispatch_queue_t q, dispatch_block_t b) {
  dispatch_async_f(q, _Block_copy(b), call_block_and_release);
}
EXPORT void dispatch_barrier_async(dispatch_queue_t q, dispatch_block_t b) {
  dispatch_barrier_async_f(q, _Block_copy(b), call_block_and_release);
}
EXPORT void dispatch_group_async(dispatch_group_t g, dispatch_queue_t q, dispatch_block_t b) {
  dispatch_group_async_f(g, q, _Block_copy(b), call_block_and_release);
}
EXPORT void dispatch_group_notify(dispatch_group_t g, dispatch_queue_t q, dispatch_block_t b) {
  dispatch_group_notify_f(g, q, _Block_copy(b), call_block_and_release);
}
EXPORT void dispatch_sync(dispatch_queue_t q, dispatch_block_t b) { dispatch_sync_f(q, (void *)b, call_block); }
EXPORT void dispatch_barrier_sync(dispatch_queue_t q, dispatch_block_t b) {
  dispatch_barrier_sync_f(q, (void *)b, call_block);
}
EXPORT void dispatch_apply(size_t n, dispatch_queue_t q, void (^b)(size_t)) {
  dispatch_apply_f(n, q, (void *)b, call_apply_block);
}
EXPORT void dispatch_once(dispatch_once_t *pred, dispatch_block_t b) {
  dispatch_once_f(pred, (void *)b, call_block);
}
EXPORT void dispatch_after(dispatch_time_t when, dispatch_queue_t q, dispatch_block_t b) {
  (void)when, (void)q, (void)b;
  r02_unsupported(U_DISPATCH_AFTER);
}
