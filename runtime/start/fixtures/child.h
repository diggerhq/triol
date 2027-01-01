/* Signed EL0 single-child probe. No host-side process substitution. */
static volatile u64 private_word = 47;

static int child_probe(void) {
  long parent = current_pid();
  long parent_tid = file_call(372, 0, 0, 0, 0);
  long fd = file_call(5, (u64)"sample/message", 0, 0, 0);
  if (fd < 0) return 132;
  volatile u64 local = 11;
  char byte = 0;
  long last = 0;
  for (int pass = 0; pass < 2; ++pass) {
    register u64 x0 __asm__("x0") = 0;
    register u64 x1 __asm__("x1") = 0;
    register long nr __asm__("x16") = 2;
    u64 fail;
    __asm__ volatile("svc #0x80\n\tcset %2, cs" : "+r"(x0), "+r"(x1), "=r"(fail)
                     : "r"(nr) : "memory", "cc");
    if (fail) return 133;
    if (x1) {
      if (x1 != 1 || x0 != (u64)parent || current_pid() == parent ||
          file_call(39, 0, 0, 0, 0) != parent || file_call(81, 0, 0, 0, 0) != parent ||
          file_call(2, 0, 0, 0, 0) != -35) return 134;
      long child_tid = file_call(372, 0, 0, 0, 0);
      if (child_tid <= 0 || child_tid == parent_tid ||
          child_tid != ((1L << 32) | current_pid()) ||
          file_call(372, 0, 0, 0, 0) != child_tid) return 143;
      long me = current_pid();
      if (file_call(82, parent, me, 0, 0) != -3 ||
          file_call(82, 0, -1, 0, 0) != -22 ||
          file_call(82, me, me+1, 0, 0) != -1 ||
          file_call(82, me, me, 0, 0) || file_call(81, 0, 0, 0, 0) != me ||
          file_call(39, 0, 0, 0, 0) != parent ||
          file_call(82, 0, parent, 0, 0) || file_call(81, 0, 0, 0, 0) != parent ||
          (pass && file_call(82, 0, 0, 0, 0))) return 148;
      if (private_word != 47 || local != 11) return 135;
      local = 22;
      private_word = 91;
      if (file_call(3, fd, (u64)&byte, 1, 0) != 1 || byte != "fo"[pass] ||
          file_call(6, fd, 0, 0, 0) || file_call(6, 2, 0, 0, 0)) return 136;
      if (file_call(184, 0, 0x40000000, 0, 0)) return 137;
      return 7 + pass;
    }
    long child = x0;
    if (child <= last || child == parent || current_pid() != parent ||
        private_word != 47 || local != 11 || file_call(2, 0, 0, 0, 0) != -35) return 138;
    if (parent_tid <= 0 || file_call(372, 0, 0, 0, 0) != parent_tid) return 144;
    last = child;
    u64 alt[3] = {0};
    if (file_call(53, 0, (u64)alt, 0, 0) || alt[2] != 4) return 139;
    unsigned status[2] = {0, 321};
    if (file_call(81, 0, 0, 0, 0) != parent ||
        file_call(7, pass ? -parent : -child, 0, 0, 0) != -10 ||
        (pass && file_call(7, 0, 0, 0, 0) != -10) ||
        file_call(7, -1, 0, 0x20, 0) != -78 ||
        file_call(7, child+1, 0, 0, 0) != -10 ||
        file_call(7, pass ? -child : 0, 1, 0, 0) != -14 ||
        file_call(pass ? 7 : 400, pass ? ~0ul : (u64)child, (u64)status, pass ? 0x12 : 1, 0) != child ||
        status[0] != (unsigned)(7+pass)*256 || status[1] != 321 ||
        file_call(7, child, 0, 0, 0) != -10) return 140;
    if (file_call(3, fd, (u64)&byte, 1, 0) != 1 || byte != "rm"[pass] ||
        file_call(4, 2, 0, 0, 0)) return 141;
  }
  return file_call(6, fd, 0, 0, 0) ? 142 : 37;
}

static int exec_probe(void) {
  u64 target = (u64)"/bin/c05prog";
  unsigned short st[72];
  if (file_call(338, target, (u64)st, 0, 0) || st[2] != 0100111 ||
      file_call(340, target, 1, 0, 0) != -14 ||
      file_call(470, -2, target, (u64)st, 0) || st[2] != 0100111 ||
      file_call(33, target, 1, 0, 0) || file_call(33, target, 0, 0, 0) ||
      file_call(33, target, 2, 0, 0) != -13 ||
      file_call(33, (u64)"/other/c05prog", 1, 0, 0) != -2 ||
      file_call(338, (u64)"c05prog", (u64)st, 0, 0) != -2 ||
      file_call(33, (u64)"sample/message", 1, 0, 0) != -13) return 155;
  long parent = current_pid();
  for (int pass = 0; pass < 2; pass++) {
    long child = file_call(2, 0, 0, 0, 0);
    if (child < 0) return 150;
    if (current_pid() != parent) {
      const char *argv[] = {"new-name", pass ? "second" : "first", 0};
      const char *env[] = {"NEW=value", 0};
      u64 name = (u64)"/bin/c05prog";
      if (file_call(59, (u64)"/missing", (u64)argv, (u64)env, 0) != -2 ||
          file_call(59, name, 1, (u64)env, 0) != -14 ||
          file_call(59, name, (u64)argv, 1, 0) != -14) return 151;
      file_call(59, name, (u64)argv, (u64)env, 0);
      return 152;
    }
    unsigned status = 0;
    if (file_call(7, child, (u64)&status, 0x12, 0) != child ||
        status != 37*256 || current_pid() != parent) return 153;
  }
  return 37;
}
