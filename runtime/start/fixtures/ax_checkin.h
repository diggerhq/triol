/* Wire-level LSAccessibility check-in. The binary property list is the
 * plistlib FMT_BINARY encoding of {"darling-op": "ax-checkin"}. */
static const unsigned char ax_plist[68] = {
  "bplist00\xd1\x01\x02Zdarling-opZax-checkin\x08\x0b\x16"
  "\0\0\0\0\0\0\1\1" "\0\0\0\0\0\0\0\3" "\0\0\0\0\0\0\0\0" "\0\0\0\0\0\0\0!"
};

static int queue_ax(unsigned service, unsigned receiver) {
  unsigned msg[28] = {0x80000013,112,service,0,0,0x4c534400,1,receiver,0,20u<<16,68};
  for (unsigned i=0; i<sizeof ax_plist; ++i) ((unsigned char *)(msg+11))[i] = ax_plist[i];
  if (timed_transfer(msg,0x11,sizeof msg,0,0,1501) != 0x10000010) return 68;
  // Populate the default queue before starting the listener.
  for (unsigned i=0; i<5; ++i)
    if (timed_transfer(msg,0x11,sizeof msg,0,0,1000)) return 69;
  u64 start, end, hz;
  __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
  __asm__ volatile("isb; mrs %0, cntvct_el0" : "=r"(start));
  if (timed_transfer(msg,0x11,sizeof msg,0,0,2) != 0x10000004) return 70;
  __asm__ volatile("isb; mrs %0, cntvct_el0" : "=r"(end));
  return hz && (end-start)*1000 >= 2*hz ? 0 : 71;
}

static unsigned drain_ax(unsigned service, unsigned pid, unsigned *version) {
  const unsigned poll = 0x03000106;
  unsigned m[4096], task = mach(-28,0,0), endpoint = 0;
  m[0] = m[1] = m[2] = m[3] = 0xfeed;
  if (transfer(m,poll,0,15,service) != 0x10004004 || m[1] != 0xfeed ||
      transfer((unsigned *)1,poll,0,16,service) != 0x10004008 ||
      transfer(m,poll,0,163,service) != 0x10004004 || m[1] != 112 ||
      m[0] != 0xfeed || m[2] != 0xfeed || m[3] != 0xfeed ||
      transfer((unsigned *)1,poll,0,sizeof m,service) != 0x10004008) return 0;
  for (unsigned seq=0; seq<5; ++seq) {
    m[41] = 0xfeed;
    if (transfer(m,poll,0,sizeof m,service) || m[41] != 0xfeed ||
        m[0] != 0x80001100 || m[1] != 112 || m[2] || m[3] != service || m[4] ||
        m[5] != 0x4c534400 || m[6] != 1 || !m[7] || m[7] == ~0u || m[8] ||
        m[9] != (17u<<16) || m[10] != sizeof ax_plist ||
        m[28] || m[29] != 52 || m[30] != seq || m[31] != 501 || m[32] != 20 ||
        m[38] != pid || m[40] != 1) return 0;
    for (unsigned i=0; i<sizeof ax_plist; ++i)
      if (((unsigned char *)(m+11))[i] != ax_plist[i]) return 0;
    if (!seq) {
      unsigned peer = check_live_name(m[38],m[40]);
      if (!peer || mach(-18,task,peer)) return 0;
      if (version) *version = m[40];
      endpoint = m[7];
    } else if (m[7] != endpoint || mach(-18,task,m[7])) return 0;
  }
  return transfer(m,poll,0,sizeof m,service) == 0x10004003 ? endpoint : 0;
}
