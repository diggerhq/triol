/* Signed raw guest vproc clients. Request lengths include the fixed name
 * and four-byte packed fields. MIG passes the send size out of band. */
static const char xpc_name[] = "com.apple.coreservices.launchservicesd";
static const char service_name[] = "com.apple.coreservices.launchservicesd.mach";

static unsigned service_call(unsigned dest, unsigned reply, unsigned id,
                             const char *name, unsigned capacity, unsigned *port) {
  unsigned m[47] = {0x1513,0,dest,reply,0,id,0,1};
  for (unsigned i = 0; name[i] && i < 127; ++i) ((char *)(m + 8))[i] = name[i];
  if (id == 404) {
    m[41] = 0xabcdef; /* ignored unless SPECIFIC_INSTANCE is requested */
    m[45] = name == xpc_name ? 0 : 0x88; /* privileged server and strict lookup */
  }
  unsigned kr = transfer(m,id == 402 ? 3 : 0x03000003,id == 402 ? 168 : 188,capacity,reply);
  if (kr) return kr;
  if (m[2] || m[3] != reply || m[4] || m[5] != id+100) return ~0u;
  if (m[0] == 0x1200 && m[1] == 36 && !m[6] && m[7] == 1 && m[8]) return m[8];
  if (m[0] != 0x80001200 || m[6] != 1 || !m[7] || m[7] == ~0u || m[8]) return ~0u;
  if (id == 402) {
    if (m[1] != 64 || m[9] != (16u<<16) || m[10] || m[11] != 1 ||
        m[12] || m[13] || m[14] || m[15] || m[16] || m[17] != 8) return ~0u;
  } else {
    if (m[1] != 40 || m[9] != (17u<<16) || m[10] || m[11] != 52 ||
        m[13] || m[14] != 1) return ~0u;
    for (unsigned i = 15; i < 23; ++i) if (m[i]) return ~0u;
  }
  *port = m[7];
  return 0;
}

#include "ax_checkin.h"

static int service_child(int mode) {
  int dual = mode == 'Y';
  unsigned bp = bootstrap(), reply = mach(-26,0,0), rx = 0;
  unsigned xpc = 0;
  if (dual) {
    // launchservicesd resumes the named XPC listener first.
    unsigned kr = service_call(bp,reply,402,xpc_name,72,&xpc);
    if (kr == 1102) return 64;
    if (kr || !xpc || service_call(bp,reply,402,xpc_name,72,&xpc) != 1103) return 65;
  }
  if (!bp || !reply || service_call(bp,reply,402,"missing",72,&rx) != 1102 ||
      service_call(bp,reply,402,service_name,71,&rx) != 0x10004004 ||
      service_call(bp,reply,402,service_name,72,&rx) || !rx ||
      service_call(bp,reply,402,service_name,72,&rx) != 1103) return 52;
  unsigned live = 0;
  if (service_call(bp,reply,404,service_name,108,&live) || live != rx ||
      mach(-18,mach(-28,0,0),live)) return 63;
  if (dual) {
    // createLoopback looks up the unsuffixed name with flags zero.
    // Use a raw descriptor to verify routing, without emulating XPC.
    unsigned loop = 0;
    if (xpc == rx || service_call(bp,reply,404,xpc_name,108,&loop) || loop != xpc ||
        send_right(loop,184,rx,20) || take_right(xpc,184,0,current_pid(),3) != rx ||
        mach(-18,mach(-28,0,0),rx) || mach(-18,mach(-28,0,0),loop)) return 66;
  }
  unsigned parent = file_call(39,0,0,0,0);
  unsigned dest = mode == 'J' ? drain_ax(rx,parent,0) : take_right(rx,181,0,parent,1);
  return dest && !send_right(dest,182,rx,20) ? 37 : 53;
}

static int registry_probe(int mode) {
  int dual = mode == 'X';
  unsigned bp = bootstrap(), reply = mach(-26,0,0), rx = mach(-26,0,0), endpoint = 0;
  if (!bp || !reply || !rx) return 54;
  // The very first lookup must work, even before the listener runs.
  if (service_call(bp,reply,404,service_name,108,&endpoint) || !endpoint) return 55;
  unsigned scratch = 0;
  if (service_call(endpoint,reply,404,service_name,108,&scratch) != 0x10000003 ||
      service_call(endpoint,reply,402,service_name,72,&scratch) != 0x10000003 ||
      service_call(bp,reply,402,service_name,72,&scratch) != 1100 ||
      service_call(bp,reply,404,service_name,91,&scratch) != 0x10004004) return 56;
  for (int i=0; i<40; ++i)
    if (service_call(bp,reply,404,"missing",108,&scratch) != 1102) return 57;
  if (mode == 'A') {
    int error = queue_ax(endpoint,rx);
    if (error) return error;
  } else if (send_right(endpoint,181,rx,20)) return 58;
  long parent = current_pid(), child = file_call(2,0,0,0,0);
  if (child < 0) return 59;
  if (current_pid() != parent) {
    const char *args[] = {"listener",dual ? "Y" : mode == 'A' ? "J" : "L",0};
    file_call(59,(u64)"/bin/c05prog",(u64)args,(u64)(args+2),0);
    return 60;
  }
  unsigned status = 0;
  if (file_call(7,child,(u64)&status,0,0) != child || status != 37*256) return status ? status>>8 : 61;
  if (dual && service_call(bp,reply,404,xpc_name,108,&scratch) != 1102) return 67;
  if (take_right(rx,182,0,child,3) != ~0u ||
      send_right(endpoint,183,rx,20) != 0x10000003 ||
      service_call(bp,reply,404,service_name,108,&scratch) != 1102 ||
      mach(-18,mach(-28,0,0),endpoint)) return 62;
  return 37;
}
