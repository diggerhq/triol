// Two guest tasks, one display. Use a separate guest-bound stream to
// exercise the control transport without depending on a policy protocol.
typedef unsigned long word;
extern int draw(void);
static volatile int marker = 17;
static long call(long nr, word a, word b, word c) {
  register long x0 __asm__("x0") = a;
  register word x1 __asm__("x1") = b;
  register word x2 __asm__("x2") = c;
  register word x3 __asm__("x3") = 0;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x16) : "cc", "memory");
  if (nr == 2 && x0 > 0 && x1) return 0;
  return x0;
}

int main(void) {
  int rc = draw();
  if (rc != 37) return rc;
  static const struct { unsigned char len, family; char path[104]; }
    name = {sizeof(name), 1, "/tmp/display-child-test"};
  long parent = call(20, 0, 0, 0);
  long listener = call(97, 1, 1, 0);
  if (listener != 4 || call(104, listener, (word)&name, sizeof(name)) ||
      call(106, listener, 1, 0)) return 61;
  if (call(41, 3, 0, 0) != -78 || call(42, 0, 0, 0) != -78) return 62;
  long queue = call(362, 0, 0, 0);
  if (queue != 5) return 63;
  // More attempts than F01 can hold if even one handle leaks per failure.
  for (int i = 0; i < 65; ++i)
    if (call(2, 0, 0, 0) != -102) return 72;
  if (call(6, queue, 0, 0)) return 73;
  long child = call(2, 0, 0, 0);
  if (!child) {
    marker = 99;
    long me = call(20, 0, 0, 0);
    if (me <= parent || call(39, 0, 0, 0) != parent || call(2, 0, 0, 0) != -35) return 64;
    if (call(59, 0, 0, 0) != -78 || call(28, 3, 0, 0) != -78 ||
        call(362, 0, 0, 0) != -78 || call(97, 2, 1, 0) != -47) return 65;
    if (call(6, 3, 0, 0) || call(6, listener, 0, 0)) return 66;
    long fd = call(97, 1, 1, 0);
    if (fd != 3 || call(98, fd, (word)&name, sizeof(name))) return 67;
    if (call(4, fd, (word)&me, sizeof(me)) != sizeof(me)) return 68;
    return 23; // Exit must release the open stream and deliver EOF.
  }
  int status = 0;
  if (child <= parent || marker != 17 || call(20, 0, 0, 0) != parent ||
      call(7, child, (word)&status, 0) != child) return 69;
  if (status != (23 << 8)) return status >> 8;
  long fd = call(30, listener, 0, 0), sender = 0;
  if (fd != 5 || call(3, fd, (word)&sender, sizeof(sender)) != sizeof(sender) ||
      sender != child || call(3, fd, (word)&sender, 1) != 0) return 70;
  if (call(6, fd, 0, 0) || call(6, listener, 0, 0)) return 71;
  return 37;
}
