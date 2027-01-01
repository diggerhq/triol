/* R02 stand-in for libpthread's workqueue glue (L06, PR #211, marks workqueue threads
 * UNSUPPORTED). Apache-2.0, original code. Registers with K01 the way libpthread's
 * __pthread_init would, and implements the two workqueue SPI calls libdispatch makes
 * (Darwin names from pthread/workqueue_private.h): _pthread_workqueue_init and
 * _pthread_workqueue_addthreads. The kernel upcalls _tirol_wqthread on a new or reused
 * workqueue thread; it calls libdispatch's worker function, then WQOPS_THREAD_RETURN. */
#include "stubs.h"

#define SYS_BSDTHREAD_REGISTER 366
#define SYS_WORKQ_OPEN 367
#define SYS_WORKQ_KERNRETURN 368
#define WQOPS_THREAD_RETURN 0x004
#define WQOPS_QUEUE_REQTHREADS 0x020
#define WQ_FLAG_THREAD_PRIO_MASK 0x0fff
#define WQ_FLAG_THREAD_REUSE 0x20000
#define WQ_FLAG_THREAD_TSD_BASE_SET 0x200000

/* pthread_t size the kernel reserves above each workqueue stack, and where the TSD
 * starts in it (libpthread's struct _pthread keeps tsd[] at a fixed offset). */
#define PTHSIZE 8192
#define TSD_OFFSET 224
#define TSD_DISPATCH_QUEUE 20

typedef void (*wq_fn)(u64 priority);
static wq_fn worker;
static u32 opened;
u64 stub_wq_upcalls, stub_wq_reuses;

struct reg {
  u64 version;
  u64 dispatch_queue_offset;
  u64 main_qos;
  u32 tsd_offset;
  u32 return_to_kernel_offset;
  u32 mach_thread_self_offset;
  u64 stack_addr_hint;
  u32 mutex_default_policy;
  u32 joinable_offset_bits;
  u32 wq_quantum_expiry_offset;
} __attribute__((packed));
_Static_assert(sizeof(struct reg) == 56, "pthread_registration_data is 56 bytes");

__attribute__((noreturn)) void _tirol_wqthread(u64 self, u64 port, u64 stackaddr, u64 kevs,
                                               u64 flags, u64 nkevs);
static void thread_start(void) { stub_unsupported(3); /* pthread_create is L06's */ }

static u64 *tsd(void) {
  u64 v;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(v));
  return (u64 *)(v & ~7ul);
}

void stub_pthread_init(void) {
  struct reg r = {0};
  r.version = sizeof r;
  r.dispatch_queue_offset = TSD_DISPATCH_QUEUE * 8;
  r.tsd_offset = TSD_OFFSET;
  int e;
  stub_svc(SYS_BSDTHREAD_REGISTER, (u64)thread_start, (u64)_tirol_wqthread, PTHSIZE, (u64)&r,
           sizeof r, TSD_DISPATCH_QUEUE * 8, &e);
  if (e || r.tsd_offset != TSD_OFFSET) stub_unsupported(4);
}

int _pthread_workqueue_init(wq_fn fn, int offset, int flags) {
  (void)flags;
  if (offset != TSD_DISPATCH_QUEUE * 8) return 22;
  int e;
  stub_svc(SYS_WORKQ_OPEN, 0, 0, 0, 0, 0, 0, &e);
  if (e) return e;
  worker = fn;
  __atomic_store_n(&opened, 1, __ATOMIC_SEQ_CST);
  return 0;
}

int _pthread_workqueue_addthreads(int n, u64 priority) {
  if (!__atomic_load_n(&opened, __ATOMIC_SEQ_CST)) return 1;
  int e;
  stub_svc(SYS_WORKQ_KERNRETURN, WQOPS_QUEUE_REQTHREADS, 0, (u64)n, priority, 0, 0, &e);
  return e;
}

void _tirol_wqthread(u64 self, u64 port, u64 stackaddr, u64 kevs, u64 flags, u64 nkevs) {
  (void)stackaddr;
  if (kevs || nkevs || !(flags & WQ_FLAG_THREAD_TSD_BASE_SET)) stub_unsupported(5);
  u64 *t = tsd();
  if (flags & WQ_FLAG_THREAD_REUSE) {
    __atomic_add_fetch(&stub_wq_reuses, 1, __ATOMIC_SEQ_CST);
  } else {
    t[0] = self;
    t[3] = port;
  }
  __atomic_add_fetch(&stub_wq_upcalls, 1, __ATOMIC_SEQ_CST);
  t[TSD_DISPATCH_QUEUE] = 0;
  worker(flags & WQ_FLAG_THREAD_PRIO_MASK);
  for (;;) stub_svc(SYS_WORKQ_KERNRETURN, WQOPS_THREAD_RETURN, 0, 0, 0, 0, 0, 0);
}

/* R02 launches main with zero slot 3 and sets a port for each worker. */
int pthread_main_np(void) { return tsd()[3] == 0; }
