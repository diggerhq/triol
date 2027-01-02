// Match the dispatch manager's custom-stack pthread after THREAD_RETURN.
static unsigned char manager_stack[0x8c000] __attribute__((aligned(16384)));
static volatile u64 manager_tid, manager_runs, manager_port, release_manager;

static volatile unsigned park_manager, signal_manager;
static void signal_wait(void) {
  unsigned old = 0, empty = 0;
  if (file_call(329,0,0,(u64)&old,0) || old != 2 ||
      file_call(329,3,(u64)&empty,0,0) ||
      file_call(329,0,0,(u64)&old,0) || old) file_call(1, 171,0,0,0);
  signal_manager = 2;
  file_call(410,0,0,0,0);
  file_call(1,172,0,0,0); // no signal handler can return to this thread
}
static void await_manager_input(void);
static void surviving_manager(void);
static void manager(u64 arg) {
  if (arg || manager_runs || !manager_tid || manager_tid == worker_tid)
    file_call(1, 116, 0, 0, 0);
  ++manager_runs;
  if (signal_manager) signal_wait();
  while (!release_manager) {
    if (park_manager) await_manager_input();
    else file_call(372, 0, 0, 0, 0);
  }
  if (release_manager >= 2) surviving_manager();
}

static void thread_entry(u64 self, u64 port, void (*fn)(u64), u64 arg, u64 stack, u64 flags) {
  u64 tsd;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(tsd));
  if (tsd != self + 224 || stack != self || fn != manager || flags != 0x190008ff ||
      !port || *(u64 *)(tsd + 24) != port || port == saved_port || mach(-27, 0, 0) != port)
    file_call(1, 117, 0, 0, 0);
  manager_port = port;
  manager_tid = file_call(372, 0, 0, 0, 0);
  fn(arg);
  if (mach(-27, 0, 0) != port || file_call(372, 0, 0, 0, 0) != manager_tid)
    file_call(1, 118, 0, 0, 0);
  file_call(361, 0, 0, port, 0);
  file_call(1, 119, 0, 0, 0);
}

static long create_manager(u64 self) {
  register u64 x0 __asm__("x0") = (u64)manager, x1 __asm__("x1") = 0;
  register u64 x2 __asm__("x2") = (u64)manager_stack + 0x87000;
  register u64 x3 __asm__("x3") = self, x4 __asm__("x4") = 0x090008ff;
  register long nr __asm__("x16") = 360;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(nr), "r"(x2), "r"(x3), "r"(x4) : "cc", "memory");
  return x0;
}
