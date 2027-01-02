/* L01 test harness, EL0 side (test configuration only). Apache-2.0.
 * The guest program: registers images, reaches thread-local variables through
 * descriptors exactly as compiled Darwin code does (ldr thunk; blr; x0 in and out), runs
 * four preempted threads (made by bsdthread_create through K01, see el0.c) and checks
 * every value per thread. Only the initial thread prints; lines are "L01 T ..." and vectors/v0.txt pins them. */
#include "common.h"
#include "../guest/tlv.h"
/* f and its expected bits must round the same way: no fused multiply-add in either. */
#pragma STDC FP_CONTRACT OFF

u64 ctl(u64 op, u64 a0, u64 a1, u64 a2);
void *call_tlv_checked(struct tlv_descriptor *d, u64 *bad);

/* A compiled access: the compiler assumes only x0, x16, x17, x30 and flags change. */
static inline void *T(struct tlv_descriptor *d) {
  register struct tlv_descriptor *x0 __asm__("x0") = d;
  __asm__ volatile("ldr x16, [x0]\n\tblr x16" : "+r"(x0) : : "x16", "x17", "x30", "cc", "memory");
  return (void *)x0;
}

/* ---- printing (initial thread only) ----------------------------------------------- */
static char line[160];
static u64 pos;
static void add(const char *s) { while (*s && pos < sizeof line) line[pos++] = *s++; }
static void addhex(u64 v) {
  char b[17];
  int i = 16;
  b[16] = 0;
  do { b[--i] = "0123456789abcdef"[v & 15]; v >>= 4; } while (v && i);
  add("0x");
  add(&b[i]);
}
static void adddec(u64 v) {
  char b[21];
  int i = 20;
  b[20] = 0;
  do { b[--i] = (char)('0' + v % 10); v /= 10; } while (v);
  add(&b[i]);
}
static void flush(void) {
  ctl(CTL_PRINT, (u64)line, pos, 0);
  pos = 0;
}
static void say(const char *s) { add(s); flush(); }
static void check(const char *what, int ok) {
  add(what);
  add(ok ? " ok" : " FAIL");
  flush();
}

/* ---- image A: 16 initialized bytes, 48 zero bytes, 16-byte aligned ----------------- */
#define MAGIC 0x4c30315f544c5631ul
/* Both template words are nonzero, so copying only part of init_size is caught. */
#define C0 0x3e8ul /* the counter's initial value */
static const u64 a_init[2] = {MAGIC, C0};
static struct tlv_descriptor dA[3] = {
    {(void *(*)(struct tlv_descriptor *))_tlv_bootstrap, 0, 0},  /* u64 magic */
    {(void *(*)(struct tlv_descriptor *))_tlv_bootstrap, 0, 8},  /* u64 counter */
    {(void *(*)(struct tlv_descriptor *))_tlv_bootstrap, 0, 16}, /* u8 buf[48] */
};
#define A_MAGIC (&dA[0])
#define A_COUNT (&dA[1])
#define A_BUF (&dA[2])
/* ---- image B: one zeroed word in a page-aligned block ------------------------------ */
static struct tlv_descriptor dB = {(void *(*)(struct tlv_descriptor *))_tlv_bootstrap, 0, 0};
/* ---- image J: jq's own descriptors and template, from ttlv's blob ------------------ */
static struct tlv_descriptor *dJ;
static u64 nJ;

#define ITER 20000
#define BOOT ((void *(*)(struct tlv_descriptor *))_tlv_bootstrap)

struct wres {
  u64 ok, addr, done_checks, mixed;
};
static volatile struct wres res[MAX_THREADS];
/* Last worker to reach the in-loop yield: tells a worker that another one's FP loop ran
   while it was switched out (the FP check is only meaningful then). */
static volatile u64 last_w;
/* Bits of each worker's expected f, computed by the initial thread before any worker
   runs. Recomputing it in the worker would use d registers (the loop constants too), and a
   kernel that does not switch them sends both f and the recomputation to the same +inf. */
static volatile u64 expect[MAX_THREADS];
static u64 fp_bits(u64 w) {
  double f = (double)w;
  for (u64 i = 0; i < ITER; i++) f = f * 1.0000001 + 1.0;
  union { double d; u64 u; } b = {f};
  return b.u;
}
static volatile u64 dlog[64];
static volatile u64 ndlog;

static void dtor(void *obj) {
  u64 v = *(u64 *)T(A_COUNT);
  u64 i = __atomic_fetch_add(&ndlog, 1, __ATOMIC_RELAXED);
  if (i < 64) dlog[i] = ((u64)obj << 32) | v;
}

static void worker(u64 arg) {
  u64 w = arg & 0xff, mode = arg >> 8;
  u64 bad = 0, ok = 1;
  u64 *cnt = call_tlv_checked(A_COUNT, &bad); /* first touch: slow path */
  ok &= bad == 0;
  u64 *magic = T(A_MAGIC);
  u8 *buf = T(A_BUF);
  ok &= *cnt == C0 && *magic == MAGIC;
  for (int i = 0; i < 48; i++) ok &= buf[i] == 0;
  if (dJ) {
    int *x = T(&dJ[0]);
    *x += 1;
    ok &= *(int *)T(&dJ[0]) == 1;
  }
  u64 *bw = T(&dB);
  ok &= ((u64)bw & 4095) == 0 && *bw == 0;
  *bw = w;
  double f = (double)w;
  for (u64 i = 0; i < ITER; i++) {
    u64 *c = T(A_COUNT);
    *c += 1;
    f = f * 1.0000001 + 1.0; /* kept in d registers across the calls */
    ((u8 *)T(A_BUF))[i % 48] = (u8)w;
    if (i % 1000 == 999) {
      ok &= *(u64 *)T(A_COUNT) == C0 + i + 1;
      u8 *b = T(A_BUF);
      for (int k = 0; k < 48; k++) ok &= b[k] == w;
      ok &= *(u64 *)T(&dB) == w;
      ok &= call_tlv_checked(A_COUNT, &bad) == cnt && bad == 0;
      res[w].done_checks++;
      last_w = w;
      ctl(CTL_YIELD, 0, 0, 0);
      if (last_w != w) res[w].mixed++;
    }
  }
  union { double d; u64 u; } fb = {f};
  ok &= fb.u == expect[w];
  ok &= T(A_COUNT) == cnt && *cnt == C0 + ITER;
  _tlv_atexit(dtor, (void *)((w << 8) | 1));
  _tlv_atexit(dtor, (void *)((w << 8) | 2));
  res[w].addr = (u64)cnt;
  res[w].ok = ok ? 1 : 2;
  if (mode != 1) _tlv_exit();
}

/* FPSR.QC is sticky and does not affect arithmetic. The parent clears it
 * before spawn. The worker sets it before publishing completion, so join
 * guarantees a switch back even if no timer interrupt hits the FP loop. */
#define FPSR_QC (1ul << 27)
static void reuse_worker(u64 w) {
  u64 ok = *(u64 *)T(A_COUNT) == C0 && *(u64 *)T(A_MAGIC) == MAGIC && *(u64 *)T(&dB) == 0;
  u8 *b = T(A_BUF);
  for (int k = 0; k < 48; k++) ok &= b[k] == 0;
  res[w].ok = ok ? 1 : 2;
  _tlv_exit();
  __asm__ volatile("msr fpsr, %0" : : "r"(FPSR_QC) : "memory");
}

static void join(u64 tid) { ctl(CTL_JOIN, tid, 0, 0); }

static int same(const struct tlv_descriptor *d, void *thunk, u64 key, u64 off) {
  return (void *)d->thunk == thunk && d->key == key && d->offset == off;
}

static void registration(void) {
  struct tlv_descriptor n[2];
  int rejected = 0, unchanged = 0;
  struct {
    u64 t1, off1, init, size, align, key0;
  } cases[] = {
      {0x1234, 0, 0, 64, 4, 0},          /* second thunk is not _tlv_bootstrap */
      {0, 64, 0, 64, 4, 0},              /* second offset == size */
      {0, 0, 0, 64, 13, 0},              /* alignment 2^13 */
      {0, 0, 65, 64, 4, 0},              /* init_size > size */
      {0, 0, 0, 0, 4, 0},                /* empty template */
      {0, 0, 0, 64, 4, 0x70},            /* first key already set */
  };
  for (u64 i = 0; i < sizeof cases / sizeof cases[0]; i++) {
    n[0].thunk = BOOT;
    n[0].key = cases[i].key0;
    n[0].offset = 0;
    n[1].thunk = cases[i].t1 ? (void *(*)(struct tlv_descriptor *))cases[i].t1 : BOOT;
    n[1].key = 0;
    n[1].offset = cases[i].off1;
    long r = tirol_tlv_register(a_init, cases[i].init, cases[i].size, cases[i].align, n, 2);
    rejected += r == TLV_EINVAL;
    unchanged += same(&n[0], BOOT, cases[i].key0, 0);
  }
  add("register rejects ");
  adddec((u64)rejected);
  add("/6, descriptors unchanged ");
  adddec((u64)unchanged);
  add("/6");
  flush();
}

static void launch1(void) {
  say("L01 guest TLV runtime");
  registration();

  long ka = tirol_tlv_register(a_init, sizeof a_init, 64, 4, dA, 3);
  long kb = tirol_tlv_register(0, 0, 8, 12, &dB, 1);
  add("image A key ");
  addhex((u64)ka);
  add(", image B key ");
  addhex((u64)kb);
  flush();
  int rewritten = 1;
  for (int i = 0; i < 3; i++) rewritten &= same(&dA[i], (void *)tlv_get_addr, (u64)ka, (u64)i * (i ? 8 : 0));
  rewritten &= same(&dB, (void *)tlv_get_addr, (u64)kb, 0);
  check("descriptors rewritten to tlv_get_addr with their key", rewritten);

  /* jq: template and descriptors exactly as in the untouched binary (ttlv --blob). */
  const u64 *blob = (const u64 *)JQ_BLOB_ADDR;
  if (blob[0] == 0x0000000042564c54ul && blob[1] == 0) {
    u64 size = blob[2], init = blob[3], align = blob[4];
    nJ = blob[5];
    const u8 *ib = (const u8 *)&blob[6];
    dJ = (struct tlv_descriptor *)(ib + ((init + 7) & ~7ul));
    for (u64 i = 0; i < nJ; i++) dJ[i].thunk = BOOT; /* what the chained bind does */
    long kj = tirol_tlv_register(ib, init, size, align, dJ, nJ);
    add("jq template size ");
    adddec(size);
    add(" init ");
    adddec(init);
    add(" align 2^");
    adddec(align);
    add(", descriptors ");
    adddec(nJ);
    add(", key ");
    addhex((u64)kj);
    flush();
    int *x = T(&dJ[0]); /* c.tlv_access: __thread int x = 0; x += 1 in main */
    *x += 1;
    check("c.tlv_access jq descriptor in the initial thread: x == 1", *(int *)T(&dJ[0]) == 1);
  } else {
    say("jq blob absent FAIL");
  }

  u64 bad = 0;
  u64 *mc = call_tlv_checked(A_COUNT, &bad);
  check("initial thread slow path keeps x1-x15 x18-x29 q0-q31", bad == 0 && *mc == C0);
  *mc = 42;
  T(&dB);
  u64 base = tirol_tlv_arena_in_use();
  u64 ticks0 = ctl(CTL_TICKS, 0, 0, 0);

  u64 tid[5];
  for (u64 w = 1; w <= 6; w++) expect[w] = fp_bits(w); /* 5 and 6: negative control */
  for (u64 w = 1; w <= 4; w++) tid[w] = ctl(CTL_SPAWN, (u64)worker, w, (u64)-1);
  for (u64 w = 1; w <= 4; w++) join(tid[w]);
  int ok = 1, distinct = 1;
  u64 mixed = 0;
  for (u64 w = 1; w <= 4; w++) {
    ok &= res[w].ok == 1 && res[w].done_checks == ITER / 1000;
    mixed += res[w].mixed;
    distinct &= res[w].addr != (u64)mc;
    for (u64 v = w + 1; v <= 4; v++) distinct &= res[w].addr != res[v].addr;
  }
  check("per-thread values, 4 preempted threads x 20000 updates", ok && mixed > 0);
  check("each thread has its own block", distinct);
  check("initial thread's value untouched by the threads", *mc == 42);
  check("threads were preempted by the timer", ctl(CTL_TICKS, 0, 0, 0) > ticks0);
  int lifo = ndlog == 8;
  for (u64 w = 1; w <= 4; w++) {
    int seen2 = 0, order = 0;
    for (u64 i = 0; i < ndlog && i < 64; i++) {
      u64 who = dlog[i] >> 32, val = dlog[i] & 0xffffffff;
      if (who >> 8 != w) continue;
      lifo &= val == C0 + ITER;
      if ((who & 0xff) == 2) seen2 = 1;
      if ((who & 0xff) == 1) order = seen2;
    }
    lifo &= order;
  }
  check("_tlv_atexit destructors ran newest first and saw their thread's value", lifo);
  check("_tlv_exit freed every block and entry", tirol_tlv_arena_in_use() == base);

  res[1].ok = 0;
  __asm__ volatile("msr fpsr, xzr" : : : "memory");
  u64 r = ctl(CTL_SPAWN, (u64)reuse_worker, 1, (u64)-1);
  join(r);
  u64 fpsr;
  __asm__ volatile("mrs %0, fpsr" : "=r"(fpsr) : : "memory");
  check("worker FPSR.QC isolated across join", !(fpsr & FPSR_QC));
  check("a new thread on reused memory starts from the template", res[1].ok == 1);
  check("teardown of that thread freed it too", tirol_tlv_arena_in_use() == base);

  /* Negative control: two threads given one TSD share one TLV block. The same
   * per-thread value test must catch it. */
  res[5].ok = res[6].ok = 0;
  u64 a = ctl(CTL_SPAWN, (u64)worker, 5 | (1 << 8), (u64)-1);
  u64 b = ctl(CTL_SPAWN, (u64)worker, 6 | (1 << 8), a);
  join(a);
  join(b);
  check("negative control: a shared TLV block is caught by the per-thread value test",
        res[5].ok == 2 || res[6].ok == 2);
  u64 bad_starts = 1, started = ctl(CTL_STARTS, (u64)&bad_starts, 0, 0);
  add("K01 bsdthread_create started ");
  adddec(started);
  add(" threads, TSD base and thread port set");
  add(bad_starts ? " FAIL" : " ok");
  flush();
  ctl(CTL_END, 0, 0, 0);
}

static void again(void *obj) { _tlv_atexit(again, obj); }

void el0_main(u64 launch) {
  switch (launch) {
  case 1:
    launch1();
    break;
  case 2: { /* descriptor never registered: thunk is still _tlv_bootstrap */
    static struct tlv_descriptor u = {BOOT, 0, 0};
    say("unregistered descriptor");
    T(&u);
    break;
  }
  case 3: { /* corrupt key */
    static struct tlv_descriptor k = {tlv_get_addr, 0x7f, 0};
    say("descriptor with an unregistered key");
    T(&k);
    break;
  }
  case 4: { /* block larger than the arena */
    static struct tlv_descriptor h = {BOOT, 0, 0};
    long kh = tirol_tlv_register(0, 0, TLV_ARENA_SIZE, 4, &h, 1);
    add("huge image key ");
    addhex((u64)kh);
    flush();
    T(&h);
    break;
  }
  case 5:
    say("destructor that re-registers itself");
    _tlv_atexit(again, 0);
    _tlv_exit();
    break;
  case 6: /* a K01 call it reports as unsupported: the same record, from the kernel */
    say("bsdthread_ctl, which K01 does not support");
    ctl(CTL_SYSCALL, 478, 0, 0);
    break;
  }
  say("not reached FAIL");
  ctl(CTL_END, 1, 0, 0);
}
