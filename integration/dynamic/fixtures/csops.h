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

// Compare every byte, including the end of the large Mac reference buffer.
static int absent_blob(unsigned op) {
  volatile unsigned char sentinel[4096];
  for (size_t i = 0; i < sizeof sentinel; ++i) sentinel[i] = 0xa5;
  if (query(169, 0, op, (void *)sentinel, sizeof sentinel, 0)) return 0;
  for (size_t i = 0; i < sizeof sentinel; ++i)
    if (sentinel[i] != 0xa5) return 0;
  return 1;
}

static int check_signing(void) {
  unsigned flags = 0, direct = 0, token[8] = {0};
  unsigned char buf[64], scratch[8];
  for (int i = 0; i < 64; ++i) buf[i] = 0xa5;
  int pid = p_getpid();
  token[5] = pid;
  if (query(169, 0, 0, &direct, 4, 0) ||
      query(169, pid+1, 0, &flags, 4, 0) != -3 ||
      query(169, 0, 0, (void *)1, 4, 0) != -14 ||
      query(169, 0, 5, buf, 19, 0) != -22 ||
      query(169, 0, 5, buf, 20, 0) ||
      query(169, 0, 11, buf + 20, 8, 0) != -34 ||
      query(169, 0, 11, buf + 28, 16, 0) ||
      query(169, 0, 7, buf + 44, 8, 0) ||
      query(169, 0, 16, buf + 52, 8, 0) ||
      !absent_blob(7) || !absent_blob(16) ||
      query(169, 0, 14, scratch, 8, 0) != -2 ||
      query(169, 0, 10, scratch, 8, 0) != -34 ||
      query(169, 0, 99, scratch, 8, 0) != -22 ||
      query(170, pid, 0, &flags, 4, (unsigned *)1) != -14 ||
      query(170, pid, 0, &flags, 4, 0) != -22 ||
      query(170, pid, 0, &flags, 4, token) != -3) return 0;
  flags = 0;
  token[7] = pid == 42 ? 3 : 1;
  long rc = query(170, pid, 0, &flags, 4, token);
  if (rc == -3) {
    token[7] = 2;
    rc = query(170, pid, 0, &flags, 4, token);
  }
  for (int i = 0; i < 4; ++i) buf[60 + i] = flags >> (8 * i);
  return !rc && flags == direct && p_write(1, buf, sizeof buf) == sizeof buf;
}
