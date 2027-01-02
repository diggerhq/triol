// Original EL0 probe. Mach traps return the kernel status directly in x0.
static unsigned port4(long nr, u64 task, u64 a, u64 b, u64 c) {
  register u64 x0 __asm__("x0") = task, x1 __asm__("x1") = a;
  register u64 x2 __asm__("x2") = b, x3 __asm__("x3") = c;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x16) : "memory", "cc");
  return x0;
}

static unsigned member_rpc(unsigned task, unsigned reply, unsigned port, unsigned set) {
  unsigned size = set ? 40 : 36;
  unsigned msg[11] = {0x1513, size, task, reply, 0, set ? 3226 : 3205, 0, 1, port, set};
  if (task_rpc(msg,size,reply,sizeof msg)) return ~0u;
  return msg[8];
}

static int construct_probe(void) {
  unsigned task = mach(-28,0,0), reply = mach(-26,0,0), set = 0, port = 2, type;
  const u64 guard = 0x12010e420ul;
  struct { unsigned flags, limit; u64 reserved[2]; } opts = {0x31,0,{0,0}};
  if (port4(-16,task,3,(u64)&set,0) || !set) return 210;
  if (member_rpc(task,reply,2,set) != 15 || member_rpc(task,reply,8,set) != 15) return 211;
  // Exceed the 32 name slots to catch leaks in either failure or teardown.
  for (unsigned i=0; i<40; ++i) {
    port = i & 1 ? 8 : 2;
    if (port4(-24,task,(u64)&opts,guard,(u64)&port) || !port || port == 2 || port == 8)
      return 212;
    if (port4(-76,task,port,(u64)&type,0) || type != 0x30000) return 213;
    if (member_rpc(task,reply,port,reply) != 17 || member_rpc(task,reply,port,set) ||
        member_rpc(task,reply,port,set) != 11) return 214;
    // CF inserts the timer into the same set as the guarded dispatch port.
    unsigned timer = mach(-91,0,0);
    u64 remaining = 123;
    if (!timer || timer == 78 || timer == port ||
        port4(-76,task,timer,(u64)&type,0) || type != (1u<<17)) return 224;
    if (member_rpc(task,reply,timer,set) || member_rpc(task,reply,timer,set) != 11 ||
        mach(-92,port,0) != 17 || mach(-93,port,1) != 17 ||
        mach(-95,timer,0) != 46 || mach(-94,timer,(u64)&remaining) || remaining)
      return 225;
    if (mach(-93,timer,~0ul) || mach(-93,timer,~7ul)) return 226;
    if (!i) {
      // Allocate in the same order in the new namespace, with a different guard.
      long parent = current_pid(), child = file_call(2,0,0,0,0);
      if (child < 0) return 221;
      if (current_pid() != parent) {
        unsigned t = mach(-28,0,0), r = mach(-26,0,0), s = 0, p = 0;
        if (port4(-16,t,3,(u64)&s,0) ||
            port4(-24,t,(u64)&opts,guard+1,(u64)&p) || p != port ||
            member_rpc(t,r,p,s) || port4(-25,t,p,-1,guard) != 4 ||
            port4(-76,t,p,(u64)&type,0) || type != 0x30000) return 222;
        // Let exit reap an armed timer with the same numeric name.
        unsigned local = mach(-91,0,0);
        if (local != timer || member_rpc(t,r,local,s) ||
            mach(-94,local,(u64)&remaining) || remaining || mach(-93,local,1) ||
            port4(-25,t,p,-1,guard+1)) return 227;
        return 37;
      }
      unsigned status = 0;
      if (file_call(7,child,(u64)&status,0,0) != child || status != 37*256) return 223;
    }
    if (mach(-94,timer,1) != 1 || mach(-94,timer,(u64)&remaining) ||
        remaining != ~7ul || mach(-94,timer,(u64)&remaining) || remaining ||
        mach(-93,timer,1) || mach(-94,timer,(u64)&remaining) || remaining ||
        mach(-93,timer,~0ul) || mach(-94,timer,0) ||
        mach(-94,timer,(u64)&remaining) || remaining || mach(-93,timer,~0ul)) return 228;
    if (i % 3 == 0 ? mach(-92,timer,0) :
        i % 3 == 1 ? member_rpc(task,reply,timer,0) : port4(-19,task,timer,1,-1))
      return 229;
    remaining = 123;
    if (mach(-92,timer,0) != 15 || mach(-93,timer,0) != 15 ||
        mach(-94,timer,(u64)&remaining) != 15 || remaining != 123 ||
        member_rpc(task,reply,timer,set) != 15) return 230;
    if (member_rpc(task,reply,port,0) != 17 || port4(-19,task,port,1,-1) != 17 ||
        port4(-25,task,port,-1,guard ^ (1ul<<40)) != 4 ||
        port4(-25,task,port,-2,guard) != 46) return 215;
    if (port4(-25,task,port,-1,guard) || member_rpc(task,reply,port,set) != 15 ||
        port4(-76,task,port,(u64)&type,0) != 15) return 216;
  }
  port = 8;
  opts.flags = 0x71;
  if (port4(-24,task,(u64)&opts,guard,(u64)&port) != 46 ||
      port4(-24,task,1,guard,(u64)&port) != 1 || port != 8) return 217;
  opts.flags = 0x33;
  opts.limit = ~0u;
  for (unsigned i=0; i<40; ++i)
    if (port4(-24,task,(u64)&opts,guard,(u64)&port) != 18 || port != 8) return 218;
  opts.limit = 1;
  for (unsigned i=0; i<40; ++i)
    if (port4(-24,task,(u64)&opts,guard,1) != 1) return 219;
  if (port4(-24,reply,(u64)&opts,guard,(u64)&port) != 4 || port != 8 ||
      port4(-24,task,(u64)&opts,guard,(u64)&port) ||
      port4(-25,task,port,0,guard) || port4(-76,task,port,(u64)&type,0) ||
      type != (1u<<20) || mach(-18,task,port)) return 220;
  return 37;
}
