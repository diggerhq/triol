/* SPDX-License-Identifier: Apache-2.0
 * EL0 controls. Return negative errno when the Darwin carry bit is set. */
static long query(long nr, int pid, unsigned op, void *buf, size_t len, unsigned *token) {
  register long x0 __asm__("x0") = pid;
  register long x1 __asm__("x1") = op;
  register void *x2 __asm__("x2") = buf;
  register size_t x3 __asm__("x3") = len;
  register unsigned *x4 __asm__("x4") = token;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80\n cneg %0, %0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x16) : "memory", "cc");
  return x0;
}

static int check_signing(void) {
  unsigned flags = 0, token[8] = {0};
  unsigned char buf[20];
  int pid = p_getpid();
  token[5] = pid;
  if (query(169, 0, 0, &flags, 4, 0) || flags != 0x22000201 ||
      query(169, pid+1, 0, &flags, 4, 0) != -3 ||
      query(169, 0, 0, (void *)1, 4, 0) != -14 ||
      query(169, 0, 5, buf, 19, 0) != -22 ||
      query(169, 0, 5, buf, 20, 0) ||
      query(169, 0, 11, buf, 8, 0) != -34 || buf[7] != 16 ||
      query(169, 0, 11, buf, 16, 0) || buf[8] != 'c' || buf[15] ||
      query(170, pid, 0, &flags, 4, (unsigned *)1) != -14 ||
      query(170, pid, 0, &flags, 4, 0) != -22 ||
      query(170, pid, 0, &flags, 4, token) != -3) return 0;
  flags = 0;
  token[7] = pid == 42 ? 3 : 1;
  long rc = query(170, pid, 0, &flags, 4, token);
  if (pid == 41 && rc == -3) {
    token[7] = 2;
    rc = query(170, pid, 0, &flags, 4, token);
  }
  return !rc && flags == 0x22000201;
}
