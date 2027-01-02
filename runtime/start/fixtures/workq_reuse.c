// Original signed EL0 probe for a worker requesting its own next upcall.
typedef unsigned long word;
extern int getpid(void);

static long call(long nr, word a, word b, word c, word d, word e, word f) {
  register long x0 __asm__("x0") = a;
  register word x1 __asm__("x1") = b, x2 __asm__("x2") = c, x3 __asm__("x3") = d;
  register word x4 __asm__("x4") = e, x5 __asm__("x5") = f;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x16) : "cc", "memory");
  return x0;
}

static long request(unsigned priority) {
  return call(368,0x20,0,1,priority,0,0);
}

static volatile word entries, saved_self, saved_port, saved_bottom;
static void worker(word self, word port, word bottom, word events, word flags, word count) {
  static const unsigned expected[] = {0x244004, 0x274004, 0x264004, 0x264003, 0x264004};
  word index = entries++, tsd;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(tsd));
  if (index >= 5 || flags != expected[index] || events || count || !port ||
      tsd != self + 224 || self - bottom != 524288 + 12288)
    call(1,11,0,0,0,0,0);
  if (index == 0) {
    saved_self = self;
    saved_port = port;
    saved_bottom = bottom;
    // Dispatch requests the overcommit default root while draining default.
    if (request(0x840008ff)) call(1,12,0,0,0,0,0);
    // Main has queued default behind overcommit. Both slots are full.
    if (request(0x000001ff) != -12) call(1,13,0,0,0,0,0);
  } else {
    if (self != saved_self || port != saved_port || bottom != saved_bottom)
      call(1,14,0,0,0,0,0);
    // Refill the freed slot with utility behind the pending default.
    if (index == 1 && request(0x000004ff)) call(1,15,0,0,0,0,0);
  }
  call(368,4,0,0,0,0,0);
  call(1,16,0,0,0,0,0);
}

int main(void) {
  if (getpid() <= 0) return 17;
  word data[] = {52,160,0,224ul | (40ul << 32),24,0,392};
  if (call(366,(word)worker,(word)worker,16384,(word)data,52,160)) return 18;
  long opened = call(367,0,0,0,0,0,0);
  if (opened == -78) return 78;
  if (opened || request(0x040008ff) || entries != 1) return 19;
  // Overlap the next lookup with the worker's pending delivery.
  if (request(0x040008ff)) return 20;
  if (request(0x000002ff) != -12) return 24;
  for (unsigned i = 0; i < 8; ++i) call(372,0,0,0,0,0,0);
  if (entries != 4) return 21;
  // A normal idle wake must still work, with no stale flags or extra run.
  if (request(0x040008ff)) return 22;
  for (unsigned i = 0; i < 3; ++i) call(372,0,0,0,0,0,0);
  return entries == 5 ? 37 : 23;
}
