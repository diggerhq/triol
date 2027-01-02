// Signed EL0 client for the cooperative, single-worker profile.
typedef unsigned long word;
extern int getpid(void);

static long call8(long nr, word a, word b, word c, word d, word e, word f, word g, word h) {
  register long x0 __asm__("x0") = a;
  register word x1 __asm__("x1") = b;
  register word x2 __asm__("x2") = c;
  register word x3 __asm__("x3") = d;
  register word x4 __asm__("x4") = e;
  register word x5 __asm__("x5") = f;
  register word x6 __asm__("x6") = g;
  register word x7 __asm__("x7") = h;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80\n\ttbnz x16, #63, 1f\n\tcneg x0, x0, cs\n1:" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x6), "r"(x7), "r"(x16) : "cc", "memory");
  return x0;
}
static long call(long nr, word a, word b, word c, word d, word e, word f) {
  return call8(nr, a, b, c, d, e, f, 0, 0);
}
static word tsd(void) {
  word addr;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(addr));
  return addr;
}
static word marker(void) {
  word a, b;
  __asm__ volatile("mrs %0, tpidr_el0\n\tfmov %1, d20" : "=r"(a), "=r"(b));
  return a == b ? a : ~0ul;
}
static inline __attribute__((always_inline)) void mark(word value) {
  __asm__ volatile("msr tpidr_el0, %0\n\tfmov d20, %0" :: "r"(value) : "v20", "memory");
}
static unsigned char memory[32768] __attribute__((aligned(16384)));
static volatile word done, tid, initial_port;
static word cond[8], other[8], mutex[8];
static long timed_wait(word seq, word ns) {
  return call8(305, (word)cond, seq, 0, 0, 0, 0, 0, ns);
}
static volatile word sleeping;
static word now(void) {
  word ticks;
  __asm__ volatile("isb\n\tmrs %0, cntvct_el0" : "=r"(ticks) :: "memory");
  return ticks;
}
static unsigned sem, unrelated;
static volatile unsigned phase;
static void work(word arg) {
  if (arg == 4 && call(-38,sem,5,1,0,0,0) != 46)
    call(1,188,0,0,0,0,0);
  if (arg == 5) {
    if (call(-33,unrelated,0,0,0,0,0)) call(1,213,0,0,0,0,0);
    phase = 1;
    if (call(-33,sem,0,0,0,0,0)) call(1,214,0,0,0,0,0);
  }
  if (arg == 7) {
    phase = 2;
    if (call(-38,sem,1,0,0,0,0)) call(1,215,0,0,0,0,0);
  }
  if (arg == 8) {
    // Both threads parked. The shorter timeout must release this worker.
    if (call(-38,unrelated,0,2000000,0,0,0) != 49 ||
        call(-33,sem,0,0,0,0,0)) call(1,216,0,0,0,0,0);
  }
  if (arg == 9) {
    // Do not trap until after main's deadline. The late signal must stay
    // available to a subsequent poll rather than satisfying the old wait.
    word hz;
    __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
    word start = now();
    while (now() - start < hz / 100) __asm__ volatile("yield");
    if (call(-33,sem,0,0,0,0,0)) call(1,226,0,0,0,0,0);
  }
  if (arg == 10 && call(-18,call(-28,0,0,0,0,0,0),unrelated,0,0,0,0))
    call(1,227,0,0,0,0,0);
  if (arg == 1) {
    if (!sleeping) call(1,175,0,0,0,0,0);
    word deadline = now() + 10000;
    if (call(-90,deadline,0,0,0,0,0) || now() < deadline)
      call(1,176,0,0,0,0,0);
  }
  if (arg == 2 && timed_wait(0x100000100ul, 500000000) != 0)
    call(1,181,0,0,0,0,0);
  if (arg == 2 && call(301,(word)mutex,0x102,0,0,0x20a0,0) != 0x103)
    call(1,184,0,0,0,0,0);
  if (arg == 3 && call8(305,(word)cond,0x100,0,(word)mutex,0x10000000100ul,
                        0x10a0,0,500000000) != 0)
    call(1,185,0,0,0,0,0);
  done = arg;
}

static void start(word self, word port, void (*fn)(word), word arg, word stack, word flags) {
  word sp;
  __asm__ volatile("mov %0, sp" : "=r"(sp));
  if (sp < (word)memory || sp > stack || stack != self || self != (word)memory + 16384 ||
      tsd() != self + 224 || *(word *)(tsd() + 24) != port || !port || port == initial_port ||
      flags != 0x190008ff || fn != work || marker() != 0)
    call(1, 161,0,0,0,0,0);
  mark(55);
  if (call(-27,0,0,0,0,0,0) != port || call(-18,call(-28,0,0,0,0,0,0),port,0,0,0,0))
    call(1, 162,0,0,0,0,0);
  tid = call(372,0,0,0,0,0,0);
  if (marker() != 55 || tsd() != self + 224) call(1,163,0,0,0,0,0);
  fn(arg);
  call(361,0,0,port,0,0,0);
  call(1,164,0,0,0,0,0);
}

struct event_qos {
  word ident;
  short filter;
  unsigned short flags;
  unsigned qos;
  word tag;
  unsigned fflags, xflags;
  word data, ext[4];
};
// The signed Dispatch trace uses an absolute Mach one-shot with leeway.
static struct event_qos timer = {
  .ident=~255ul, .filter=-7, .flags=0x15, .qos=0x02000000,
  .tag=72, .fflags=0x118, .ext={0,1000000,0,0}
};
static volatile word runs, saved_self, saved_port, queue_fd, delivered;

static void queue_start(word self, word port, word bottom, word events, word flags, word count) {
  word sp;
  __asm__ volatile("mov %0, sp" : "=r"(sp));
  if (sp <= bottom || sp > self || self - bottom != 524288 + 12288 ||
      !port || port == initial_port || events || count || tsd() != self + 224 ||
      flags != (runs ? 0x264000 : 0x244000)) call(1,191,0,0,0,0,0);
  if (runs && (saved_self != self || saved_port != port)) call(1,192,0,0,0,0,0);
  saved_self = self;
  saved_port = port;
  runs++;
  if (runs == 4) {
    struct event_qos out;
    if (call8(374,queue_fd,0,0,(word)&out,1,0,0,0) != 1 ||
        out.ident != 44 || out.tag != 71 || out.filter != -10) call(1,197,0,0,0,0,0);
    delivered = 1;
  }
  if (runs == 5 || runs == 6) {
    struct event_qos out[16];
    word buffer[4], space = sizeof buffer;
    if (runs == 5) timer.data = now() + 125000;
    if (call8(374,queue_fd,(word)&timer,runs == 5,(word)out,16,(word)buffer,(word)&space,0) != 1 ||
        now() < timer.data || out[0].ident != timer.ident || out[0].filter != -7 ||
        out[0].tag != timer.tag || out[0].data != 1 || (out[0].flags & 0x4000) ||
        call8(374,queue_fd,0,0,(word)out,16,0,0,1)) call(1,198,0,0,0,0,0);
    delivered = runs - 3;
  }
  if (runs == 7) {
    struct event_qos out;
    if (call8(374,queue_fd,0,0,(word)&out,1,0,0,0) != -9) call(1,202,0,0,0,0,0);
    delivered = 4;
  }
  if (runs == 8) {
    // Give main a turn inside a workqueue job, then signal its wait.
    call(372,0,0,0,0,0,0);
    if (call(-33,sem,0,0,0,0,0)) call(1,217,0,0,0,0,0);
  }
  call(368,4,0,0,0,0,0);
  call(1,193,0,0,0,0,0);
}

int main(void) {
  if (getpid() <= 0) return 165;
  word self = (word)memory + 16384;
  long before = call(360,(word)work,0,self,self,0x90008ff,0);
  if (before == -78) return 78;
  if (before != -22) return 166;
  if (call(-90,0,0,0,0,0,0) || call(-90,~0ul,0,0,0,0,0) != 4) return 174;
  unsigned ratio[2];
  if (call(-89,(word)ratio,0,0,0,0,0) || !ratio[0] || !ratio[1]) return 183;
  unsigned task = call(-28,0,0,0,0,0,0), reply = call(-26,0,0,0,0,0,0);
  unsigned msg[14] = {0x1513,40,task,reply,0,3418,0,1,0,0};
  if (call(-31,(word)msg,3,40,56,reply,0) || msg[5] != 3518 || !msg[7]) return 187;
  sem = msg[7];
  unsigned second[14] = {0x1513,40,task,reply,0,3418,0,1,0,0};
  if (call(-31,(word)second,3,40,56,reply,0) || second[5] != 3518 ||
      !second[7] || second[7] == sem) return 218;
  unrelated = second[7];
  if (call(-38,sem,0,1000000,0,0,0) != 49) return 189;
  // Dispatch can pass a five-second deadline as four seconds plus a
  // remainder. Measure both that form and the inclusive limit at EL0.
  word hz;
  __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
  word begin = now();
  if (!hz || call(-38,sem,4,250000001,0,0,0) != 49) return 210;
  word elapsed = now() - begin;
  if (elapsed < 4 * hz || (elapsed - 4 * hz) * 1000000000ul < hz * 250000001ul) return 211;
  begin = now();
  if (call(-38,sem,5,0,0,0,0) != 49 || now() - begin < 5 * hz) return 212;
  begin = now();
  if (timed_wait(0x100000100ul, 1000000) != -(60 + 256) ||
      (now() - begin) * ratio[0] < 1000000ul * ratio[1]) return 178;
  if (timed_wait(0x100000100ul, 0) != -78 ||
      call8(305,(word)cond,0x100,0,0,0,0x10,0,1000) != -78) return 182;
  if (timed_wait(0x100000100ul, 1000000000) != -22 ||
      timed_wait(0x100000000ul, 1000000) != -22) return 179;
  word data[] = {52,160,0,224ul | (40ul << 32),24,0,392};
  if (call(366,(word)start,(word)queue_start,16384,(word)data,52,160)) return 167;
  if (call(360,(word)work,0,self,0,0x90008ff,0) != -14) return 168;
  if (call(360,(word)work,0,1,self,0x90008ff,0) != -14 ||
      call(360,(word)work,0,self,~0ul,0x90008ff,0) != -14) return 172;
  word main_tid = call(372,0,0,0,0,0,0), base = tsd();
  initial_port = *(word *)(base + 24);
  mark(77);
  for (word i = 1; i <= 36; i++) {
    word previous = tid;
    if (call(360,(word)work,i,self,self,0x90008ff,0) != self) return 169;
    if (call(360,(word)work,i,self,self,0x90008ff,0) != -12) return 173;
    if (i == 1) {
      sleeping = 1;
      word deadline = now() + 6250000;
      if (call(-90,deadline,0,0,0,0,0) || now() < deadline || done != 1) return 177;
      sleeping = 0;
    }
    if (i == 2) {
      // Let the worker reach its condition wait, then try a different address.
      for (int j = 0; j < 5; ++j) call(372,0,0,0,0,0,0);
      if (done == i || call(303,(word)other,0x100,0x100,0,0,0) != -78 ||
          call(303,(word)cond,0x200,0x100,0,0,0) != -78 ||
          call(303,(word)cond,0x100,0x100,0,0,0) != 0x101) return 180;
      if (call(302,(word)other,0x100,0x100,0,0x30a0,0) != -78 ||
          call(302,(word)mutex,0x200,0x200,0,0x30a0,0) != -78 ||
          call(302,(word)mutex,0x10000000100ul,0x100,0,0x30a0,0) != 0) return 186;
    }
    if (i == 3) {
      if (call(301,(word)mutex,0x102,0,tid,0x20a0,0) != 0x103 ||
          call(303,(word)cond,0x100,0x100,0,0,0) != 0x101) return 187;
    }
    // Worker exits without an unlock. No other thread can wake main.
    if (i == 4 && call(301,(word)mutex,0x102,0,0,0x20a0,0) != -4) return 188;
    if (i == 5) {
      if (call(-38,sem,4,997994265,0,0,0) || phase != 1) return 219;
      if (call(-38,sem,0,0,0,0,0) != 49 || call(-38,unrelated,0,0,0,0,0)) return 220;
    }
    if (i == 6) {
      // Worker exits without signaling. Keep the original timeout.
      begin = now();
      if (call(-38,sem,0,10000000,0,0,0) != 49 ||
          now() - begin < (hz + 99) / 100 || done != i) return 221;
      if (call(-33,sem,0,0,0,0,0) || call(-38,sem,0,0,0,0,0)) return 222;
    }
    if (i == 7) {
      for (int j = 0; j < 8 && phase != 2; ++j) call(372,0,0,0,0,0,0);
      if (phase != 2 || call(-33,sem,0,0,0,0,0)) return 223;
    }
    if (i == 8 && call(-38,sem,1,0,0,0,0)) return 224;
    if (i == 9 && call(-38,sem,0,2000000,0,0,0) != 49) return 228;
    if (i == 10 && call(-38,unrelated,1,0,0,0,0) != 4) return 229;
    for (int j = 0; j < 12 && done != i; ++j)
      if (call(372,0,0,0,0,0,0) != main_tid) return 170;
    if (i == 9 && (call(-38,sem,0,0,0,0,0) || call(-38,sem,0,0,0,0,0) != 49)) return 230;
    if (done != i || !tid || tid == previous || tid == main_tid ||
        marker() != 77 || tsd() != base || call(-27,0,0,0,0,0,0) != initial_port) return 171;
  }
  if (call(-38,sem,0,1000000,0,0,0) != 49) return 190;
  if (call(368,0x20,0,1,0x2000000,0,0) != -22 || call(367,0,0,0,0,0,0) ||
      call(368,4,0,0,0,0,0) != -22 || call(368,0x20,0,2,0,0,0) != -22) return 194;
  for (word i = 1; i <= 3; ++i)
    if (call(368,0x20,0,1,0x2000000,0,0) || runs != i || marker() != 77 ||
        tsd() != base || call(301,(word)mutex,0x102,0,0,0x20a0,0) != -78) return 195;
  if (call(-38,sem,0,1000000,0,0,0) != 49) return 196;
  queue_fd = call(362,0,0,0,0,0,0);
  if ((long)queue_fd < 0 || call(368,0x20,0,1,0x2000000,0,0) ||
      runs != 4 || delivered || call(372,0,0,0,0,0,0) != main_tid || delivered) return 199;
  struct event_qos trigger = {.ident=44,.filter=-10,.flags=0x11,.tag=71,.fflags=0x01000000};
  if (call8(374,queue_fd,(word)&trigger,1,0,0,0,0,0) || delivered != 1) return 200;
  if (call(368,0x20,0,1,0x2000000,0,0) || runs != 5 ||
      call(-90,now()+1250000,0,0,0,0,0) || delivered != 2) return 201;
  if (call(368,0x20,0,1,0x2000000,0,0) || runs != 6 || delivered != 2) return 204;
  timer.data = now() + 125000;
  if (call8(374,queue_fd,(word)&timer,1,0,0,0,0,0) ||
      call(-90,now()+1250000,0,0,0,0,0) || delivered != 3) return 205;
  if (call(368,0x20,0,1,0x2000000,0,0) || runs != 7 || delivered != 3 ||
      call(6,queue_fd,0,0,0,0,0) || delivered != 4) return 203;
  if (call(368,0x20,0,1,0x2000000,0,0) || runs != 8 ||
      call(-38,sem,4,997985691,0,0,0) || call(-38,sem,0,0,0,0,0) != 49) return 225;
  return 37;
}
