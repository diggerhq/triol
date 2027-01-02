// The listener drops its main pthread while its dispatch manager lives.
// Exercise 361 with the 15 launch stack pages below the current page.
static u64 retired_port, retired_stack;

// A detached manager blocks before 361. No local timer can wake it.
static void await_manager_input(void) {
  char byte = 0;
  unsigned action = park_manager;
  park_manager = 0;
  long n = file_call(3, 5, (u64)&byte, 1, 0);
  if (action == 6 ? n != -35 : (n != 1 || byte != 'x'))
    file_call(1, 153, 0, 0, 0);
  if (release_manager != action) file_call(1, 154, 0, 0, 0);
}

static void surviving_manager(void) {
  unsigned type = 0;
  if (port_call(-76, retired_port, (u64)&type, 0)) file_call(1, 126, 0, 0, 0);
  if (type != (1u << 20)) file_call(1, 146, 0, 0, 0);
  if (mach(-27, 0, 0) != manager_port) file_call(1, 147, 0, 0, 0);
  if (file_call(372, 0, 0, 0, 0) != manager_tid) file_call(1, 148, 0, 0, 0);
  if (file_call(4, 4, retired_stack, 1, 0) != -14) file_call(1, 149, 0, 0, 0);
  // If enabled, leave a K04 object for the last-thread teardown to reap.
  long queue = file_call(362, 0, 0, 0, 0);
  if (queue != -78 && queue != (release_manager >= 5 ? 7 : 5)) file_call(1, 151, 0, 0, 0);
  last_work = release_manager == 4;
  // The parked workqueue has its original right, TSD and stack.
  if (file_call(368, 0x20, 0, 1, 0x02000000)) file_call(1, 127, 0, 0, 0);
  if (last_work) {
    // Worker yielded at thread_selfid. It must finish before task exit.
    file_call(361, 0, 0, manager_port, 0);
    file_call(1, 152, 0, 0, 0);
  }
  unsigned msg[32];
  if (timed_transfer(msg, 0x106, 0, sizeof msg, inbox, 100) || msg[5] != 1234)
    file_call(1, 128, 0, 0, 0);
  for (unsigned i = 0; i < 8; ++i) file_call(372, 0, 0, 0, 0);
  if (runs != 2 || file_call(4, 4, (u64)"ok", 2, 0) != 2)
    file_call(1, 129, 0, 0, 0);
  if (release_manager == 2) file_call(1, 27, 0, 0, 0);
  // Otherwise thread_entry terminates the last ordinary pthread.
}

static int retire_main(unsigned action) {
  int rc = worker_round(0);
  if (rc) return rc;
  retired_port = mach(-27, 0, 0);
  u64 sp;
  __asm__ volatile("mov %0, sp" : "=r"(sp));
  retired_stack = (sp & ~0x3ffful) - 0x3c000;
  *(volatile unsigned char *)retired_stack = 42;
  if (file_call(361, retired_stack, 0x3c000, retired_port, 0) != -78) return 130;
  u64 self = (u64)manager_stack + 0x87000;
  if (action >= 7) {
    unsigned set = 2 | (1u<<8) | (1u<<16), old = 0;
    if (file_call(329,3,1,0,0) != -14 || file_call(329,99,(u64)&set,0,0) != -22 ||
        file_call(329,3,(u64)&set,(u64)&old,0) || old ||
        file_call(329,0,0,(u64)&old,0) || old != 2) return 173;
    signal_manager = 1;
  }
  if (create_manager(self) != self) return 131;
  for (unsigned i = 0; i < 12 && !manager_runs; ++i) file_call(372, 0, 0, 0, 0);
  if (!manager_runs || file_call(361, retired_stack, 0x3c000, retired_port, 1) != -78 ||
      file_call(361, retired_stack, 0x40000, retired_port, 0) != -78 ||
      file_call(361, retired_stack, 0x3c000, manager_port, 0) != -22 ||
      *(volatile unsigned char *)retired_stack != 42) return 132;
  if (action >= 7) {
    for (int i = 0; i < 12 && signal_manager != 2; ++i) file_call(372,0,0,0,0);
    unsigned old = 0;
    if (signal_manager != 2 || file_call(329,0,0,(u64)&old,0) || old != 2) return 174;
    // Real workqueue callback, Mach message and bounded receive before 361.
    if (action == 8) {
      if (!trace_startup) {
        queue_work = 1;
        if (file_call(368,0x20,0,1,0x02000000)) return 201;
      }
      for (int i=0; i<80 && queue_work!=2; ++i) file_call(372,0,0,0,0);
      if (queue_work != 2) return 202;
    } else {
      int err = worker_round(1);
      if (err) return err;
    }
  } else if (action >= 5) {
    park_manager = action;
    file_call(372, 0, 0, 0, 0);
    if (park_manager) return 155;
  }
  release_manager = action;
  long err = file_call(361, retired_stack, 0x3c000, retired_port, 0);
  return err < 0 ? -err : 133;
}

static int main_exit_probe(void) {
  for (unsigned pass = 0; pass < 5; ++pass) {
    register long r __asm__("x0"), w __asm__("x1"), nr __asm__("x16") = 42;
    __asm__ volatile("svc #0x80" : "=r"(r), "=r"(w) : "r"(nr) : "memory", "cc");
    if (r != 3 || w != 4) return 134;
    if (pass >= 3) {
      nr = 42;
      __asm__ volatile("svc #0x80" : "=r"(r), "=r"(w) : "r"(nr) : "memory", "cc");
      if (r != 5 || w != 6) return 156;
    }
    const char *modes[] = {"~", "m", "^", "{", "}"};
    long child = launch_stage(modes[pass]);
    if (pass >= 3) {
      if (child <= 0 || file_call(7, child, 0, 1, 0) != 0) return 157;
      if (pass == 3 && file_call(4, 6, (u64)"x", 1, 0) != 1) return 158;
      if (file_call(6, 5, 0, 0, 0) || file_call(6, 6, 0, 0, 0)) return 159;
    }
    unsigned status;
    if (child <= 0 || file_call(6, 4, 0, 0, 0) ||
        file_call(7, child, (u64)&status, 0, 0) != child) return 135;
    if (status != (pass ? 0 : 27*256)) return status ? status >> 8 : 136;
    char proof[2];
    if (file_call(3, 3, (u64)proof, 2, 0) != 2 || proof[0] != 'o' || proof[1] != 'k' ||
        file_call(3, 3, (u64)proof, 1, 0) || file_call(6, 3, 0, 0, 0) ||
        file_call(7, child, 0, 0, 0) != -10) return 137;
  }
  long child = launch_stage("!");
  if (child <= 0 || file_call(7,child,0,1,0)) return 175;
  unsigned msg[32], status = 0;
  unsigned port = mach(-26,0,0);
  if (!port || file_call(-21,mach(-28,0,0),port,port,20)) return 176;
  unsigned send[] = {19,24,port,0,0,2345};
  if (transfer(send,0x11,sizeof send,0,0) ||
      timed_transfer(msg,0x106,0,sizeof msg,port,10) || msg[5] != 2345 ||
      timed_transfer(msg,0x106,0,sizeof msg,port,1) != 0x10004003 ||
      file_call(7,child,0,1,0)) return 177;
  // A second exec may run and exit while the waiter retains its bank.
  long peer = launch_stage("p");
  if (peer <= 0 || peer == child || file_call(7,peer,(u64)&status,0,0) != peer ||
      status != 37*256 || file_call(7,child,0,1,0)) return 179;
  if (file_call(37,child,15,0,0) != -78 || file_call(7,child,0,1,0)) return 180;
  if (file_call(37,child,9,0,0) || file_call(7,child,(u64)&status,0,0) != child ||
      status != 9 || file_call(7,child,0,0,0) != -10) return 178;
  return 37;
}
