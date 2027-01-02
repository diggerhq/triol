// Signed EL0 probe for Darwin Unix streams and an unlinked F01 buffer.
typedef unsigned long word;
static long call4(long nr, word a, word b, word c, word d) {
  register long x0 __asm__("x0") = a;
  register word x1 __asm__("x1") = b;
  register word x2 __asm__("x2") = c;
  register word x3 __asm__("x3") = d;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x16) : "cc", "memory");
  return x0;
}
static long call(long nr, word a, word b, word c) {
  return call4(nr, a, b, c, 0);
}
struct event64 { word ident; short filter; unsigned short flags; unsigned fflags; word data, tag, ext[2]; };
struct event_qos {
  word ident;
  short filter;
  unsigned short flags;
  unsigned qos;
  word tag;
  unsigned fflags, xflags;
  word data, ext[4];
};
static long changes(long nr, long fd, void *in, word count, void *out, word capacity, word flags) {
  register long x0 __asm__("x0") = fd;
  register word x1 __asm__("x1") = (word)in;
  register word x2 __asm__("x2") = count;
  register word x3 __asm__("x3") = (word)out;
  register word x4 __asm__("x4") = capacity;
  register word x5 __asm__("x5") = nr == 369 ? flags : 0;
  register word x6 __asm__("x6") = 0;
  register word x7 __asm__("x7") = nr == 374 ? flags : 0;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x6), "r"(x7), "r"(x16) : "cc", "memory");
  return x0;
}
static long submit(long nr, long fd, void *in, void *out, word flags) {
  return changes(nr, fd, in, in != 0, out, out != 0, flags);
}
static int check_errors(long fd) {
  struct event_qos in[2] = {
    {.filter=-14, .flags=0x185, .qos=0x02000000, .tag=123, .fflags=0xf0000037},
    {.ident=55, .filter=-10, .flags=0x11, .tag=456, .fflags=0x01000000}
  }, out[16];
  if (changes(374, fd, in, 1, out, 16, 3) != 1 || out[0].flags != 0x4000 ||
      out[0].data != 45 || out[0].tag != 123 || out[0].filter != -14) return 80;
  if (changes(374, fd, in, 2, out, 16, 3) != 1 || out[0].data != 45 ||
      submit(374, fd, 0, out, 1) != 1 || out[0].tag != 456 || out[0].ident != 55) return 81;
  if (submit(374, fd, in, 0, 3) != -45 || submit(374, fd, (void*)1, out, 3) != -14 ||
      submit(374, fd, in, (void*)1, 3) != -14) return 82;
  return 0;
}
static long events(long fd, struct event64 *in, struct event64 *out, word flags) {
  return submit(369, fd, in, out, flags);
}
static word trap_args(long selector, word a, word b, word c, word d, word e, word f, word g) {
  register word x0 __asm__("x0") = a;
  register word x1 __asm__("x1") = b;
  register word x2 __asm__("x2") = c;
  register word x3 __asm__("x3") = d;
  register word x4 __asm__("x4") = e;
  register word x5 __asm__("x5") = f;
  register word x6 __asm__("x6") = g;
  register long nr __asm__("x16") = selector;
  __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1) : "r"(x2), "r"(x3),
                   "r"(x4), "r"(x5), "r"(x6), "r"(nr) : "memory", "cc");
  return x0;
}

static word trap(long selector, word a, word b, word c, word d, word e) {
  return trap_args(selector,a,b,c,d,e,0,0);
}

static unsigned destroy_port(unsigned task, unsigned reply, unsigned name) {
  unsigned req[11] = {0x1513, 36, task, reply, 0, 3205, 0, 1, name};
  if (trap(-31, (word)req, 3, 36, 44, reply)) return ~0u;
  return req[8];
}
static unsigned insert_rpc(unsigned task, unsigned reply, unsigned port, unsigned set) {
  unsigned req[11] = {0x1513,40,task,reply,0,3226,0,1,port,set};
  if (trap(-31,(word)req,3,40,44,reply) || req[5] != 3326 || req[1] != 36) return ~0u;
  return req[8];
}
static int check_ports(void) {
  unsigned reply = trap(-26,0,0,0,0,0);
  unsigned task = trap(-28,0,0,0,0,0), set = 0, port = 0;
  const word guard = 0x123456789abcdef0ul;
  struct { unsigned flags, limit; word reserved[2]; } options = {0x33,1,{0,0}};
  if (trap(-16,task,3,(word)&set,0,0) || !set) return 83;
  const unsigned poll = 0x07000906, timeout = 0x10004003, invalid = 0x10004002;
  unsigned buffer[768];
  buffer[0] = 0xabcdef;
  if (trap(-31,(word)buffer,poll,0,sizeof buffer,set) != timeout ||
      trap(-31,(word)buffer,poll,0,sizeof buffer,task) != invalid ||
      trap(-31,(word)buffer,poll,0,sizeof buffer,0) != invalid ||
      trap(-31,(word)buffer,poll & ~0x100u,0,sizeof buffer,set) != 0x10000010 ||
      trap_args(-31,(word)buffer,poll,0,sizeof buffer,set,1,0) != 0x10000010 ||
      trap_args(-31,(word)buffer,poll,0,sizeof buffer,set,0,1) != 0x10000010 ||
      trap(-31,(word)buffer,poll,24,sizeof buffer,set) != 0x10000010) return 92;
  options.limit = ~0u;
  for (int i=0; i<40; i++)
    if (trap(-24,task,(word)&options,guard,(word)&port,0) != 18 || port) return 91;
  options.limit = 1;
  for (int i=0; i<40; i++) {
    if (trap(-24,task,(word)&options,guard,(word)&port,0) || !port ||
        (i ? insert_rpc(task,reply,port,set) : trap(-22,task,port,set,0,0))) return 84;
    if (insert_rpc(task,reply,port,set) != 11 || insert_rpc(task,reply,2,set) != 15 ||
        insert_rpc(task,reply,8,set) != 15 || insert_rpc(task,reply,port,port) != 17) return 156;
    if (trap(-31,(word)buffer,poll,0,sizeof buffer,set) != timeout ||
        trap(-31,(word)buffer,0x102,0,sizeof buffer,port) != timeout ||
        buffer[0] != 0xabcdef) return 93;
    if (destroy_port(task,reply,port) != 17 || !trap(-25,task,port,-1,guard ^ (1ul << 40),0) ||
        trap(-22,task,port,set,0,0) != 11) return 85;
    if (trap(-25,task,port,-1,guard,0) || trap(-22,task,port,set,0,0) != 15) return 86;
    if (trap(-31,(word)buffer,poll,0,sizeof buffer,port) != invalid) return 94;
    if (insert_rpc(task,reply,port,set) != 15) return 157;
    options.flags = 0x31;
    options.limit = 0;
  }
  if (trap(-24,task,1,guard,(word)&port,0) != 1 ||
      trap(-24,task,(word)&options,guard,1,0) != 1) return 87;
  unsigned a = trap(-91,0,0,0,0,0), b = trap(-91,0,0,0,0,0);
  word deadline, hz, cancelled = 0;
  __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
  if (!a || !b || trap(-22,task,a,set,0,0) || trap(-22,task,b,set,0,0) ||
      trap(-93,a,~0ul,0,0,0) || trap(-93,b,~0ul,0,0,0) ||
      trap(-31,(word)buffer,poll,0,sizeof buffer,set) != timeout ||
      trap(-94,b,1,0,0,0) != 1 || trap(-94,b,(word)&cancelled,0,0,0) ||
      cancelled != ~0ul) return 97;
  __asm__ volatile("isb\n\tmrs %0, cntvct_el0" : "=r"(deadline));
  deadline += hz / 200;
  buffer[29] = 0xabc;
  if (trap(-93,b,deadline,0,0,0) ||
      trap_args(-31,(word)buffer,0x07000806,0,sizeof buffer,set,~0u,0)) return 98;
  word now;
  __asm__ volatile("isb\n\tmrs %0, cntvct_el0" : "=r"(now));
  if (now < deadline || buffer[0] != 0x1100 || buffer[1] != 48 ||
      buffer[2] || buffer[3] != b || buffer[4] || buffer[5] ||
      buffer[12] || buffer[13] != 68 || buffer[14] || buffer[29] != 0xabc ||
      trap(-31,(word)buffer,poll,0,sizeof buffer,set) != timeout) return 99;
  if (buffer[15] || buffer[16] != 1) return 101;
  for (unsigned i = 17; i < 25; ++i) if (buffer[i]) return 102;
  if (trap(-93,a,0,0,0,0) || trap(-94,a,(word)&cancelled,0,0,0) || cancelled ||
      trap(-31,(word)buffer,poll,0,48,set) != 0x10004004 ||
      trap(-31,1,poll,0,sizeof buffer,set) != 0x10004008 ||
      trap(-31,(word)buffer,poll,0,sizeof buffer,set) || buffer[3] != a ||
      trap(-93,a,1,0,0,0) || trap(-31,(word)buffer,poll,0,sizeof buffer,set) ||
      buffer[14] != 1 || trap(-92,a,0,0,0,0) || trap(-92,b,0,0,0,0) ||
      trap(-31,(word)buffer,poll,0,sizeof buffer,set) != timeout) return 100;
  word idle = 123;
  for (int i=0; i<40; i++) {
    unsigned timer = trap(-91,0,0,0,0,0);
    if (!timer || trap(-22,task,timer,set,0,0) ||
        trap(-23,task,timer,set,0,0)) return 88;
    if (trap(-94,timer,(word)&idle,0,0,0) || idle ||
        trap(-95,timer,0,1,0,0) != 46) return 89;
    if ((i%2 ? destroy_port(task,reply,timer) : trap(-92,timer,0,0,0,0)) || !trap(-92,timer,0,0,0,0) ||
        !trap(-92,set,0,0,0,0)) return 90;
  }
  return 0;
}
static int check_queue(void) {
  long kq = call(362, 0, 0, 0);
  if (kq != 4 || call(92, kq, 2, 1) || call(92, kq, 1, 0) != 1) return 61;
  int failure = check_errors(kq);
  if (failure) return failure;
  struct event64 change = {.ident=42, .filter=-10, .flags=0x21, .tag=77}, result = {0};
  struct event_qos q = {.ident=21, .filter=-10, .flags=0x11, .fflags=0x01000000, .tag=99};
  if (submit(374, -1, 0, 0, 0x20) != -45 || submit(374, kq, &q, &q, 1) != 1 ||
      q.ident != 21 || q.tag != 99 || q.filter != -10 || submit(374, kq, 0, &q, 1)) return 67;
  q.filter = -8;
  if (submit(374, kq, &q, 0, 0) != -45 || call(92, kq, 0, 0) != -102 ||
      call(3, kq, (word)&result, 1) != -102) return 68;
  if (events(3, &change, 0, 0) != -9 || events(kq, (void *)1, 0, 0) != -14) return 62;
  if (events(kq, &change, 0, 0) || events(kq, 0, &result, 1)) return 63;
  change.flags = 0;
  change.fflags = 0x01000000;
  if (events(kq, &change, &result, 1) != 1 || result.ident != 42 ||
      result.filter != -10 || result.tag != 77 || events(kq, 0, &result, 1)) return 64;
  if (events(kq, 0, &result, 0) != -35 || events(kq, &change, 0, 0)) return 65;
  if (call(6, kq, 0, 0) || events(kq, 0, &result, 1) != -9 ||
      call(362, 0, 0, 0) != kq || events(kq, 0, &result, 1) ||
      call(92, kq, 1, 0) || call(399, kq, 0, 0)) return 66;
  return 0;
}
struct address { unsigned char len, family; char path[104]; };
struct vector { char *base; word size; };
struct control { unsigned len, level, type; int fd; };
struct message {
  word name, namelen;
  struct vector *iov;
  word count;
  struct control *control;
  unsigned size, flags;
};
// The final joinable field ends at byte 52. The following word is outside
// libpthread's packed registration, even when K01 knows a newer layout.
struct __attribute__((packed)) registration {
  word version, dispatch, qos;
  unsigned tsd, rtk, mach;
  word hint;
  unsigned policy, joinable, guard;
};
static long register_thread(struct registration *data) {
  register long x0 __asm__("x0") = (long)&register_thread;
  register word x1 __asm__("x1") = x0;
  register word x2 __asm__("x2") = 0x4000;
  register word x3 __asm__("x3") = (word)data;
  register word x4 __asm__("x4") = 52;
  register word x5 __asm__("x5") = 160;
  register long x16 __asm__("x16") = 366;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x16) : "cc", "memory");
  return x0;
}
static int check_registration(void) {
  struct registration data = {51,160,1,224,40,24,1,1,392,0x1234abcd};
  if (register_thread((void *)1) != -14 || register_thread((void *)-8L) != -14 ||
      register_thread(&data) != -22) return 149;
  data.version = 52;
  if (register_thread(&data) != 0 || data.version != 56 || data.dispatch != 160 ||
      data.qos || data.tsd != 224 || data.rtk != 40 || data.mach != 24 ||
      data.hint || data.policy || data.joinable != 392 || data.guard != 0x1234abcd)
    return 150;
  data.version = 52;
  if (register_thread(&data) != -22) return 151;
  return 0;
}
extern int getpid(void);
static int (*volatile pid)(void) = getpid;
int main(void) {
  if (pid() <= 0) return 40;
  struct address name = {sizeof(name), 1, "/tmp/wayland-0"};
  long listener = call(97, 1, 1, 0);
  if (listener == -78) return call(194, 8, 0, 0) == -78 ? 78 : 101;
  word limits[3] = {0, 0, 123};
  if (call(194, 8, (word)limits, 0) || limits[0] != 32 ||
      limits[1] != 32 || limits[2] != 123) return 102;
  unsigned char bytes[18];
  for (unsigned i = 0; i < sizeof bytes; i++) bytes[i] = 255;
  if (call(194, 0x1008, (word)&bytes[1], 0) || bytes[0] != 255 ||
      bytes[17] != 255) return 103;
  for (unsigned i = 1; i <= 16; i++)
    if (bytes[i] != (i == 1 || i == 9 ? 32 : 0)) return 104;
  if (call(194, 0x2008, (word)&limits[2], 0) != -22 || limits[2] != 123 ||
      call(194, 8, (word)main, 0) != -14 || call(194, 0x1008, 0, 0) != -14 ||
      call(194, 8, (1ul << 47) - 8, 0) != -14) return 105;
  unsigned ratio[3] = {0,0,0xabcdef};
  word hz, before, after;
  __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
  if (trap(-89,(word)ratio,0,0,0,0) || !ratio[0] || !ratio[1] ||
      ratio[0]*hz != ratio[1]*1000000000ul || ratio[2] != 0xabcdef ||
      trap(-89,1,0,0,0,0) != 1) return 95;
  __asm__ volatile("isb\n\tmrs %0, cntvct_el0" : "=r"(before) :: "memory");
  word now = trap(-3,0,0,0,0,0);
  __asm__ volatile("isb\n\tmrs %0, cntvct_el0" : "=r"(after) :: "memory");
  if (now < before || now > after || trap(-3,0,0,0,0,0) < now) return 96;
  int registration_error = check_registration();
  if (registration_error) return registration_error;
  int failure = check_ports();
  if (failure) return failure;
  failure = check_queue();
  if (failure) return failure;
  struct { unsigned version, flags; word serial, label; } cfg = {2, 0, 32, 48};
  if (call(368, 0x400, 1, sizeof(cfg)) != -14 ||
      call(368, 0x400, (word)&cfg, sizeof(cfg)-1) != -22) return 71;
  cfg.flags = 1;
  if (call(368, 0x400, (word)&cfg, sizeof(cfg)) != -22) return 72;
  cfg.flags = 0;
  cfg.version = 3;
  if (call(368, 0x400, (word)&cfg, sizeof(cfg)) != -22) return 73;
  cfg.version = 2;
  if (call(368, 0x400, (word)&cfg, sizeof(cfg))) return 74;
  if (call(368, 0x400, (word)&cfg, sizeof(cfg))) return 75;
  cfg.label++;
  if (call(368, 0x400, (word)&cfg, sizeof(cfg)) != -16 ||
      call(368, 0x20, 0, 1) != -78 || call(367, 0, 0, 0) != -78) return 76;
  if (listener != 3 || call(97, 2, 1, 0) != -47 || call(97, 1, 2, 0) != -43) return 41;
  long client = call(97, 1, 1, 0);
  if (client != 4 || call(98, client, 1, sizeof(name)) != -14 ||
      call(98, client, (word)&name, sizeof(name)) != -2) return 42;
  if (call(92, client, 2, 1) || call(92, client, 1, 0) != 1) return 43;
  if (call(104, listener, (word)&name, sizeof(name)) || call(106, listener, 1, 0) ||
      call(98, client, (word)&name, sizeof(name))) return 44;
  struct pollfd { int fd; short events, revents; };
  struct pollfd watch[] = {{listener, 1, 0}, {-1, 1, 7}, {31, 0, 0}};
  if (call(230, (word)watch, 3, 0) != 2 || watch[0].revents != 1 ||
      watch[1].revents || watch[2].revents != 32) return 52;
  long server = call(30, listener, 0, 0);
  if (server != 5) return 45;
  watch[0] = (struct pollfd){server, 1, 7};
  if (call(230, (word)watch, 1, 0) || watch[0].revents ||
      call(230, 1, 1, 0) != -14 || call(230, 1, 33, 0) != -22 ||
      call(230, (word)watch, 1, -1) != -35) return 53;
  watch[0].events = 5;
  if (call(230, (word)watch, 1, -1) != 1 || watch[0].revents != 4) return 54;
  const char *path = "/tmp/pool";
  long file = call(5, (word)path, 0xa02, 0600);
  if (file != 6 || call(10, (word)path, 0, 0) || call(5, (word)path, 0, 0) != -2) return 46;
  word volume[271];
  if (call(346, file, (word)volume, 0) || volume[1] != 64 ||
      (unsigned)volume[8] != 0x5000 || call(346, client, (word)volume, 0) != -102)
    return 148;
  unsigned pixel = 0x13579bdf;
  if (call(4, file, (word)&pixel, 4) != 4 || call(199, file, 0, 0)) return 47;
  unsigned short upper = 0;
  if (call4(414, file, (word)&upper, 2, 2) != 2 || upper != 0x1357 ||
      call4(153, client, (word)&upper, 2, 0) != -102 ||
      call(199, file, 0, 1) != 0) return 147;
  char tag = 'p';
  struct vector iov = {&tag, 1};
  struct control rights = {16, 0xffff, 1, (int)file};
  struct message msg = {0, 0, &iov, 1, &rights, sizeof(rights), 0};
  long queue = call(362, 0, 0, 0);
  rights.fd = queue;
  if (queue != 7 || call(28, client, (word)&msg, 0) != -102 || call(6, queue, 0, 0)) return 69;
  rights.fd = file;
  if (call(28, client, (word)&msg, 0) != 1 || call(6, file, 0, 0)) return 48;
  watch[0].events = 1;
  if (call(230, (word)watch, 1, -1) != 1 || watch[0].revents != 1) return 55;
  tag = 0;
  rights.fd = -1;
  if (call(27, server, (word)&msg, 0) != 1 || tag != 'p' || rights.fd != 6 ||
      rights.level != 0xffff || rights.type != 1 || msg.flags) return 49;
  pixel = 0;
  if (call(3, rights.fd, (word)&pixel, 4) != 4 || pixel != 0x13579bdf) return 50;
  if (call(6, rights.fd, 0, 0) || call(6, client, 0, 0) ||
      call(230, (word)watch, 1, 0) != 1 || watch[0].revents != 16 ||
      call(3, server, (word)&tag, 1) || call(6, server, 0, 0) ||
      call(6, listener, 0, 0) || call(6, listener, 0, 0) != -9) return 51;
  return 37;
}
