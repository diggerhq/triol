/* Original synthetic arm64 task RPC client. Packed request in 32-bit words. */
typedef unsigned long u64;
typedef unsigned u32;
extern int getpid(void);
static int (*volatile current_pid)(void) = getpid;

static u64 trap(long selector, u64 a, u64 b, u64 c, u64 d, u64 e) {
  register u64 x0 __asm__("x0") = a;
  register u64 x1 __asm__("x1") = b;
  register u64 x2 __asm__("x2") = c;
  register u64 x3 __asm__("x3") = d;
  register u64 x4 __asm__("x4") = e;
  register u64 x5 __asm__("x5") = 0;
  register u64 x6 __asm__("x6") = 0;
  register long nr __asm__("x16") = selector;
  __asm__ volatile("svc #0x80" : "+r"(x0) : "r"(x1), "r"(x2), "r"(x3),
                   "r"(x4), "r"(x5), "r"(x6), "r"(nr) : "memory", "cc");
  return x0;
}

int main(int argc, char **argv) {
  if (argc != 2 || current_pid() <= 0) return 80;
  u32 task = trap(-28, 0, 0, 0, 0, 0);
  u32 reply = trap(-26, 0, 0, 0, 0, 0);
  if (!reply || !task || reply == task) return 81;
  u32 bootstrap[14] = {0x1513,36,task,reply,0,3409,0,1,4};
  if (trap(-31, (u64)bootstrap, 3, 36, 55, reply) != 0x10004004) return 91;
  if (trap(-31, (u64)bootstrap, 3, 36, 56, reply)) return 92;
  const u32 expected[14] = {0x80001200,48,0,reply,0,3509,1,0,0,17<<16,0,1,0,8};
  for (unsigned j = 0; j < 14; j++) if (bootstrap[j] != expected[j]) return 93;
  u32 special[14] = {0x1513,36,task,reply,0,3409,0,1,99};
  if (trap(-31, (u64)special, 3, 36, 56, reply) || special[1] != 36 ||
      special[5] != 3509 || special[8] != 46) return 89;
  if (trap(-31, 0, 3, 100, 52, reply) != 0x10000002 ||
      trap(-31, 0xfffffc000ul, 3, 100, 52, reply) != 0x10004008) return 90;
  u32 host = trap(-29, 0, 0, 0, 0, 0);
  if (!host || host == task || host == reply || trap(-29, 0, 0, 0, 0, 0) != host ||
      trap(-18, task, host, 0, 0, 0)) return 95;
  for (unsigned i = 0; i < 6; ++i) {
    u32 info[80] = {0x1513,40,host,reply,0,200,0,1,5,8};
    if (i == 0) info[2] = task;
    if (i == 1) info[9] = 7;
    if (i == 2) info[8] = 99;
    if (i == 5 && trap(-18, task, host, 0, 0, 0)) return 96;
    u64 ret = trap(-31, (u64)info, 3, 40, i == 3 ? 79 : 320, reply);
    if (i == 0 || i == 5) {
      if (ret != 0x10000003) return 97;
    } else if (i < 3) {
      if (ret || info[1] != 36 || info[5] != 300 || info[8] != (i == 1 ? 5 : 46)) return 98;
    } else if (i == 3) {
      if (ret != 0x10004004) return 99;
    } else {
      const u32 expected_info[20] = {0x1200,72,0,reply,0,300,0,1,0,8,
                                     80,80,64,31,0,0,0,79,0,8};
      if (ret) return 100;
      for (unsigned j = 0; j < 20; j++) if (info[j] != expected_info[j]) return 101;
    }
  }
  volatile unsigned char *first = 0;
  for (unsigned i = 0; i < 9; ++i) {
    u32 msg[25] = {0x80001513,100,task,reply,0,4811,1,0,0,19<<16,
                   0,1,0,0,0x8000,0,0,0,0x49000001,0,0,0,3,7,1};
    if (i == 0) msg[2] = reply;
    if (i == 1) msg[3] = task;
    if (i == 3) msg[22] = 7;
    if (i == 4) msg[14] = 0x2000000;
    if (i == 5) msg[11] = 0;
    if (i == 6) {
      msg[12] = 0x4000;
      // The same address is only a hint with VM_FLAGS_ANYWHERE.
      u32 fixed[25];
      for (unsigned j = 0; j < 25; ++j) fixed[j] = msg[j];
      fixed[18] &= ~1u;
      if (trap(-31, (u64)fixed, 3, 100, 52, reply) || fixed[1] != 36 ||
          fixed[5] != 4911 || fixed[8] != 46) return 94;
    }
    if (i == 7) { msg[12] = 0x20001; msg[13] = 0x40; }
    if (i == 8) { msg[12] = 0xffc000; msg[13] = 0x40; }
    u64 ret = trap(-31, (u64)msg, 3, 100, i == 2 ? 51 : 52, msg[3]);
    if (i < 3) {
      if (ret != (i == 0 ? 0x10000003 : i == 1 ? 0x10000009 : 0x10004004)) return 82;
      continue;
    }
    if (ret || msg[0] != 0x1200 || msg[2] || msg[3] != reply || msg[5] != 4911 ||
        msg[6] || msg[7] != 1) return 83;
    if (i < 6) {
      if (msg[1] != 36 || msg[8] != (i == 3 ? 46u : i == 4 ? 3u : (u32)-304)) return 84;
      continue;
    }
    if (msg[1] != 44 || msg[8] || msg[11] || msg[12] != 8) return 85;
    u64 addr = ((u64)msg[10] << 32) | msg[9];
    if (addr != 0x4000000000ul + (i == 6 ? 0 : i == 7 ? 0x20000ul : 0x8000ul)) return 86;
    volatile unsigned char *p = (void *)addr;
    for (unsigned j = 0; j < 0x8000; ++j) if (p[j]) return 87;
    p[0] = i;
    p[0x7fff] = i + 1;
    if (!first) first = p;
    if (p[0] != i || p[0x7fff] != i+1 || first[0] != 6 || first[0x7fff] != 7) return 88;
  }
  if (argv[1][0] == 'x') ((void (*)(void))first)();
  if (argv[1][0] == 'u') return first[0x10000];
  return 37;
}
