/* L16-1-2. Original code, Apache-2.0. One-shot sources only. */
#include "internal.h"

struct dispatch_source_type_s { u32 kind; };
EXPORT const struct dispatch_source_type_s _dispatch_source_type_timer = {K_TIMER};

struct timespec { long tv_sec, tv_nsec; };
extern uint64_t clock_gettime_nsec_np(unsigned clock);
extern uint64_t mach_absolute_time(void);
extern uint64_t mach_continuous_time(void);
extern int nanosleep(const struct timespec *, struct timespec *);

#define CONTINUOUS (1ull << 63)
#define WALL (1ull << 62)

EXPORT dispatch_time_t dispatch_walltime(const struct timespec *ts, int64_t delta) {
  __int128 ns = ts ? (__int128)ts->tv_sec * NSEC_PER_SEC + ts->tv_nsec
                   : clock_gettime_nsec_np(0); /* CLOCK_REALTIME */
  ns += delta;
  if (ns <= 1) return delta < 0 ? -2ull : DISPATCH_TIME_FOREVER;
  if (ns >= WALL) return DISPATCH_TIME_FOREVER;
  return -(uint64_t)ns;
}

EXPORT dispatch_source_t dispatch_source_create(dispatch_source_type_t type, uintptr_t handle,
                                                uintptr_t mask, dispatch_queue_t target) {
  if (type != DISPATCH_SOURCE_TYPE_TIMER || handle || mask) r02_unsupported(U_SOURCE);
  dispatch_source_t s = r02_alloc(sizeof *s);
  s->o.kind = K_TIMER;
  s->o.ref = 1;
  s->start = DISPATCH_TIME_FOREVER;
  s->target = target ? target : &r02_roots[3];
  dispatch_retain(s->target);
  return s;
}

EXPORT void dispatch_source_set_timer(dispatch_source_t s, dispatch_time_t start,
                                      uint64_t interval, uint64_t leeway) {
  (void)leeway; /* Request no additional delay. */
  if (LOAD(&s->active) || interval != DISPATCH_TIME_FOREVER) r02_unsupported(U_SOURCE);
  s->start = start;
}

EXPORT void dispatch_source_set_event_handler_f(dispatch_source_t s, dispatch_function_t fn) {
  if (LOAD(&s->active)) r02_unsupported(U_SOURCE);
  s->handler = fn;
}

static void fire(void *context) {
  dispatch_source_t s = context;
  s->handler(dispatch_get_context(s));
  dispatch_release(s);
}

/* Swift's Darwin arm64 deadlines use 24 MHz ticks except for negative
 * wall-clock nanoseconds. Bound each sleep so wall-clock steps are noticed. */
static uint64_t remaining(dispatch_time_t start) {
  if (!start) return 0;
  if (start & WALL) {
    uint64_t now = clock_gettime_nsec_np(0);
    return -start > now ? -start - now : 0;
  }
  uint64_t now = start & CONTINUOUS ? mach_continuous_time() : mach_absolute_time();
  uint64_t deadline = start & ~CONTINUOUS;
  if (deadline <= now) return 0;
  uint64_t ticks = deadline - now;
  return ticks >= 24000000 ? NSEC_PER_SEC : (ticks * 125 + 2) / 3;
}

static void wait_timer(void *context) {
  dispatch_source_t s = context;
  uint64_t ns;
  while ((ns = remaining(s->start))) {
    struct timespec delay = ns >= NSEC_PER_SEC ? (struct timespec){1, 0}
                                               : (struct timespec){0, (long)ns};
    struct timespec rem;
    if (nanosleep(&delay, &rem) && remaining(s->start) >= ns) r02_unsupported(U_KERNEL);
  }
  dispatch_async_f(s->target, s, fire);
}

void r02_timer_activate(dispatch_source_t s) {
  /* Configure before publication. Hold a reference through the callback:
   * Swift releases its own reference from inside the handler. */
  if (XCHG(&s->active, 1)) return;
  if (!s->handler) r02_crash(C_TIMER_HANDLER);
  if (s->start == DISPATCH_TIME_FOREVER) return;
  dispatch_retain(s);
  if (remaining(s->start)) dispatch_async_f(&r02_roots[3], s, wait_timer);
  else dispatch_async_f(s->target, s, fire);
}
