/* A parent publishes its receive right as the child's bootstrap port.
 * The writer exchanges descriptors with the parent while the pipe test
 * schedules them, then leaves a second message behind at exit. */
static unsigned bootstrap(void) {
  unsigned task = mach(-28,0,0), reply = mach(-26,0,0);
  unsigned m[14] = {0x1513,36,task,reply,0,3409,0,1,4};
  if (task_rpc(m,36,reply,56) || m[0] != 0x80001200 || m[1] != 48 ||
      m[5] != 3509 || m[6] != 1 || m[9] != (17u << 16)) return 0;
  return m[7];
}

static unsigned publish_port(void) {
  unsigned task = mach(-28,0,0), reply = mach(-26,0,0), service = mach(-26,0,0);
  for (int i = 0; i < 3; ++i) {
    unsigned m[13] = {0x80001513,52,task,reply,0,3410,1,service,0,19u<<16,0,1,4};
    if (i == 1) {
      register u64 a __asm__("x0") = task, b __asm__("x1") = service;
      register u64 c __asm__("x2") = service, d __asm__("x3") = 20;
      register long nr __asm__("x16") = -21;
      __asm__ volatile("svc #0x80" : "+r"(a), "+r"(b) : "r"(c), "r"(d), "r"(nr) : "memory", "cc");
      if (a) return 0;
    }
    u64 kr = task_rpc(m,52,reply,i == 1 ? 43 : 44);
    if (i == 1) {
      if (kr != 0x10004004 || bootstrap()) return 0;
    } else if (kr || m[1] != 36 || m[5] != 3510 || m[8] != (i ? 0 : 17)) return 0;
  }
  return bootstrap() == service ? service : 0;
}

static u64 send_right(unsigned dest, unsigned id, unsigned name, unsigned disp) {
  /* The inline PID/version lookalikes must never influence the trailer. */
  unsigned m[] = {0x80000013,48,dest,0,0,id,1,name,0,disp<<16,0x12345678,0xdeadbeef};
  return transfer(m,0x11,sizeof m,0,0);
}

static unsigned take_right(unsigned port, unsigned id, unsigned sequence, unsigned pid, unsigned version) {
  unsigned m[26];
  m[25] = 0xfade;
  if (transfer((unsigned *)1,0x03000102,0,100,port) != 0x10004008 ||
      transfer(m,0x03000102,0,100,port) || m[25] != 0xfade ||
      m[0] != 0x80001100 || m[1] != 48 || m[2] || m[3] != port || m[4] ||
      m[5] != id || m[6] != 1 || m[9] != (17u<<16) ||
      m[10] != 0x12345678 || m[11] != 0xdeadbeef ||
      m[12] || m[13] != 52 || m[14] != sequence ||
      m[15] != 501 || m[16] != 20 || m[17] != ~0u ||
      m[18] != m[15] || m[19] != m[16] || m[20] != m[15] || m[21] != m[16] ||
      m[22] != pid || m[23] || m[24] != version) return 0;
  return m[7];
}
