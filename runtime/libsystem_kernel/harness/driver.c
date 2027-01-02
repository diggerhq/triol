/* L04 test harness, EL0 driver (test configuration only). Apache-2.0, original code.
 * Calls the generated library at its load address (gen.h, syms.ld) and reports each check
 * as a "L04 T PASS|FAIL <name>" line. Sweeps print one line per table plus one line per
 * failing entry, so a transcript stays short and names what broke.
 *
 * The MIG request and reply bytes below are written by hand from the wire format described
 * in README.md (header, optional body + port descriptors, NDR record, packed data); they
 * are not produced by tools/gen.py, so a generator bug cannot agree with itself here. */
#include "common.h"
#include "gen.h"
#include "l06_tsd_stub.h"

u64 call_checked(u64 fn, u64 a0, u64 a1, u64 a2, u64 *flags);
u64 ctl(u64 op, u64 a0, u64 a1);
typedef i32 kern_return_t;

static u64 failures;
static u8 scratch[16384 + 64] __attribute__((aligned(16)));
static u32 cnt[4];

struct sweep_row { kern_return_t (*fn)(void); u32 id; const char *name; };
#include "sweep.h"

/* MIG routines called directly (C names = Mach-O names minus one underscore, syms.ld). */
void mig_put_reply_port(u32);
u32 mig_get_reply_port(void);
kern_return_t mach_port_insert_member(u32, u32, u32);
kern_return_t mach_memory_entry_ownership(u32, u32, u32, u32);
kern_return_t mach_port_extract_member(u32, u32, u32);
kern_return_t mach_port_destroy(u32, u32);
kern_return_t task_info(u32, u32, void *, u32 *);
kern_return_t host_info(u32, u32, void *, u32 *);
kern_return_t _host_page_size(u32, u64 *);
kern_return_t mach_vm_allocate(u32, u64 *, u64, u32);

static int seq(const char *a, const char *b) {
  while (*a && *a == *b) { a++; b++; }
  return *a == *b;
}

static void say(const char *a, const char *b, const char *c) {
  char line[200];
  u64 n = 0;
  for (const char *p = a; *p && n < sizeof line; p++) line[n++] = *p;
  for (const char *p = b; *p && n < sizeof line; p++) line[n++] = *p;
  for (const char *p = c; *p && n < sizeof line; p++) line[n++] = *p;
  ctl(CTL_PRINT, (u64)line, n);
}

static void check(const char *name, int ok) {
  if (!ok) failures++;
  say(ok ? "PASS " : "FAIL ", name, "");
}

static const char *dec(u64 v) {
  static char b[24];
  int i = 23;
  b[23] = 0;
  do { b[--i] = (char)('0' + v % 10); v /= 10; } while (v);
  return &b[i];
}

static struct kstat kst(void) {
  struct kstat s;
  ctl(CTL_STAT, (u64)&s, 0);
  return s;
}

static void script(struct script *s, u64 x16, u64 carry, u64 x0) {
  s->want_x16 = x16;
  s->check_args = 0;
  s->carry = carry;
  s->x0 = x0;
  s->result_x1 = 0;
  s->resume_after_exit = 0;
  s->armed = 1;
  ctl(CTL_SCRIPT, (u64)s, 0);
}

static i32 *lib_error(void) {
  u64 fl;
  return (i32 *)call_checked(ADDR___error, 0, 0, 0, &fl);
}

/* Check the actual six argument registers at the trap boundary. Successful
 * results use pre-filled buffers because this harness scripts return values. */
int proc_listallpids(void *, int);
int proc_pidinfo(int, int, u64, void *, int);
int proc_pidpath(int, void *, u32);

static void proc_trap(struct script *s, u64 call, u64 pid, u64 flavor, u64 arg,
                      void *buffer, u64 size, u64 carry, u64 result) {
  script(s, 336, carry, result);
  s->check_args = 6;
  s->want_x0 = call;
  s->want_x1 = pid;
  s->want_x2 = flavor;
  s->want_x3 = arg;
  s->want_x4 = (u64)buffer;
  s->want_x5 = size;
}

static void proc_vector(void) {
  struct script s;
  i32 *err = lib_error();
  proc_trap(&s, 1, 1, 0, 0, 0, 0, 0, 88);
  check("proc_list_estimate", proc_listallpids(0, 0) == 22 && !s.armed);
  proc_trap(&s, 1, 1, 0, 0, scratch, 16, 0, 12);
  check("proc_list_count", proc_listallpids(scratch, 16) == 3 && !s.armed);
  proc_trap(&s, 1, 1, 0, 0, scratch, 1, 1, 12);
  check("proc_list_error", !proc_listallpids(scratch, 1) && *err == 12 && !s.armed);
  u64 token = 0x123456789abcdef0ul;
  proc_trap(&s, 2, 37, 3, token, scratch, 136, 0, 136);
  check("proc_info_bytes", proc_pidinfo(37, 3, token, scratch, 136) == 136 && !s.armed);
  proc_trap(&s, 2, 37, 3, 0, scratch, 136, 1, 3);
  check("proc_info_error", !proc_pidinfo(37, 3, 0, scratch, 136) && *err == 3 && !s.armed);
  u64 before = kst().nsvc;
  check("proc_path_small", !proc_pidpath(37, scratch, 1023) && *err == 12);
  check("proc_path_large", !proc_pidpath(37, scratch, 4097) && *err == 84);
  check("proc_path_no_trap", kst().nsvc == before);
  scratch[0] = '/'; scratch[1] = 'a'; scratch[2] = 0;
  proc_trap(&s, 2, 37, 11, 0, scratch, 4096, 0, 0);
  check("proc_path_length", proc_pidpath(37, scratch, 4096) == 2 && !s.armed);
  proc_trap(&s, 2, 37, 11, 0, 0, 1024, 1, 14);
  check("proc_path_fault", !proc_pidpath(37, 0, 1024) && *err == 14 && !s.armed);
  for (int i = 0; i < 1024; ++i) scratch[i] = 'a';
  scratch[1024] = 0;
  proc_trap(&s, 2, 37, 11, 0, scratch, 1024, 0, 0);
  check("proc_path_unterminated", !proc_pidpath(37, scratch, 1024) && *err == 84 && !s.armed);
}

/* -- errno vector: named BSD entry points, raw result -> C result ------------------------ */
struct evec { const char *name; u64 addr; u64 nr; };
static const struct evec ev[] = {
    {"write", ADDR_write, NR_write},
    {"write$NOCANCEL", ADDR_write_NOCANCEL, NR_write_nocancel},
    {"read", ADDR_read, NR_read},
    {"close", ADDR_close, NR_close},
    {"close$NOCANCEL", ADDR_close_NOCANCEL, NR_close_nocancel},
    {"__open", ADDR___open, NR_open},
    {"getpid", ADDR_getpid, NR_getpid},
    {"__mmap", ADDR___mmap, NR_mmap},
};

static void errno_vector(void) {
  struct script s;
  u64 fl, all = 0;
  i32 *err = lib_error();
  check("errno_main_is_library_static", (u64)err == ERRNO_STATIC);
  for (u64 i = 0; i < sizeof ev / sizeof ev[0]; i++) {
    const struct evec *e = &ev[i];
    struct { u64 carry, x0, ret; i32 want_errno; const char *what; } rows[] = {
        {1, 9, (u64)-1, 9, "c1_ebadf"},
        {1, 78, (u64)-1, 78, "c1_enosys"},
        {1, 0x7fffffff, (u64)-1, 0x7fffffff, "c1_errno_low32"},
        {0, 0, 0, 555, "c0_zero"},
        {0, (u64)-1, (u64)-1, 555, "c0_all_ones_is_success"},
        {0, (u64)-4095, (u64)-4095, 555, "c0_linux_range_is_success"},
        {0, 0x100000007ul, 0x100000007ul, 555, "c0_x0_untouched"},
    };
    int ok = 1;
    for (u64 j = 0; j < sizeof rows / sizeof rows[0]; j++) {
      *err = 555;
      script(&s, e->nr, rows[j].carry, rows[j].x0);
      s.check_args = 1;
      s.want_x0 = 0x1000 + j;
      s.want_x1 = 0x2000 + j;
      s.want_x2 = 0x3000 + j;
      struct kstat k0 = kst();
      u64 r = call_checked(e->addr, 0x1000 + j, 0x2000 + j, 0x3000 + j, &fl);
      all |= fl;
      if (r != rows[j].ret || *err != rows[j].want_errno || s.armed || kst().mismatches != k0.mismatches) {
        ok = 0;
        say("FAIL errno_", e->name, rows[j].what);
      }
    }
    say(ok ? "PASS " : "FAIL ", "errno_vector_", e->name);
    if (!ok) failures++;
  }
  check("errno_vector_registers_preserved", all == 0);
}

/* -- errno through TSD slot 1 (L04-1) ----------------------------------------------------
 * Two stub threads (tests/l06_tsd_stub.h) stand for L06 threads; switching TPIDRRO_EL0 is
 * what the kernel does on a context switch. For each thread: __error() must return the
 * int* in slot 1, every failing call must store through it, and slot 1 must still hold the
 * pointer afterwards. The other thread's errno and the static word must not move. A launch
 * TSD whose slot 1 is still NULL falls back to the static word. */
static struct stub_thread th_a, th_b, th_launch;

static int tsd_intact(const struct stub_thread *t, u64 sig, u64 slot1) {
  return t->sig == sig && t->guard == 0x6a6a6a6a && t->tsd[STUB_TSD_ERRNO] == slot1 &&
         t->tsd[STUB_TSD_MIG_REPLY] == 0 && t->tsd[3] == 0;
}

static void errno_tsd_vector(void) {
  struct script s;
  u64 fl, all = 0;
  i32 *stat = (i32 *)ERRNO_STATIC;
  stub_thread_init(&th_a, 0xa11ce);
  stub_thread_init(&th_b, 0xb0b);
  stub_launch_tsd_init(&th_launch, 0x1a);
  *stat = 777;

  struct stub_thread *ts[2] = {&th_a, &th_b};
  const char *tn[2] = {"a ", "b "};
  int ptr_ok = 1, kept = 1, vec_ok = 1;
  for (u64 t = 0; t < 2; t++) {
    struct stub_thread *me = ts[t], *other = ts[1 - t];
    ctl(CTL_TPIDRRO, (u64)me->tsd, 0);
    i32 *err = lib_error();
    if (err != &me->err_no) { ptr_ok = 0; say("FAIL errno_tsd_error_ptr_thread_", tn[t], "__error"); }
    other->err_no = 4242;
    for (u64 i = 0; i < sizeof ev / sizeof ev[0]; i++) {
      const struct evec *e = &ev[i];
      struct { u64 carry, x0, ret; i32 want; } rows[] = {
          {1, 9 + t, (u64)-1, (i32)(9 + t)},
          {1, 0x7fffffff, (u64)-1, 0x7fffffff},
          {1, 0xffffffff00000023ul, (u64)-1, 0x23},
          {0, 0, 0, 555},
          {0, (u64)-1, (u64)-1, 555},
      };
      int row_kept = 1, row_ok = 1;
      for (u64 j = 0; j < sizeof rows / sizeof rows[0]; j++) {
        me->err_no = 555;
        script(&s, e->nr, rows[j].carry, rows[j].x0);
        u64 r = call_checked(e->addr, 0x1000 + j, 0x2000 + j, 0x3000 + j, &fl);
        all |= fl;
        int k = tsd_intact(me, t ? 0xb0b : 0xa11ce, (u64)&me->err_no);
        row_kept &= k;
        row_ok &= !(r != rows[j].ret || me->err_no != rows[j].want || other->err_no != 4242 || *stat != 777 ||
                    s.armed || (k && *lib_error() != rows[j].want));
        me->tsd[STUB_TSD_ERRNO] = (u64)&me->err_no; /* repair so each row starts clean */
      }
      if (!row_kept) { kept = 0; say("FAIL errno_tsd_slot1_word_thread_", tn[t], e->name); }
      if (!row_ok) { vec_ok = 0; say("FAIL errno_tsd_thread_", tn[t], e->name); }
    }
  }
  check("errno_tsd_error_is_slot1_pointer", ptr_ok);
  check("errno_tsd_slot1_word_kept", kept);
  check("errno_tsd_vector_two_threads", vec_ok);

  /* Launch TSD before libpthread: slot 1 NULL -> static word; slot 1 stays NULL. */
  ctl(CTL_TPIDRRO, (u64)th_launch.tsd, 0);
  i32 *err = lib_error();
  th_a.err_no = th_b.err_no = 4242;
  script(&s, NR_close, 1, 9);
  u64 r = call_checked(ADDR_close, 0, 0, 0, &fl);
  all |= fl;
  check("errno_tsd_null_slot1_uses_static", (u64)err == ERRNO_STATIC && r == (u64)-1 && *stat == 9 &&
        tsd_intact(&th_launch, 0x1a, 0) && th_launch.tsd[STUB_TSD_SELF] == (u64)th_launch.tsd &&
        th_a.err_no == 4242 && th_b.err_no == 4242);

  /* Back to no TSD: the static word again. */
  ctl(CTL_TPIDRRO, 0, 0);
  *stat = 0;
  script(&s, NR_read, 1, 35);
  r = call_checked(ADDR_read, 0, 0, 0, &fl);
  all |= fl;
  check("errno_tsd_zero_tpidrro_uses_static", (u64)lib_error() == ERRNO_STATIC && r == (u64)-1 && *stat == 35 &&
        th_a.err_no == 4242 && th_b.err_no == 4242);
  check("errno_tsd_registers_preserved", all == 0);
}

/* -- sweeps over every generated entry point ------------------------------------------- */
static void bsd_sweep(void) {
  struct script s;
  u64 fl, all = 0, bad = 0, nstub = 0, nuns = 0;
  i32 *err = lib_error();
  for (u64 i = 0; i < BSD_ROWS; i++) {
    const struct bsdrow *b = &bsd[i];
    struct kstat k0 = kst();
    if (b->kind == 1) { /* unsupported: brk #0x4c04, never a svc */
      call_checked(b->addr, 0, 0, 0, &fl);
      struct kstat k1 = kst();
      if (k1.unsupported != k0.unsupported + 1 || k1.nsvc != k0.nsvc) { bad++; say("FAIL bsd_unsupported ", b->name, ""); }
      nuns++;
      continue;
    }
    if (b->kind == 2) continue; /* exit: its own launch */
    u64 e = 1 + (u64)(b->nr * 7 % 105);
    *err = 555;
    script(&s, (u64)b->nr, 1, e);
    s.check_args = 1;
    i32 pair[4] = {-7, -8, -9, -10};
    s.want_x0 = b->nr == 42 ? (u64)&pair[1] : (u64)b->nr;
    s.want_x1 = ~(u64)b->nr;
    /* Supply a non-null sentinel. The two-argument clock stub must discard it. */
    s.want_x2 = b->nr == 116 ? 0 : 0x5a;
    u64 r = call_checked(b->addr, s.want_x0, ~(u64)b->nr, 0x5a, &fl);
    all |= fl;
    int ok = r == (u64)-1 && *err == (i32)e && !s.armed;
    *err = 555;
    script(&s, (u64)b->nr, 0, 0x100000000ul | (u64)b->nr);
    if (b->nr == 42) {
      ok = ok && pair[1] == -8 && pair[2] == -9;
      s.result_x1 = 57;
      r = call_checked(b->addr, (u64)&pair[1], 2, 3, &fl);
      ok = ok && !r && pair[0] == -7 && pair[1] == 42 && pair[2] == 57 && pair[3] == -10;
    } else {
      r = call_checked(b->addr, 1, 2, 3, &fl);
      ok = ok && r == (0x100000000ul | (u64)b->nr);
    }
    all |= fl;
    ok = ok && *err == 555 && !s.armed;
    u64 calls = 2;
    if (b->nr == 2) {
      script(&s, 2, 0, 1200);
      s.result_x1 = 1;
      r = call_checked(b->addr, 0, 0, 0, &fl);
      all |= fl;
      ok = ok && !r && *err == 555 && !s.armed;
      calls++;
    }
    struct kstat k1 = kst();
    ok = ok && k1.nsvc == k0.nsvc + calls && k1.mismatches == k0.mismatches;
    if (!ok) { bad++; say("FAIL bsd ", b->name, ""); }
    nstub++;
  }
  say(bad ? "FAIL " : "PASS ", "bsd_sweep stubs=", dec(nstub));
  say(bad ? "FAIL " : "PASS ", "bsd_sweep unsupported=", dec(nuns));
  if (bad) failures++;
  check("bsd_sweep_registers_preserved", all == 0);
}

static void mach_sweep(void) {
  struct script s;
  u64 fl, all = 0, bad = 0;
  i32 *err = lib_error();
  for (u64 i = 0; i < MACH_ROWS; i++) {
    const struct machrow *m = &mach[i];
    struct kstat k0 = kst();
    int ok = 1;
    for (u64 c = 0; c < 2; c++) { /* carry from the kernel must be ignored either way */
      *err = 555;
      u64 v = 0xfeed0000ul + (u64)(-m->nr) + (c << 32);
      script(&s, (u64)m->nr, c, v);
      s.check_args = 1;
      s.want_x0 = 0x11;
      s.want_x1 = 0x22;
      s.want_x2 = 0x33;
      u64 r = call_checked(m->addr, 0x11, 0x22, 0x33, &fl);
      all |= fl;
      ok = ok && r == v && *err == 555 && !s.armed;
    }
    struct kstat k1 = kst();
    ok = ok && k1.nsvc == k0.nsvc + 2 && k1.mismatches == k0.mismatches;
    if (!ok) { bad++; say("FAIL mach ", m->name, ""); }
  }
  say(bad ? "FAIL " : "PASS ", "mach_sweep traps=", dec(MACH_ROWS));
  if (bad) failures++;
  check("mach_sweep_registers_preserved", all == 0);
}

static const struct migmaxrow *migmax_of(const char *name) {
  for (u64 i = 0; i < MIGMAX_ROWS; i++)
    if (seq(migmax[i].name, name)) return &migmax[i];
  return 0;
}

static void mig_sweep(void) {
  u64 bad = 0, fl;
  for (u64 i = 0; i < SWEEP_ROWS; i++) {
    const struct sweep_row *r = &sweep[i];
    const struct migmaxrow *mx = migmax_of(r->name);
    struct kstat k0 = kst();
    cnt[0] = 0;
    kern_return_t kr = r->fn();
    struct kstat k1 = kst();
    int ok = mx && kr == SWEEP_RC && k1.nmsg == k0.nmsg + 1 && k1.last_id == r->id &&
             k1.last_option == 3 && k1.last_send <= mx->req_max && k1.last_rcv_size == mx->rep_max + 8 &&
             k1.mismatches == k0.mismatches;
    if (!ok) { bad++; say("FAIL mig ", r->name, ""); }
  }
  say(bad ? "FAIL " : "PASS ", "mig_sweep routines=", dec(SWEEP_ROWS));
  if (bad) failures++;
  bad = 0;
  for (u64 i = 0; i < MIGU_ROWS; i++) {
    struct kstat k0 = kst();
    call_checked(migu[i].addr, 0x103, 0, 0, &fl);
    struct kstat k1 = kst();
    if (k1.unsupported != k0.unsupported + 1 || k1.nmsg != k0.nmsg) { bad++; say("FAIL mig_unsupported ", migu[i].name, ""); }
  }
  say(bad ? "FAIL " : "PASS ", "mig_sweep unsupported=", dec(MIGU_ROWS));
  if (bad) failures++;
}

/* -- byte-exact MIG checks --------------------------------------------------------------- */
#define W(v) (u8)(v), (u8)((v) >> 8), (u8)((v) >> 16), (u8)((u32)(v) >> 24)
#define NDR 0, 0, 0, 0, 1, 0, 0, 0
#define REPLY_HDR(size, id) W(0x12), W(size), W(0), W(0), W(0), W(id), NDR

static struct migscript ms;

static void serve(const u8 *want, u64 want_len, const u8 *reply, u64 reply_len) {
  ms.nkr = 0;
  ms.want = want;
  ms.want_len = want_len;
  ms.reply = reply;
  ms.reply_len = reply_len;
  ms.final_kr = 0;
  ms.armed = 1;
  ctl(CTL_MIG, (u64)&ms, 0);
}

static int kernel_clean(struct kstat k0) { return kst().mismatches == k0.mismatches && !ms.armed; }

/* task_info(task 0x203, flavor 18, info, *Cnt): task id 3400 + 5, task_info_t = array[*:94]. */
static const u8 ti_req10[] = {W(0x1513), W(40), W(FAKE_TASK), W(0), W(0), W(3405), NDR, W(18), W(10)};
static const u8 ti_req1[] = {W(0x1513), W(40), W(FAKE_TASK), W(0), W(0), W(3405), NDR, W(18), W(1)};
static const u8 ti_req94[] = {W(0x1513), W(40), W(FAKE_TASK), W(0), W(0), W(3405), NDR, W(18), W(94)};
static const u8 ti_ok[] = {REPLY_HDR(48, 3505), W(0), W(2), W(0x11111111), W(0x22222222)};
static const u8 ti_err[] = {REPLY_HDR(36, 3505), W(5)};
static const u8 ti_badsize[] = {REPLY_HDR(52, 3505), W(0), W(2), W(0x11111111), W(0x22222222), W(0)};
static const u8 ti_badid[] = {REPLY_HDR(48, 3506), W(0), W(2), W(0x11111111), W(0x22222222)};
static const u8 ti_died[] = {REPLY_HDR(48, 71), W(0), W(2), W(0x11111111), W(0x22222222)};
static const u8 ti_cnt95[] = {REPLY_HDR(44, 3505), W(0), W(95), W(0x11111111), W(0x22222222)};
/* host_info(host 0x203, flavor 1, info, *Cnt): mach_host id 200, host_info_t = array[*:68]. */
static const u8 hi_req[] = {W(0x1513), W(40), W(FAKE_TASK), W(0), W(0), W(200), NDR, W(1), W(68)};
static const u8 hi_ok[] = {REPLY_HDR(44, 300), W(0), W(1), W(0x33333333)};
static const u8 hi_badid[] = {REPLY_HDR(44, 301), W(0), W(1), W(0x33333333)};
static const u8 hi_died[] = {REPLY_HDR(44, 71), W(0), W(1), W(0x33333333)};
/* _host_page_size(host, *vm_size_t): id 202, 8-byte out value packed at offset 36. */
static const u8 hp_req[] = {W(0x1513), W(32), W(FAKE_TASK), W(0), W(0), W(202), NDR};
static const u8 hp_ok[] = {REPLY_HDR(44, 302), W(0), W(0x4000), W(0)};
/* mach_vm_allocate(map, *addr, size, flags): id 4800, 64-bit fields 4-byte packed. */
static const u8 va_req[] = {W(0x1513), W(52), W(FAKE_TASK), W(0), W(0), W(4800), NDR,
                            W(0x55667788), W(0x11223344), W(0x4000), W(0), W(1)};
static const u8 va_ok[] = {REPLY_HDR(44, 4900), W(0), W(0x00004000), W(0x1)};

static void mig_exact(void) {
  u32 buf[100], n;
  struct kstat k0;
  kern_return_t kr;

  for (int i = 0; i < 100; i++) buf[i] = 0xaaaaaaaa;
  k0 = kst();
  n = 10;
  serve(ti_req10, sizeof ti_req10, ti_ok, sizeof ti_ok);
  kr = task_info(FAKE_TASK, 18, buf, &n);
  struct kstat k1 = kst();
  check("mig_task_info_request_bytes_and_reply", kr == 0 && n == 2 && buf[0] == 0x11111111 &&
        buf[1] == 0x22222222 && buf[2] == 0xaaaaaaaa && kernel_clean(k0));
  check("mig_task_info_options_and_sizes", k1.last_option == 3 && k1.last_send == 40 && k1.last_rcv_size == 24 + 8 + 4 + 4 + 94 * 4 + 8);
  u32 rp = *(u32 *)REPLY_STATIC;
  check("mig_reply_port_cached_in_static_slot", rp >= FAKE_REPLY_BASE && k1.reply_ports == k0.reply_ports + 1);
  k0 = kst();
  mig_put_reply_port(rp);
  u32 cached = mig_get_reply_port();
  k1 = kst();
  check("mig_put_preserves_static_reply", cached == rp && *(u32 *)REPLY_STATIC == rp &&
        k1.nsvc == k0.nsvc && k1.unsupported == k0.unsupported);

  for (int i = 0; i < 100; i++) buf[i] = 0xaaaaaaaa;
  n = 1;
  k0 = kst();
  serve(ti_req1, sizeof ti_req1, ti_ok, sizeof ti_ok);
  kr = task_info(FAKE_TASK, 18, buf, &n);
  check("mig_task_info_countinout_overflow", kr == -307 && n == 2 && buf[0] == 0x11111111 && buf[1] == 0xaaaaaaaa && kernel_clean(k0));

  n = 500;
  k0 = kst();
  serve(ti_req94, sizeof ti_req94, ti_err, sizeof ti_err);
  kr = task_info(FAKE_TASK, 18, buf, &n);
  check("mig_task_info_count_clamped_and_retcode", kr == 5 && n == 500 && kernel_clean(k0));

  struct { const char *name; const u8 *reply; u64 len; kern_return_t want; } bad[] = {
      {"mig_task_info_bad_size", ti_badsize, sizeof ti_badsize, -300},
      {"mig_task_info_reply_mismatch", ti_badid, sizeof ti_badid, -301},
      {"mig_task_info_server_died", ti_died, sizeof ti_died, -308},
      {"mig_task_info_count_over_max", ti_cnt95, sizeof ti_cnt95, -300},
  };
  for (u64 i = 0; i < sizeof bad / sizeof bad[0]; i++) {
    n = 10;
    buf[0] = 0xaaaaaaaa;
    k0 = kst();
    serve(ti_req10, sizeof ti_req10, bad[i].reply, bad[i].len);
    kr = task_info(FAKE_TASK, 18, buf, &n);
    check(bad[i].name, kr == bad[i].want && n == 10 && buf[0] == 0xaaaaaaaa && kernel_clean(k0));
  }

  /* Transport errors: a send error keeps the reply port; a receive error drops it. */
  n = 10;
  k0 = kst();
  serve(ti_req10, sizeof ti_req10, ti_ok, sizeof ti_ok);
  ms.nkr = 1;
  ms.kr[0] = 0x10000003; /* MACH_SEND_INVALID_DEST */
  kr = task_info(FAKE_TASK, 18, buf, &n);
  k1 = kst();
  check("mig_send_error_returned_port_kept", kr == 0x10000003 && k1.modrefs == k0.modrefs && *(u32 *)REPLY_STATIC == rp);
  ms.armed = 0;
  ctl(CTL_MIG, 0, 0);

  k0 = kst();
  serve(ti_req10, sizeof ti_req10, ti_ok, sizeof ti_ok);
  ms.nkr = 1;
  ms.kr[0] = 0x10004003; /* MACH_RCV_TIMED_OUT */
  kr = task_info(FAKE_TASK, 18, buf, &n);
  k1 = kst();
  check("mig_rcv_error_deallocates_reply_port", kr == 0x10004003 && k1.modrefs == k0.modrefs + 1 &&
        k1.modref_task == FAKE_TASK && k1.modref_port == rp && k1.modref_right == 1 &&
        (u32)k1.modref_delta == 0xffffffffu && *(u32 *)REPLY_STATIC == 0);
  ms.armed = 0;
  ctl(CTL_MIG, 0, 0);

  n = 10;
  k0 = kst();
  serve(ti_req10, sizeof ti_req10, ti_ok, sizeof ti_ok);
  kr = task_info(FAKE_TASK, 18, buf, &n);
  k1 = kst();
  u32 rp2 = *(u32 *)REPLY_STATIC;
  check("mig_new_reply_port_after_rcv_error", kr == 0 && k1.reply_ports == k0.reply_ports + 1 && rp2 != rp && rp2 != 0 && kernel_clean(k0));

  n = 10;
  k0 = kst();
  serve(ti_req10, sizeof ti_req10, ti_ok, sizeof ti_ok);
  ms.nkr = 1;
  ms.kr[0] = 0x10000007; /* MACH_SEND_INTERRUPTED: whole message retried */
  kr = task_info(FAKE_TASK, 18, buf, &n);
  k1 = kst();
  check("mach_msg_retries_send_interrupted", kr == 0 && n == 2 && k1.nmsg == k0.nmsg + 2 && k1.last_option == 3 && kernel_clean(k0));

  n = 10;
  k0 = kst();
  serve(ti_req10, sizeof ti_req10, ti_ok, sizeof ti_ok);
  ms.nkr = 1;
  ms.kr[0] = 0x10004005; /* MACH_RCV_INTERRUPTED: only the receive is retried */
  kr = task_info(FAKE_TASK, 18, buf, &n);
  k1 = kst();
  check("mach_msg_retries_rcv_only", kr == 0 && n == 2 && k1.nmsg == k0.nmsg + 2 && k1.last_option == 2 && k1.last_send == 0 && !ms.armed);

  /* host_info: the reply id is checked (negative control for the mig_reply_id mutant). */
  n = 68;
  k0 = kst();
  serve(hi_req, sizeof hi_req, hi_ok, sizeof hi_ok);
  kr = host_info(FAKE_TASK, 1, buf, &n);
  check("mig_host_info", kr == 0 && n == 1 && buf[0] == 0x33333333 && kernel_clean(k0));
  n = 68;
  buf[0] = 0;
  k0 = kst();
  serve(hi_req, sizeof hi_req, hi_badid, sizeof hi_badid);
  kr = host_info(FAKE_TASK, 1, buf, &n);
  check("mig_host_info_reply_mismatch", kr == -301 && buf[0] == 0 && n == 68 && kernel_clean(k0));
  n = 68;
  k0 = kst();
  serve(hi_req, sizeof hi_req, hi_died, sizeof hi_died);
  kr = host_info(FAKE_TASK, 1, buf, &n);
  check("mig_host_info_server_died", kr == -308 && buf[0] == 0 && kernel_clean(k0));

  u64 ps = 0;
  k0 = kst();
  serve(hp_req, sizeof hp_req, hp_ok, sizeof hp_ok);
  kr = _host_page_size(FAKE_TASK, &ps);
  k1 = kst();
  check("mig_host_page_size", kr == 0 && ps == 0x4000 && k1.last_rcv_size == 44 + 8 && kernel_clean(k0));

  u64 addr = 0x1122334455667788ul;
  k0 = kst();
  serve(va_req, sizeof va_req, va_ok, sizeof va_ok);
  kr = mach_vm_allocate(FAKE_TASK, &addr, 0x4000, 1);
  check("mig_mach_vm_allocate_64bit_packing", kr == 0 && addr == 0x100004000ul && kernel_clean(k0));

  static const u8 destroy_req[] = {W(0x1513), W(36), W(FAKE_TASK), W(0), W(0),
                                   W(3205), NDR, W(0x12345678)};
  static const u8 destroyed[] = {REPLY_HDR(36, 3305), W(0)};
  static const u8 stale[] = {REPLY_HDR(36, 3305), W(15)};
  k0 = kst();
  serve(destroy_req, sizeof destroy_req, destroyed, sizeof destroyed);
  kr = mach_port_destroy(FAKE_TASK, 0x12345678);
  check("mig_destroy_name", kr == 0 && kst().last_rcv_size == 44 && kernel_clean(k0));
  k0 = kst();
  serve(destroy_req, sizeof destroy_req, stale, sizeof stale);
  kr = mach_port_destroy(FAKE_TASK, 0x12345678);
  check("mig_destroy_stale_name", kr == 15 && kernel_clean(k0));

  static const u8 add_req[] = {W(0x1513), W(40), W(FAKE_TASK), W(0), W(0),
                               W(3226), NDR, W(0x103), W(0x203)};
  static const u8 del_req[] = {W(0x1513), W(40), W(FAKE_TASK), W(0), W(0),
                               W(3227), NDR, W(0x103), W(0x203)};
  static const u8 added[] = {REPLY_HDR(36, 3326), W(0)};
  static const u8 missing[] = {REPLY_HDR(36, 3327), W(12)};
  k0 = kst();
  serve(add_req, sizeof add_req, added, sizeof added);
  kr = mach_port_insert_member(FAKE_TASK, 0x103, 0x203);
  check("mig_insert_member", kr == 0 && kst().last_rcv_size == 44 && kernel_clean(k0));
  k0 = kst();
  serve(del_req, sizeof del_req, missing, sizeof missing);
  kr = mach_port_extract_member(FAKE_TASK, 0x103, 0x203);
  check("mig_extract_absent", kr == 12 && kernel_clean(k0));

  static const u8 status_req[] = {W(0x1513), W(36), W(FAKE_TASK), W(0), W(0),
                                  W(3211), NDR, W(0x203)};
  u32 *members = (u32 *)0x4000;
  u32 count = 17;
  u8 status_rep[] = {W(0x80000012), W(56), W(0), W(0), W(0), W(3311),
                     W(1), W(0x8000), W(1), W(0x01000101), W(8), NDR, W(2)};
  for (unsigned i = 0; i < 6; i++) {
    u8 bad[sizeof status_rep];
    for (unsigned j = 0; j < sizeof bad; ++j) bad[j] = status_rep[j];
    if (i == 0) bad[39] = 0;
    if (i == 1) bad[24] = 2;
    if (i == 2) bad[40] = 4;
    if (i == 3) bad[55] = 0x40;
    if (i == 4) bad[48] = 0;
    k0 = kst();
    serve(status_req, sizeof status_req, bad, sizeof bad);
    kr = mach_port_get_set_status(FAKE_TASK, 0x203, &members, &count);
    check("mig_set_status", kernel_clean(k0) && kst().last_rcv_size == 64 &&
          (i == 5 ? kr == 0 && count == 2 && (u64)members == 0x100008000ul
                  : kr == -300 && count == 17 && (u64)members == 0x4000));
  }

  static const u8 space_req[] = {W(0x1513), W(24), W(FAKE_TASK), W(0), W(0), W(3223)};
  for (unsigned i = 0; i < 7; ++i) {
    u8 rep[] = {W(0x80000012), W(100), W(0), W(0), W(0), W(3323), W(2),
                W(0x8000), W(1), W(0x01000101), W(56),
                W(0), W(0), W(0x01000101), W(0), NDR,
                W(255), W(2), W(0), W(0), W(0), W(0), W(2), W(0)};
    if (i == 0) rep[24] = 1;
    if (i == 1) rep[40] = 28;
    if (i == 2) rep[55] = 0;
    if (i == 3) rep[96] = 1;
    if (i == 4) rep[64] = 0;
    if (i == 5) rep[35] = 1;
    u32 info[6] = {7}, *table = 0, *tree = (u32 *)4, nt = 5, nr = 6;
    k0 = kst();
    serve(space_req, sizeof space_req, rep, sizeof rep);
    kr = mach_port_space_info(FAKE_TASK, info, &table, &nt, &tree, &nr);
    check("mig_space_info", kernel_clean(k0) && kst().last_rcv_size == 108 &&
          (i == 6 ? !kr && info[0] == 255 && info[1] == 2 && (u64)table == 0x100008000ul &&
                    nt == 2 && !tree && !nr
                  : kr == -300 && info[0] == 7 && !table && nt == 5 && (u64)tree == 4 && nr == 6));
  }

  static const u8 limits_req[] = {W(0x1513), W(48), W(FAKE_TASK), W(0), W(0),
                                  W(3218), NDR, W(0x203), W(1), W(1), W(1)};
  static const u8 limits_ok[] = {REPLY_HDR(36, 3318), W(0)};
  u32 limit = 1;
  k0 = kst();
  serve(limits_req, sizeof limits_req, limits_ok, sizeof limits_ok);
  kr = mach_port_set_attributes(FAKE_TASK, 0x203, 1, &limit, 1);
  check("mig_set_queue_limit", kr == 0 && kst().last_rcv_size == 44 && kernel_clean(k0));
  k0 = kst();
  kr = mach_port_set_attributes(FAKE_TASK, 0x203, 1, &limit, 18);
  check("mig_limit_count", kr == -307 && kst().nmsg == k0.nmsg);

  /* mach_memory_entry_ownership(entry, owner, tag, flags): memory_entry 4900 + 2. Complex:
   * one COPY_SEND port descriptor for the owner task, then NDR, tag and flags (56 bytes). */
  static const u8 own_req[] = {W(0x80001513), W(56), W(0x1307), W(0), W(0), W(4902), W(1),
                               W(0x103), W(0), W(0x00130000), NDR, W(4), W(0)};
  static const u8 own_null[] = {W(0x80001513), W(56), W(0x1307), W(0), W(0), W(4902), W(1),
                                W(0), W(0), W(0x00130000), NDR, W(0xffffffff), W(0x80000001)};
  static const u8 own_ok[] = {REPLY_HDR(36, 5002), W(0)};
  static const u8 own_denied[] = {REPLY_HDR(36, 5002), W(8)};
  static const u8 own_badid[] = {REPLY_HDR(36, 5003), W(0)};
  static const u8 own_died[] = {REPLY_HDR(36, 71), W(0)};
  static const u8 own_long[] = {REPLY_HDR(40, 5002), W(0), W(0)};
  u8 own_cx[] = {REPLY_HDR(36, 5002), W(0)};
  own_cx[3] = 0x80;
  static const struct { const char *name; const u8 *rep; u64 len; kern_return_t want; } own[] = {
      {"mig_ownership_request_bytes", own_ok, sizeof own_ok, 0},
      {"mig_ownership_retcode", own_denied, sizeof own_denied, 8},
      {"mig_ownership_reply_mismatch", own_badid, sizeof own_badid, -301},
      {"mig_ownership_server_died", own_died, sizeof own_died, -308},
      {"mig_ownership_bad_size", own_long, sizeof own_long, -300},
  };
  for (unsigned i = 0; i < sizeof own / sizeof own[0]; i++) {
    k0 = kst();
    serve(own_req, sizeof own_req, own[i].rep, own[i].len);
    kr = mach_memory_entry_ownership(0x1307, 0x103, 4, 0);
    k1 = kst();
    check(own[i].name, kr == own[i].want && k1.last_id == 4902 && k1.last_option == 3 &&
          k1.last_send == 56 && k1.last_rcv_size == 36 + 8 && kernel_clean(k0));
  }
  k0 = kst();
  serve(own_req, sizeof own_req, own_cx, sizeof own_cx);
  kr = mach_memory_entry_ownership(0x1307, 0x103, 4, 0);
  check("mig_ownership_complex_reply", kr == -300 && kernel_clean(k0));
  k0 = kst();
  serve(own_null, sizeof own_null, own_ok, sizeof own_ok);
  kr = mach_memory_entry_ownership(0x1307, 0, 0xffffffffu, 0x80000001u);
  check("mig_ownership_null_owner_signed_args", kr == 0 && kernel_clean(k0));

  /* Per-thread reply port: a thread block gets its own, the main slot is untouched. */
  static u64 block[4] __attribute__((aligned(16)));
  block[0] = block[1] = block[2] = block[3] = 0;
  u32 main_rp = *(u32 *)REPLY_STATIC;
  ctl(CTL_TPIDRRO, (u64)block, 0);
  k0 = kst();
  serve(hp_req, sizeof hp_req, hp_ok, sizeof hp_ok);
  kr = _host_page_size(FAKE_TASK, &ps);
  serve(hp_req, sizeof hp_req, hp_ok, sizeof hp_ok);
  kern_return_t kr2 = _host_page_size(FAKE_TASK, &ps);
  k1 = kst();
  u32 trp = (u32)block[2];
  mig_put_reply_port(trp);
  cached = mig_get_reply_port();
  struct kstat returned = kst();
  check("mig_put_preserves_thread_reply", cached == trp && block[2] == trp &&
        returned.nsvc == k1.nsvc && returned.unsupported == k1.unsupported);
  ctl(CTL_TPIDRRO, 0, 0);
  check("mig_reply_port_per_thread", kr == 0 && kr2 == 0 && k1.reply_ports == k0.reply_ports + 1 &&
        trp >= FAKE_REPLY_BASE && trp != main_rp && *(u32 *)REPLY_STATIC == main_rp &&
        block[0] == 0 && (u32)(block[2] >> 32) == 0 && block[3] == 0);
}

void *voucher_mach_msg_adopt(void *msg);
void voucher_mach_msg_revert(void *state);

int __libkernel_voucher_init(const void *table);
int voucher_mach_msg_set(void *msg);

static void *voucher_seen, *restored;
static int test_set(void *msg) { voucher_seen = msg; return 1; }
static void wrong_slot(void *msg) { say("FAIL ", "voucher_clear_called", ""); }
static void *test_adopt(void *msg) {
  voucher_seen = msg;
  return (void *)0x123456789ul;
}
static void test_revert(void *state) { restored = state; }

static void voucher_callbacks(void) {
  static const struct {
    u64 version;
    int (*set)(void *);
    void (*clear)(void *);
    void *(*adopt)(void *);
    void (*revert)(void *);
  } ops = {1, test_set, wrong_slot, test_adopt, test_revert},
    old = {0, test_set, wrong_slot, test_adopt, test_revert}, empty = {1, 0, 0, 0, 0};
  u32 msg[6] = {0, 24};
  for (unsigned i = 0; i < 2; ++i) {
    check("voucher_inactive", !__libkernel_voucher_init(i ? &empty : &old) &&
          !voucher_mach_msg_set(msg) && (u64)voucher_mach_msg_adopt(msg) == ~0ul);
    voucher_mach_msg_revert((void *)~0ul);
    check("voucher_no_callback", !voucher_seen && !restored);
  }
  check("voucher_set", !__libkernel_voucher_init(&ops) &&
        voucher_mach_msg_set(msg) == 1 && voucher_seen == msg);
  voucher_seen = 0;
  msg[0] = 0x110000;
  msg[4] = 0x203;
  void *token = voucher_mach_msg_adopt(msg);
  check("voucher_adopt", voucher_seen == msg && (u64)token == 0x123456789ul);
  voucher_mach_msg_revert(token);
  check("voucher_revert", restored == token);
  check("voucher_reset", !__libkernel_voucher_init(0) && !voucher_mach_msg_set(msg));
}

static void voucher_vector(void) {
  u32 msg[6] = {0x80001200, 24, 0, 0x103, 0, 54};
  voucher_mach_msg_revert((void *)~0ul);
  for (u32 i = 0; i < 4; ++i) {
    msg[0] = 0x80001200 | (i < 2 ? 0 : i == 2 ? 0x20110000 : 0x20130000);
    msg[4] = i == 1 ? 0x12345678 : 0;
    void *state = voucher_mach_msg_adopt(msg);
    check("voucher_unchanged", (u64)state == ~0ul && msg[0] == 0x80001200 &&
          msg[1] == 24 && !msg[2] && msg[3] == 0x103 &&
          msg[4] == (i == 1 ? 0x12345678 : 0) && msg[5] == 54);
    voucher_mach_msg_revert(state);
  }
}

void el0_live_voucher(void) {
  u32 msg[6] = {0x110000, 24, 0, 0, 0x203, 0};
  voucher_mach_msg_adopt(msg);
  say("FAIL ", "live_voucher_returned", "");
}

void el0_bad_voucher(void) {
  u32 msg[6] = {0x120000, 24, 0, 0, 0, 0};
  voucher_mach_msg_adopt(msg);
  say("FAIL ", "bad_voucher_returned", "");
}

void el0_changed_state(void) {
  voucher_mach_msg_revert((void *)0xfffffffful);
  say("FAIL ", "changed_state_returned", "");
}

void el0_main(void) {
  voucher_vector();
  voucher_callbacks();
  errno_vector();
  errno_tsd_vector();
  proc_vector();
  bsd_sweep();
  mach_sweep();
  mig_exact();
  mig_sweep();
  struct kstat k = kst();
  check("kernel_notes_none", k.mismatches == 0);
  check("no_failures", failures == 0);
  u64 fl;
  call_checked(ADDR___exit, failures ? 1 : 0, 0, 0, &fl);
  say("FAIL ", "exit_returned", "");
}

/* __exit: full 64-bit x0 goes to the kernel, which keeps the low 32 bits. */
void el0_exit(void) {
  u64 fl;
  call_checked(ADDR___exit, 0xffffffff00000125ul, 0, 0, &fl);
  say("FAIL ", "exit_returned", "");
}

/* A kernel that resumes after exit: the library must stop (brk), never return. */
void el0_exit_resumed(void) {
  u64 fl;
  static struct script s;
  s.want_x16 = 1;
  s.check_args = 0;
  s.carry = 0;
  s.x0 = 0;
  s.resume_after_exit = 1;
  s.armed = 1;
  ctl(CTL_SCRIPT, (u64)&s, 0);
  call_checked(ADDR___exit, 3, 0, 0, &fl);
  say("FAIL ", "exit_resumed_returned", "");
}
