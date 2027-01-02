// Signed EL0 checks reused by both ends of the ordinary stream fixture.
static volatile u64 runs, worker_tid, saved_port, saved_self;
static unsigned inbox;
static volatile unsigned queue_work;
static int queue_listener(void);
static volatile unsigned handle_service;
static int trace_startup;
static volatile u64 initial_tid, initial_self, initial_port;
static int finish_handler(unsigned service);
static volatile unsigned last_work;
static u64 offsets[3] = {2, 40, 72};

static long setup(u64 addr, u64 size) {
  return file_call(368, 0x400, addr, size, 0);
}

static void worker_entry(u64 self, u64 port, u64 bottom, u64 events, u64 flags, u64 count) {
  u64 tsd;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(tsd));
  u64 tid = file_call(372, 0, 0, 0, 0);
  if (handle_service) {
    if (!port || port == saved_port || !self || self == saved_self || !tid || tid == worker_tid ||
        tsd != self + 224 || mach(-27,0,0) != port || events || count ||
        self - bottom != 524288 + 12288)
      file_call(1, 217, 0, 0, 0);
    if (trace_startup) {
      // The original overcommit worker is idle while the second runs the manager.
      if (flags != 0x274004 || tid != initial_tid || self != initial_self || port != initial_port)
        file_call(1, 224, 0, 0, 0);
    } else if ((flags & 0x264000) != 0x244000) file_call(1, 225, 0, 0, 0);
    file_call(1, finish_handler(handle_service), 0, 0, 0);
  }
  if (trace_startup) {
    if (!port || !self || !tid || tsd != self + 224 || mach(-27,0,0) != port ||
        events || count || self - bottom != 524288 + 12288) file_call(1, 226, 0, 0, 0);
    if (!initial_tid) {
      if (flags != 0x254004) file_call(1, 227, 0, 0, 0);
      initial_tid = tid;
      initial_self = self;
      initial_port = port;
      queue_work = 1;
      if (file_call(368, 0x20, 0, 1, 0x02000000)) file_call(1, 228, 0, 0, 0);
      file_call(368, 4, 0, 0, 0);
      file_call(1, 229, 0, 0, 0);
    }
    // At capacity the same worker becomes the manager on THREAD_RETURN.
    int reused = tid == initial_tid;
    if (flags != (reused ? 0x264000 : 0x244000) || (port == initial_port) != reused ||
        (self == initial_self) != reused) file_call(1, 230, 0, 0, 0);
    saved_self = self;
    saved_port = port;
    worker_tid = tid;
    file_call(1, queue_listener(), 0, 0, 0);
  }
  if (!port || !self || tsd != self + 224 || self - bottom != 524288 + 12288 ||
      events || count || flags != (runs ? 0x264000 : 0x244000) ||
      tid == (1ul << 32 | current_pid()) || mach(-27, 0, 0) != port ||
      (runs && (tid != worker_tid || self != saved_self || port != saved_port)) ||
      setup((u64)offsets, 24))
    file_call(1, 101, 0, 0, 0);
  if (queue_work) file_call(1,queue_listener(),0,0,0);
  unsigned message[] = {19, 24, inbox, 0, 0, 1234};
  if (transfer(message, 0x11, sizeof message, 0, 0)) file_call(1, 113, 0, 0, 0);
  saved_self = self;
  saved_port = port;
  worker_tid = tid;
  ++runs;
  if (last_work && file_call(4, 4, (u64)"ok", 2, 0) != 2)
    file_call(1, 150, 0, 0, 0);
  file_call(368, 4, 0, 0, 0);
  file_call(1, 102, 0, 0, 0);
}

#include "child_thread.h"

static long register_worker(void) {
  u64 data[] = {52,160,0,224ul | (40ul << 32),24,0,392};
  register long x0 __asm__("x0") = (long)thread_entry;
  register u64 x1 __asm__("x1") = (u64)worker_entry, x2 __asm__("x2") = 16384;
  register u64 x3 __asm__("x3") = (u64)data, x4 __asm__("x4") = 52, x5 __asm__("x5") = 160;
  register long nr __asm__("x16") = 366;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(nr), "r"(x2), "r"(x3), "r"(x4), "r"(x5) : "cc", "memory");
  return x0;
}

static int worker_round(unsigned round) {
  u64 main_tid = (1ul << 32) | current_pid();
  if (!round) {
    offsets[2] += current_pid(); // a different registration for each exec
    long before = file_call(367, 0, 0, 0, 0);
    long registered = register_worker();
    if (before == -78 && registered == -78 && setup((u64)offsets, 24) == -78) return 78;
    if (before != -22 || registered || register_worker() != -22) return 103;
    if (setup((u64)offsets, 23) != -22 || setup(1, 24) != -14) return 104;
    offsets[0] = 1;
    if (setup((u64)offsets, 24) != -22) return 105;
    offsets[0] = 2;
    if (setup((u64)offsets, 24)) return 106;
    offsets[1]++;
    if (setup((u64)offsets, 24) != -16) return 107;
    offsets[1]--;
    inbox = mach(-26, 0, 0);
    if (!inbox || file_call(-21, mach(-28, 0, 0), inbox, inbox, 20)) return 114;
    if (file_call(367, 0, 0, 0, 0) || file_call(368, 4, 0, 0, 0) != -22 ||
        file_call(368, 0x20, 0, 2, 0x02000000) != -22) return 108;
  }
  if (trace_startup) return file_call(368, 0x20, 0, 1, 0x840008ff) ? 109 : 0;
  if (setup((u64)offsets, 24) || file_call(368, 0x20, 0, 1, 0x02000000)) return 109;
  // Worker yielded from thread_selfid before sending. A process-level
  // receive wait here would prevent the only sender from running.
  unsigned reply[32];
  if (timed_transfer(reply, 0x106, 0, sizeof reply, inbox, 100) || reply[5] != 1234)
    return 115;
  for (int i = 0; i < 8; ++i)
    if ((u64)file_call(372, 0, 0, 0, 0) != main_tid) return 110;
  return runs == round + 1 && saved_port != mach(-27, 0, 0) ? 0 : 111;
}

static int thread_after_return(void) {
  u64 self = (u64)manager_stack + 0x87000;
  u64 main_port = mach(-27, 0, 0);
  for (unsigned pass = 0; pass < 3; ++pass) {
    u64 old = manager_tid;
    release_manager = manager_runs = 0;
    if (create_manager(~0ul) != -14 || create_manager(1) != -14) return 120;
    long rc = create_manager(self);
    if (rc != self) return rc < 0 ? -rc : 121;
    if (create_manager(self) != -12) return 122;
    for (unsigned i = 0; i < 12 && !manager_runs; ++i) file_call(372, 0, 0, 0, 0);
    if (manager_runs != 1 || old == manager_tid || manager_port == main_port) return 123;
    int err = worker_round(runs);
    if (err) return err;
    release_manager = 1;
    for (unsigned i = 0; i < 12; ++i) file_call(372, 0, 0, 0, 0);
    if (mach(-27, 0, 0) != main_port) return 124;
  }
  return worker_round(runs);
}
