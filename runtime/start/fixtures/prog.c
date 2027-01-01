/* C05 fixture executable /bin/c05prog (original, Apache-2.0). Ordinary compiled C with
 * FP and SIMD code, one initializer and imports from two dylibs. It reports what the
 * startup handed it on stdout, in a form that does not depend on the slide, and returns
 * 37 when every check passes. argv[1] selects a mode: "store-write" writes to the
 * read-only image store (must fault), "status=N" returns N. */
typedef unsigned long u64;
typedef long ssize_t;
typedef unsigned long size_t;
ssize_t write(int, const void *, size_t);
int getpid(void);
void store_write_probe(volatile void *p);
u64 trap_probe(void);

struct fix_state {
  long order, lib_seen, argc;
  char **argv, **envp, **apple;
  const void *vars;
  long pid;
};
struct fix_state *fix_state(void);

/* Imports are called through bound pointers, not stubs: classic ld64.lld stubs put a rebase
 * and a lazy bind on the same __la_symbol_ptr slot, which A12 refuses (duplicate_fixup). */
static ssize_t (*volatile const p_write)(int, const void *, size_t) = write;
static int (*volatile const p_getpid)(void) = getpid;
static struct fix_state *(*volatile const p_fix_state)(void) = fix_state;
#define write p_write
#define getpid p_getpid

struct tvars {
  const void *mh;
  int *argc;
  char ***argv;
  char ***envp;
  const char **progname;
};

u64 entry_state[6]; /* sp, x18, x29, x30, fpcr, fpsr at main entry (prog.S) */
static long exe_seen;
static int init_same, vars_ok;

__attribute__((constructor)) static void exe_init(int argc, char **argv, char **envp, char **apple,
                                                  const struct tvars *vars) {
  struct fix_state *f = p_fix_state();
  exe_seen = f->order + 1;
  f->order++;
  init_same = argc == f->argc && argv == f->argv && envp == f->envp && apple == f->apple &&
              (const void *)vars == f->vars;
  vars_ok = vars && *vars->argc == argc && *vars->argv == argv && *vars->envp == envp &&
            *vars->progname == argv[0];
}

static char out[8192];
static size_t used;
static int ok = 1;

static void putb(char c) {
  if (used < sizeof out) out[used++] = c;
}
static void put(const char *s) {
  while (*s) putb(*s++);
}
static void putesc(const char *s) {
  static const char hx[] = "0123456789abcdef";
  for (; *s; s++) {
    unsigned char c = (unsigned char)*s;
    if (c >= 0x20 && c < 0x7f && c != '\\') {
      putb((char)c);
    } else {
      putb('\\');
      putb('x');
      putb(hx[c >> 4]);
      putb(hx[c & 15]);
    }
  }
}
static void putu(u64 v) {
  char t[24];
  int n = 0;
  do t[n++] = (char)('0' + v % 10); while ((v /= 10) && n < 24);
  while (n) putb(t[--n]);
}
static void puthex(u64 v) {
  static const char hx[] = "0123456789abcdef";
  put("0x");
  int started = 0;
  for (int i = 60; i >= 0; i -= 4) {
    unsigned d = (v >> i) & 15;
    if (d || started || i == 0) {
      putb(hx[d]);
      started = 1;
    }
  }
}
static void raw(const char *k, u64 v) {
  put(k);
  putb('=');
  puthex(v);
  putb('\n');
}
static void kv(const char *k, u64 v, int good) {
  put(k);
  putb('=');
  putu(v);
  putb('\n');
  if (!good) ok = 0;
}
static int prefix(const char *s, const char *p) {
  while (*p)
    if (*s++ != *p++) return 0;
  return 1;
}
static u64 parse_hex(const char *s) {
  u64 v = 0;
  if (!prefix(s, "0x")) return 0;
  for (s += 2; *s; s++) {
    char c = *s;
    unsigned d = c >= '0' && c <= '9' ? (unsigned)(c - '0') : c >= 'a' && c <= 'f' ? (unsigned)(c - 'a' + 10) : 99;
    if (d > 15) return 0;
    v = v << 4 | d;
  }
  return v;
}
static u64 parse_dec(const char *s) {
  u64 v = 0;
  for (; *s >= '0' && *s <= '9'; s++) v = v * 10 + (u64)(*s - '0');
  return v;
}

typedef float v4f __attribute__((vector_size(16)));
typedef int v4i __attribute__((vector_size(16)));

__attribute__((noinline)) static double fp_work(int n) {
  double s = 0.0;
  for (int i = 0; i <= n; i++) s += 1.5 * i - 0.25;
  return s / 2.0;
}
__attribute__((noinline)) static int simd_work(int n) {
  v4f a = {1.0f * n, 2.0f, 3.0f, 4.0f}, b = {0.5f, 0.25f, 0.125f, 2.0f};
  v4f c = a * b + a;
  v4i d = (v4i){(int)c[0], (int)c[1], (int)c[2], (int)c[3]} ^ (v4i){n, n, n, n};
  return d[0] + d[1] + d[2] + d[3];
}

int cmain(int argc, char **argv, char **envp, char **apple) {
  u64 store = 0;
  put("c05 start\n");
  kv("argc", (u64)argc, argc >= 1);
  for (int i = 0; i < argc; i++) {
    put("argv[");
    putu((u64)i);
    put("]=");
    putesc(argv[i]);
    putb('\n');
  }
  kv("argv_terminated", argv[argc] == 0, argv[argc] == 0);
  int ne = 0;
  while (envp[ne]) {
    put("env=");
    putesc(envp[ne]);
    putb('\n');
    ne++;
  }
  kv("envc", (u64)ne, 1);
  int na = 0;
  for (; apple[na]; na++) {
    if (prefix(apple[na], "tirol_store=")) {
      store = parse_hex(apple[na] + 12);
      const unsigned char *m = (const unsigned char *)store;
      int magic = store && m[0] == 'T' && m[1] == 'S' && m[2] == 'T' && m[3] == '0';
      kv("apple_tirol_store_magic", magic, magic);
    } else {
      put("apple=");
      putesc(apple[na]);
      putb('\n');
    }
  }
  kv("applec", (u64)na, na >= 1);
  kv("main_sp_mod16", entry_state[0] & 15, (entry_state[0] & 15) == 0);
  kv("main_x18", entry_state[1], entry_state[1] == 0);
  kv("main_lr_nonzero", entry_state[3] != 0, entry_state[3] != 0);
  /* Raw addresses; the driver maps each into its image ("dyld:__TEXT+0x..") and checks it. */
  raw("main_lr", entry_state[3]);
  /* main is entered from the startup's call frame: sp equals the frame pointer it was
     handed (the startup's depth below stack_top is the compiler's, not the contract's). */
  kv("main_sp_is_caller_frame", entry_state[0] == entry_state[2], entry_state[0] == entry_state[2]);
  raw("argv0_at", (u64)argv[0]);
  raw("bound_write", (u64)p_write);
  raw("bound_fix_state", (u64)p_fix_state);
  kv("main_fpcr", entry_state[4], entry_state[4] == 0);
  kv("main_fpsr", entry_state[5], entry_state[5] == 0);
  int depth = 0, aligned = 1;
  for (const u64 *fp = (const u64 *)entry_state[2]; fp && depth < 16; fp = (const u64 *)fp[0]) {
    aligned &= ((u64)fp & 15) == 0;
    depth++;
  }
  kv("frame_chain_ends", depth < 16, depth < 16 && aligned);
  struct fix_state *f = p_fix_state();
  kv("init_lib_seen", (u64)f->lib_seen, f->lib_seen == 1);
  kv("init_exe_seen", (u64)exe_seen, exe_seen == 2);
  kv("init_args_match_main", init_same && f->argc == argc && f->argv == argv && f->envp == envp && f->apple == apple,
     init_same && f->argc == argc && f->argv == argv && f->envp == envp && f->apple == apple);
  kv("init_vars_ok", (u64)vars_ok, vars_ok);
  double d = fp_work(argc + 9);
  double want = 0.0;
  for (int i = 0; i <= argc + 9; i++) want += 1.5 * i - 0.25;
  want /= 2.0;
  kv("fp_scalar_ok", d == want && d > 0.0, d == want && d > 0.0);
  int sv = simd_work(argc);
  kv("simd_value", (u64)(unsigned)sv, 1);
  u64 changed = trap_probe();
  kv("trap_changed_regs", changed, changed == 0);
  int p1 = getpid(), p2 = getpid();
  kv("getpid_stable_positive", p1 > 0 && p1 == p2, p1 > 0 && p1 == p2);
  kv("init_pid_matches", f->pid == p1, f->pid == p1);
  put("status_candidate=");
  puthex(ok ? 37 : 1);
  putb('\n');
  write(1, out, used);
  if (argc > 1 && prefix(argv[1], "store-write")) {
    write(2, "store-write\n", 12);
    store_write_probe((volatile void *)store);
    return 2;
  }
  if (argc > 1 && prefix(argv[1], "status=")) return (int)parse_dec(argv[1] + 7);
  return ok ? 37 : 1;
}
