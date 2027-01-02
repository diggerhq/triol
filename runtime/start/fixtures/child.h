/* Signed EL0 single-child probe. No host-side process substitution. */
static volatile u64 private_word = 47;

static long query(u64 mib, u64 count, u64 dst, u64 len, u64 newp) {
  register u64 x0 __asm__("x0") = mib, x1 __asm__("x1") = count;
  register u64 x2 __asm__("x2") = dst, x3 __asm__("x3") = len;
  register u64 x4 __asm__("x4") = newp, x5 __asm__("x5") = newp ? 4 : 0;
  register long nr __asm__("x16") = 202;
  __asm__ volatile("svc #0x80\n\tcneg %0, %0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(nr) : "memory", "cc");
  return (long)x0;
}

static int sysctl_probe(void) {
  int mib[2] = {6, 7};
  u64 len = 0;
  int out[2] = {-1, 91};
  if (query((u64)mib, 2, 0, (u64)&len, 0) || len != 4 ||
      query((u64)mib, 2, (u64)out, (u64)&len, 0) || out[0] != 16384 ||
      out[1] != 91 || len != 4 || query(1, 2, 0, 0, 0) != -14 ||
      query((u64)mib, 13, 0, 0, 0) != -22 ||
      query((u64)mib, 2, 1, (u64)&len, 0) != -14 ||
      query((u64)mib, 2, 0, 1, 0) != -14 ||
      query((u64)mib, 2, 0, 0, (u64)out) != -1) return 188;
  len = 3;
  out[0] = 17;
  if (query((u64)mib, 2, (u64)out, (u64)&len, 0) != -12 ||
      out[0] != 17 || len != 3) return 189;
  mib[1] = 2;
  if (query((u64)mib, 2, 0, 0, 0) != -78) return 190;
  return 37;
}

static int redirect_probe(void) {
  int result = sysctl_probe();
  if (result != 37) return result;
  if (file_call(12, (u64)"sample", 0, 0, 0) ||
      file_call(12, (u64)"message", 0, 0, 0) != -20 ||
      file_call(12, (u64)"missing", 0, 0, 0) != -2 ||
      file_call(12, 1, 0, 0, 0) != -14) return 165;
  char cwd[9];
  long dir = file_call(5, (u64)".", 0, 0, 0);
  if (dir < 0 || file_call(92, dir, 50, 1, 0) != -14 ||
      file_call(406, dir, 50, (u64)cwd, 0) || file_call(6, dir, 0, 0, 0)) return 166;
  for (int i = 0; i < 8; ++i)
    if (cwd[i] != "/sample"[i]) return 167;
  u64 path = (u64)"redir";
  long saved = file_call(92, 1, 0, 10, 0);
  long fd = file_call(398, path, 0x601, 0666, 0);
  if (saved != 10 || fd < 3 || file_call(90, fd, 1, 0, 0) != 1 ||
      file_call(6, fd, 0, 0, 0) || file_call(4, 1, 1, 2, 0) != -14 ||
      file_call(397, 1, (u64)"one", 3, 0) != 3 ||
      file_call(90, saved, 1, 0, 0) != 1 || file_call(6, saved, 0, 0, 0) ||
      file_call(5, path, 0xa01, 0600, 0) != -17) return 156;
  fd = file_call(5, path, 0xa, 0, 0);
  char data[5];
  if (fd < 3 || file_call(4, fd, (u64)"!", 1, 0) != 1 ||
      file_call(199, fd, 0, 0, 0) || file_call(3, fd, (u64)data, 5, 0) != 4 ||
      data[0] != 'o' || data[1] != 'n' || data[2] != 'e' || data[3] != '!' ||
      file_call(6, fd, 0, 0, 0)) return 157;
  fd = file_call(5, path, 0x402, 0, 0);
  if (fd < 3 || file_call(3, fd, (u64)data, 1, 0) ||
      file_call(6, fd, 0, 0, 0)) return 158;
  return 0;
}

static int pipeline_probe(long parent) {
  register long r __asm__("x0"), w __asm__("x1");
  register long nr __asm__("x16") = 42;
  unsigned failed;
  __asm__ volatile("svc #0x80\n\tcset %w2, cs" : "=r"(r), "=r"(w), "=r"(failed)
                   : "r"(nr) : "memory", "cc");
  if (failed || r < 3 || w != r+1) return 168;
  long reader = r, writer = w;
  char data[4];
  if (file_call(3, reader, (u64)data, 4, 0) != -35) return 169;
  long first = file_call(2, 0, 0, 0, 0);
  if (current_pid() != parent) {
    if (file_call(6, reader, 0, 0, 0) || file_call(90, writer, 1, 0, 0) != 1 ||
        file_call(6, writer, 0, 0, 0) || file_call(397, 1, (u64)"pipe", 4, 0) != 4)
      return 170;
    return 11;
  }
  if (first < 0 || file_call(6, writer, 0, 0, 0)) return 171;
  long second = file_call(2, 0, 0, 0, 0);
  if (current_pid() != parent) {
    if (file_call(90, reader, 0, 0, 0) || file_call(6, reader, 0, 0, 0) ||
        file_call(3, 0, 1, 4, 0) != -14 || file_call(396, 0, (u64)data, 4, 0) != 4 ||
        data[0] != 'p' || data[1] != 'i' || data[2] != 'p' || data[3] != 'e' ||
        file_call(3, 0, (u64)data, 4, 0)) return 172;
    return 12;
  }
  unsigned status;
  if (second <= first || file_call(6, reader, 0, 0, 0) ||
      file_call(7, second, (u64)&status, 0, 0) != second || status != 12*256 ||
      file_call(7, first, (u64)&status, 0, 0) != first || status != 11*256) return 173;
  return 37;
}

static int queue_probe(long parent) {
  long ids[8];
  unsigned status;
  for (int i = 0; i < 8; ++i) {
    long child = file_call(2, 0, 0, 0, 0);
    if (child < 0) return 160;
    if (current_pid() != parent) {
      if (file_call(7, -1, 0, 0, 0) != -10 ||
          file_call(82, 0, i ? ids[0] : 0, 0, 0) ||
          file_call(81, 0, 0, 0, 0) != (i ? ids[0] : current_pid())) return 161;
      return 20+i;
    }
    ids[i] = child;
  }
  if (file_call(2, 0, 0, 0, 0) != -35 ||
      file_call(7, 0, 0, 0, 0) != -10 ||
      file_call(7, ids[5], 1, 0, 0) != -14 ||
      file_call(7, ids[5], (u64)&status, 0, 0) != ids[5] || status != 25*256 ||
      file_call(7, ids[5], 0, 0, 0) != -10) return 162;
  for (int i = 0; i < 8; ++i) {
    if (i == 5) continue;
    if (file_call(7, i % 2 ? -1 : -ids[0], (u64)&status, 0, 0) != ids[i] ||
        status != (unsigned)(20+i)*256) return 163;
  }
  return file_call(7, -1, 0, 0, 0) == -10 ? pipeline_probe(parent) : 164;
}

static u64 transfer(unsigned *msg, unsigned options, unsigned size, unsigned capacity, unsigned port) {
  register u64 x0 __asm__("x0") = (u64)msg, x1 __asm__("x1") = options;
  register u64 x2 __asm__("x2") = size, x3 __asm__("x3") = capacity;
  register u64 x4 __asm__("x4") = port, x5 __asm__("x5") = 0, x6 __asm__("x6") = 0;
  register long nr __asm__("x16") = -31;
  __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1) : "r"(x2), "r"(x3),
                   "r"(x4), "r"(x5), "r"(x6), "r"(nr) : "memory", "cc");
  return x0;
}

static u64 task_rpc(unsigned *msg, unsigned size, unsigned reply, unsigned capacity) {
  return transfer(msg,3,size,capacity,reply);
}

/* Check the task's own identity through independent Mach and BSD calls.
 * Reuse one reply right across all count and receive-size controls. */
static unsigned audit_version(void) {
  unsigned task = mach(-28, 0, 0), reply = mach(-26, 0, 0), version = 0;
  if (!task || !reply) return 0;
  for (unsigned i = 0; i < 4; ++i) {
    unsigned m[21] = {0x1513,40,task,reply,0,3405,0,1,15,i ? (i == 3 ? 9 : 8) : 7};
    m[20] = 0xcafe;
    u64 kr = task_rpc(m, 40, reply, i == 1 ? 79 : 80);
    if (m[20] != 0xcafe) return 0;
    if (i == 1) {
      if (kr != 0x10004004 || m[5] != 3405) return 0;
      continue;
    }
    if (kr || m[0] != 0x1200 || m[2] || m[3] != reply || m[4] ||
        m[5] != 3505 || m[6] || m[7] != 1) return 0;
    if (!i) {
      if (m[1] != 36 || m[8] != 4 || m[9] || m[10] != 8) return 0;
      continue;
    }
    if (m[1] != 72 || m[8] || m[9] != 8 || m[10] != ~0u ||
        m[11] != file_call(25,0,0,0,0) || m[12] != file_call(43,0,0,0,0) ||
        m[13] != file_call(24,0,0,0,0) || m[14] != file_call(47,0,0,0,0) ||
        !m[11] || !m[12] || m[15] != (unsigned)current_pid() || m[16] ||
        !m[17] || (version && m[17] != version) || m[18] || m[19] != 8) return 0;
    version = m[17];
  }
  /* A reply right cannot destroy itself. Drop only the task send ref here. */
  return mach(-18, task, task) ? 0 : version;
}

static int child_probe(void) {
  unsigned parent_version = audit_version();
  if (!parent_version) return 223;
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
      if (audit_version() != parent_version + 1 + pass) return 224;
      int redir = redirect_probe();
      if (redir) return redir;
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
        private_word != 47 || local != 11) return 138;
    if (parent_tid <= 0 || file_call(372, 0, 0, 0, 0) != parent_tid) return 144;
    long shared = file_call(5, (u64)"sample/redir", 0, 0, 0);
    if (shared < 3 || file_call(3, shared, (u64)&byte, 1, 0) ||
        file_call(6, shared, 0, 0, 0)) return 159;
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
    if (audit_version() != parent_version) return 225;
    if (file_call(3, fd, (u64)&byte, 1, 0) != 1 || byte != "rm"[pass] ||
        file_call(4, 2, 0, 0, 0)) return 141;
  }
  return file_call(6, fd, 0, 0, 0) ? 142 : queue_probe(parent);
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

static int vm_rpc(unsigned *msg, unsigned size, unsigned reply) {
  return task_rpc(msg, size, reply, 52) || msg[8];
}

/* Exercise the malloc region shape in both live exec address spaces. */
static int large_region(void) {
  unsigned task = mach(-28, 0, 0), reply = mach(-26, 0, 0);
  unsigned small[13] = {0x1513, 52, task, reply, 0, 4800, 0, 1, 0, 0, 1, 0, 1};
  if (vm_rpc(small, 52, reply) || small[9] != 0x20000000 || small[10] != 1) return 217;
  // A second tiny allocation with a high hint must leave space for a
  // large aligned reservation when the lower half has room for both.
  unsigned high[13] = {0x1513, 52, task, reply, 0, 4800, 0, 1, 0x2c000000, 1, 1, 0, 1};
  if (vm_rpc(high, 52, reply)) return 222;
  // Reproduce the high ANYWHERE hint and sizes from grep. Both mappings
  // used to occupy the second 128 MiB extent, blocking the next request.
  for (unsigned size = 0x100000; size <= 0x800000; size *= 8) {
    unsigned hinted[25] = {0x80001513, 100, task, reply, 0, 4811, 1, 0, 0, 19 << 16,
                           0, 1, 0x2e600000, 1, size, 0, size-1, 0,
                           0xc000001, 0, 0, 0, 3, 7, 1};
    if (vm_rpc(hinted, 100, reply) || hinted[10] != 1 ||
        hinted[9] < 0x20000000 || hinted[9] > 0x28000000 - size ||
        (hinted[9] & (size-1))) return 223;
  }
  for (int round = 0; round < 2; ++round) {
    unsigned region[25] = {0x80001513, 100, task, reply, 0, 4811, 1, 0, 0, 19 << 16,
                           0, 1, round ? 0x15600000 : 0x2e600000, 1, 0x8000000, 0, 0x7ffffff, 0,
                           0xc000001, 0, 0, 0, 3, 7, 1};
    if (vm_rpc(region, 100, reply) || region[9] != 0x28000000 || region[10] != 1) return 218;
    volatile unsigned char *p = (void *)0x128000000ul;
    if (p[0] || p[0x7ffffff]) return 219;
    p[0] = 61;
    p[0x7ffffff] = 83;
    if (p[0] != 61 || file_call(74, (u64)p + 0x4000000, 1, 0, 0) ||
        file_call(116, (u64)p + 0x4000000, 0, 0, 0) != -14 ||
        file_call(74, (u64)p + 0x4000000, 1, 3, 0) ||
        file_call(116, (u64)p + 0x4000000, 0, 0, 0)) return 220;
    if (round) break;
    unsigned release[13] = {0x1513, 48, task, reply, 0, 4801, 0, 1, 0x28000000, 1, 0x8000000, 0};
    if (vm_rpc(release, 48, reply) || file_call(116, (u64)p, 0, 0, 0) != -14) return 221;
  }
  return 0;
}

#include "delivery.h"
#include "task_name.h"

static int stream_stage(char mode) {
  // W and Q are the first and second fork/exec pairs of this boot.
  unsigned version = audit_version();
  if (!version || ((mode == 'W' || mode == 'w') && version != 3) || (mode == 'Q' && version != 5) ||
      (mode == 'q' && version != 6)) return 226;
  int err = large_region();
  if (err) return err;
  char buf[1024];
  long me = current_pid();
  private_word = me;
  if (mode == 'Q' || mode == 'q') {
    unsigned total = 0;
    for (;;) {
      long n = file_call(396, 0, (u64)buf, 733, 0);
      if (n < 0 || n > 733 || private_word != (u64)me || current_pid() != me) return 200;
      if (!n) return audit_version() == version && total == 32*1024 ? 24 : 201;
      for (long j = 0; j < n; ++j, ++total)
        if (buf[j] != 'A' + total/1024) return 202;
    }
  }
  unsigned service = 0, endpoint = 0;
  if (mode == 'W' || mode == 'w') {
    if (!check_live_name(file_call(39,0,0,0,0),1)) return 239;
    service = bootstrap();
    endpoint = mach(-26,0,0);
    unsigned m[25];
    if (!service || !endpoint || transfer(m,0x03000102,0,100,service) != 0x10004002 ||
        send_right(service,101,endpoint,20)) return 229;
  }
  if (mode == 'N' && file_call(92, 1, 4, 4, 0)) return 203;
  for (unsigned i = 0; i < 32; ++i) {
    for (int j = 0; j < 1024; ++j) buf[j] = 'A' + i;
    long n = file_call(397, 1, (u64)buf, 1024, 0);
    if (i == 4 && mode == 'N') return n == -35 ? 25 : 204;
    if (i == 4 && mode == 'E') return n == -32 ? 26 : 205;
    if (n != 1024 || private_word != (u64)me || current_pid() != me) return 206;
  }
  if (mode == 'w') {
    // The launcher's receive right died on replacement, even in transit.
    if (take_right(endpoint,102,0,file_call(39,0,0,0,0),1) != ~0u ||
        send_right(service,103,endpoint,20) != 0x10000003) return 125;
    return audit_version() == version ? 23 : 227;
  }
  if (take_right(endpoint,102,0,file_call(39,0,0,0,0),1) != service ||
      send_right(service,103,endpoint,20)) return 230;
  return audit_version() == version ? 23 : 227;
}

static int stream_probe(void) {
  unsigned service = publish_port(), peer = 0, sender = 0;
  if (!service) return 231;
  unsigned name = 0;
  long parent = current_pid();
  for (int pass = 0; pass < 3; ++pass) {
    register long r __asm__("x0"), w __asm__("x1");
    register long nr __asm__("x16") = 42;
    unsigned failed;
    __asm__ volatile("svc #0x80\n\tcset %w2, cs" : "=r"(r), "=r"(w), "=r"(failed)
                     : "r"(nr) : "memory", "cc");
    if (failed || r < 3 || w != r+1) return 207;
    long reader = r, writer = w;
    long first = file_call(2, 0, 0, 0, 0);
    if (current_pid() != parent) {
      unsigned data[25];
      if (transfer(data,0x03000102,0,100,service) != 0x10004002 || !bootstrap()) return 233;
      if (!pass) {
        unsigned before = check_live_name(current_pid(),2);
        if (!before || send_right(bootstrap(),100,before,19)) return 240;
      }
      const char *args[] = {"stream", pass == 0 ? "W" : pass == 1 ? "N" : "E", 0};
      if (file_call(6, reader, 0, 0, 0) || file_call(90, writer, 1, 0, 0) != 1 ||
          file_call(6, writer, 0, 0, 0) || file_call(82, 0, 0, 0, 0)) return 208;
      file_call(59, (u64)"/bin/c05prog", (u64)args, (u64)(args+2), 0);
      return 209;
    }
    if (first < 0 || file_call(6, writer, 0, 0, 0)) return 210;
    unsigned status = 0;
    long ready = file_call(7, first, (u64)&status, 1, 0);
    if (pass == 1) {
      if (ready != first || status != 25*256 || file_call(6, reader, 0, 0, 0)) return 211;
      continue;
    }
    if (ready != 0) return 212;
    if (!pass) {
      sender = first;
      // Same PID, new image. The pre-exec task-name right has died.
      if (take_right(service,100,0,first,2) != ~0u) return 241;
      name = check_live_name(first,3);
      if (!name) return 242;
      peer = take_right(service,101,1,first,3);
      if (!peer || peer == ~0u || send_right(peer,102,service,19)) return 232;
    }
    if (pass == 2) {
      // Another fork/exec writer occupies the old writer's slot now.
      unsigned replacement = check_live_name(first,9);
      if (!replacement || replacement == name || !gone(name,sender) ||
          mach(-18,mach(-28,0,0),replacement)) return 245;
    }
    if (!pass || pass == 2) {
      long second = file_call(2, 0, 0, 0, 0);
      if (current_pid() != parent) {
        if (pass == 2) return 24; /* early exit without reading */
#ifdef C05_PEER_PROBE
        // Force the second argument block onto a different aligned SP.
        const char *args[] = {"stream-reader-with-long-argv-zero", "Q", 0};
#else
        const char *args[] = {"stream", "Q", 0};
#endif
        if (file_call(90, reader, 0, 0, 0) || file_call(6, reader, 0, 0, 0) ||
            file_call(82, 0, first, 0, 0)) return 213;
        file_call(59, (u64)"/bin/c05prog", (u64)args, (u64)(args+2), 0);
        return 214;
      }
      if (second <= first || file_call(7, second, (u64)&status, 0, 0) != second ||
          status != 24*256) return 215;
    }
    if (file_call(6, reader, 0, 0, 0) || file_call(7, -first, (u64)&status, 0, 0) != first ||
        status != (pass ? 26u : 23u)*256 || private_word != 47) return 216;
    if (!pass && !gone(name,sender)) return 243;
    if (!pass && send_right(peer,104,service,19) != 0x10000003) return 234;
  }
  // Other processes have reused the writer's IPC slots since it exited.
  unsigned m[25];
  if (!gone(name,sender) || mach(-18,mach(-28,0,0),name)) return 244;
  if (take_right(service,103,2,sender,3) != ~0u ||
      send_right(peer,104,service,19) != 0x10000003 ||
      transfer(m,0x03000102,0,100,service) != 0x10004003) return 235;
  return 37;
}
