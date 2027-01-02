/* Three actual C05 tasks, with wire clients rather than an AppKit
 * provider. Only the test's canonical binary property lists are accepted.
 * plistlib FMT_BINARY, PID encoded as a big-endian uint16, version uint8. */
static const unsigned char lookup[78] =
  "bplist00\xd2\1\2\3\4Zdarling-opSpidYax-lookup\x11\0\0\10\15\30\34&"
  "\0\0\0\0\0\0\1\1" "\0\0\0\0\0\0\0\5" "\0\0\0\0\0\0\0\0" "\0\0\0\0\0\0\0)";
static const unsigned char answer[70] =
  "bplist00\xd2\1\2\3\4Serr[pid-version\20\0\20\0\10\15\21\35\37"
  "\0\0\0\0\0\0\1\1" "\0\0\0\0\0\0\0\5" "\0\0\0\0\0\0\0\0" "\0\0\0\0\0\0\0!";
static const unsigned char role[18] = "s\6\0\0\0A\0X\0R\0o\0l\0e\0n";

static unsigned port_call(long trap, unsigned name, u64 argument, int delta) {
  register u64 a __asm__("x0") = mach(-28,0,0), b __asm__("x1") = name;
  register u64 c __asm__("x2") = argument, d __asm__("x3") = delta;
  register long nr __asm__("x16") = trap;
  __asm__ volatile("svc #0x80" : "+r"(a), "+r"(b) : "r"(c),"r"(d),"r"(nr) : "cc","memory");
  return a;
}

static int lookup_listener(void) {
  unsigned bp = bootstrap(), reply = mach(-26,0,0), service = 0, m[64];
  if (service_call(bp,reply,402,service_name,72,&service)) return 72;
  unsigned pid = file_call(39,0,0,0,0);
  unsigned version = 0, endpoint = drain_ax(service,pid,&version);
  if (!endpoint || timed_transfer(m,0x03000106,0,sizeof m,service,1500)) return 73;
  if (m[0] != 0x80001112 || m[1] != 124 || !m[2] || m[3] != service ||
      m[5] != 0x4c534400 || m[6] != 1 || m[7] || m[9] != (17u<<16) ||
      m[10] != sizeof lookup || m[32] != 52 || m[41] == pid || m[43] != 5) return 74;
  unsigned char *data = (unsigned char *)(m+11);
  for (unsigned i=0; i<sizeof lookup; ++i)
    if (i != 39 && i != 40 && data[i] != lookup[i]) return 75;
  unsigned target = data[39]*256u + data[40], task = mach(-28,0,0), name = 0;
  if (target != pid || name_for_pid(task,target,&name) || !name_matches(name,reply,target,version) ||
      name_matches(name,reply,target,version+1) || mach(-18,task,name)) return 76;
  unsigned result[29] = {0x80000012,116,m[2],0,0,0x4c534464,1,endpoint,0,19u<<16,70};
  data = (unsigned char *)(result+11);
  for (unsigned i=0; i<sizeof answer; ++i) data[i] = answer[i];
  data[32] = version;
  if (timed_transfer(result,0x11,sizeof result,0,0,1000) ||
      transfer(result,0x11,sizeof result,0,0) != 0x10000003) return 77;
  return 37;
}

static int authenticated_error(const unsigned *m, unsigned pid, unsigned version) {
  return m[0] == 0x1200 && m[1] == 44 && m[5] == 0x41585250 && m[6] == 1 &&
         m[7] == (unsigned)-25205 && !m[8] && !m[9] && !m[10] &&
         m[12] == 52 && m[21] == pid && m[23] == version;
}

static int lookup_client(void) {
  unsigned bp = bootstrap(), reply = mach(-26,0,0), service = 0, m[64];
  if (service_call(bp,reply,404,service_name,108,&service)) return 78;
  unsigned pid = file_call(39,0,0,0,0), rx = mach(-26,0,0);
  unsigned request[31] = {0x80001513,124,service,rx,0,0x4c534400,1,0,0,19u<<16,78};
  unsigned char *data = (unsigned char *)(request+11);
  for (unsigned i=0; i<sizeof lookup; ++i) data[i] = lookup[i];
  data[39] = pid>>8;
  data[40] = pid;
  if (pid > 65535 || timed_transfer(request,0x11,sizeof request,0,0,1500) ||
      timed_transfer(m,0x106,0,123,rx,1500) != 0x10004004 || m[1] != 116 ||
      timed_transfer(m,0x106,0,sizeof m,rx,1500)) return 79;
  if (m[0] != 0x80001200 || m[1] != 116 || m[3] != rx || m[5] != 0x4c534464 ||
      m[6] != 1 || !m[7] || m[9] != (17u<<16) || m[10] != sizeof answer ||
      m[30] != 8 || port_call(-19,rx,1,-1) || port_call(-19,rx,1,-1) != 15) return 80;
  data = (unsigned char *)(m+11);
  for (unsigned i=0; i<sizeof answer; ++i)
    if (i != 32 && data[i] != answer[i]) return 81;
  unsigned version = data[32];
  unsigned query[16] = {0x1513,64,m[7],reply,0,0x41585251,1,2,18,0,0};
  for (unsigned i=0; i<sizeof role; ++i) ((unsigned char *)(query+11))[i] = role[i];
  if (timed_transfer(query,0x11,sizeof query,0,0,1500) ||
      timed_transfer(m,0x03000106,0,sizeof m,reply,1500)) return 82;
  return authenticated_error(m,pid,version) && !authenticated_error(m,pid,version+1) &&
         !authenticated_error(m,pid+1,version) ? 37 : 83;
}

static long launch_stage(const char *mode) {
  long parent = current_pid(), child = file_call(2,0,0,0,0);
  if (current_pid() == parent) return child;
  const char *args[] = {"stage",mode,0};
  file_call(59,(u64)"/bin/c05prog",(u64)args,(u64)(args+2),0);
  file_call(1,85,0,0,0);
  return -1;
}

static int lookup_probe(void) {
  unsigned service = 0, port = mach(-26,0,0), reply = mach(-26,0,0), m[64];
  if (service_call(bootstrap(),reply,404,service_name,108,&service) || queue_ax(service,port))
    return 86;
  long listener = launch_stage("I"), client = launch_stage("K");
  if (listener <= 0 || client <= 0 || client == listener) return 87;
  unsigned status = 0;
  if (file_call(7,listener,(u64)&status,0,0) != listener || status != 37*256)
    return status ? status>>8 : 88;
  unsigned type = 0;
  if (transfer(m,0x03000106,0,sizeof m,port) || m[0] != 0x1112 || m[1] != 64 ||
      m[5] != 0x41585251 || m[6] != 1 || m[7] != 2 || m[8] != sizeof role ||
      m[9] || m[10] || m[17] != 52 || m[26] != client || m[28] != 5 ||
      port_call(-76,m[2],(u64)&type,0) || type != (1u<<18)) return 89;
  for (unsigned i=0; i<sizeof role; ++i)
    if (((unsigned char *)(m+11))[i] != role[i]) return 90;
  // No AppKit object in this process. Return kAXErrorAttributeUnsupported.
  unsigned error[11] = {18,44,m[2],0,0,0x41585250,1,(unsigned)-25205};
  if (transfer(error,0x11,sizeof error,0,0) || port_call(-76,m[2],(u64)&type,0) != 15)
    return 91;
  if (file_call(7,client,(u64)&status,0,0) != client || status != 37*256)
    return status ? status>>8 : 92;
  u64 start, end, hz;
  __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
  __asm__ volatile("isb; mrs %0, cntvct_el0" : "=r"(start));
  if (timed_transfer(m,0x106,0,sizeof m,port,2) != 0x10004003) return 93;
  __asm__ volatile("isb; mrs %0, cntvct_el0" : "=r"(end));
  return hz && (end-start)*1000 >= 2*hz ? 37 : 94;
}
