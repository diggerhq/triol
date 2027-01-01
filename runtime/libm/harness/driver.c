/* L12 test harness, EL0 side (test configuration only). Original, Apache-2.0.
 * Integer-only C (-mgeneral-regs-only): every library call goes through l12_call (tramp.S),
 * which moves bit patterns in and out of d0..d2/x0. For each function of the batch it
 * sweeps the vector records and prints one line:
 *   L12 F <name> n= skip= u0= u1= u2= u4= u16= u1k= ubig= bad= zs= aux= max= worst= hash=
 * u<k> counts results within k ULP (and above the previous bucket); ubig is above 1024 ULP;
 * bad is a NaN/non-NaN or integer mismatch; zs a wrong sign of zero; aux a wrong second
 * output; max the largest ULP distance and worst its record index; hash is FNV-1a over
 * every output (NaNs canonical). Batch 0 also runs directed fenv / misc / trap checks. */
#include "common.h"
#include "gen.h"

void l12_call(u64 fn, const u64 in[5], u64 out[3]);

static u64 ctl(u64 op, u64 a, u64 b) {
  register u64 x0 __asm__("x0") = a;
  register u64 x1 __asm__("x1") = b;
  register u64 x16 __asm__("x16") = op;
  __asm__ volatile("svc #0x7e" : "+r"(x0) : "r"(x1), "r"(x16) : "memory");
  return x0;
}

static char line[512];
static u64 len;
static void s_(const char *s) { while (*s && len < sizeof line) line[len++] = *s++; }
static void d_(u64 v) {
  char b[21];
  int i = 20;
  b[20] = 0;
  do { b[--i] = (char)('0' + v % 10); v /= 10; } while (v);
  s_(&b[i]);
}
static void x_(u64 v) {
  char b[17];
  int i = 16;
  b[16] = 0;
  do { b[--i] = "0123456789abcdef"[v & 15]; v >>= 4; } while (v && i);
  s_("0x");
  s_(&b[i]);
}
static void kv(const char *k, u64 v) { s_(" "); s_(k); s_("="); d_(v); }
static void flush(void) { ctl(CTL_PRINT, (u64)line, len); len = 0; }

#define BAD_ULP (~0ul)
static u64 nbad, nzs;

/* ULP distance between two results of `width` bits (64 or 32). */
static u64 ulp(u64 got, u64 want, int width, int zs_any) {
  u64 sign = 1ul << (width - 1), mag = sign - 1;
  u64 inf = width == 64 ? 0x7ff0000000000000ul : 0x7f800000ul;
  int gn = (got & mag) > inf, wn = (want & mag) > inf;
  if (gn || wn) {
    if (gn && wn) return 0;
    nbad++;
    return BAD_ULP;
  }
  if ((got & mag) == 0 && (want & mag) == 0) {
    if (got != want && !zs_any) nzs++;
    return 0;
  }
  i64 g = (got & sign) ? -(i64)(got & mag) : (i64)got;
  i64 w = (want & sign) ? -(i64)(want & mag) : (i64)want;
  return g > w ? (u64)g - (u64)w : (u64)w - (u64)g;
}

static u64 canon(u64 v, int width) {
  if (width == 64 && (v & 0x7ffffffffffffffful) > 0x7ff0000000000000ul) return 0x7ff8000000000000ul;
  if (width == 32 && (v & 0x7fffffffu) > 0x7f800000u) return 0x7fc00000u;
  return v;
}

static u64 h;
static void hash(u64 v) {
  for (int i = 0; i < 8; i++) { h ^= (v >> (8 * i)) & 0xff; h *= 0x100000001b3ul; }
}

static void sweep(const struct fn *f) {
  const struct rec *r = (const struct rec *)f->data;
  u32 res = f->kind & RES_MASK, aux = f->kind & AUX_MASK;
  int width = (res == RES_F || res == RES_FF) ? 32 : 64;
  u64 b[7] = {0}, skip = 0, maxu = 0, worst = 0, naux = 0;
  nbad = nzs = 0;
#ifdef L12_DEBUG
  u64 zs0 = 0, ndbg = 0;
#endif
  h = 0xcbf29ce484222325ul;
  for (u64 i = 0; i < f->n; i++, r++) {
    u64 in[5] = {r->a, r->b, r->c, 0, 0}, out[3], auxv = 0;
    if (f->kind & ARG_X0_C) in[3] = r->c;
    if (f->kind & ARG_X0_PTR) in[3] = (u64)&auxv;
    l12_call(f->addr, in, out);
    u64 got = out[0];
    if (res == RES_I) got = (u64)(i64)(i32)(u32)out[2];
    else if (res == RES_L) got = out[2];
    else if (width == 32) got &= 0xffffffffu;
    u64 got2 = res == RES_DD ? out[1] : res == RES_FF ? out[1] & 0xffffffffu : 0;
    if (aux == AUX_I || aux == AUX_QUO) auxv = (u64)(i64)(i32)(u32)auxv;
    else if (aux == AUX_F) auxv &= 0xffffffffu;
    hash(res == RES_I || res == RES_L ? got : canon(got, width));
    if (res == RES_DD || res == RES_FF) hash(canon(got2, width));
    if (aux) hash(aux == AUX_D ? canon(auxv, 64) : aux == AUX_F ? canon(auxv, 32) : auxv);
    if (!(r->flags & R_SKIP_AUX)) {
      int ok = 1;
      if (aux == AUX_I) ok = auxv == r->aux;
      else if (aux == AUX_QUO) {
        i64 g = (i64)auxv, w = (i64)r->aux;
        /* C: sign of x/y and >= 3 low bits of the quotient's magnitude; a 0 cannot carry
         * the sign (musl keeps 31 bits, so multiples of 2^31 come back as 0). */
        ok = (g == 0 || (g < 0) == (w < 0)) && ((g < 0 ? -g : g) & 7) == ((w < 0 ? -w : w) & 7);
      } else if (aux == AUX_D) ok = canon(auxv, 64) == canon(r->aux, 64);
      else if (aux == AUX_F) ok = canon(auxv, 32) == canon(r->aux, 32);
      if (!ok) {
        naux++;
#ifdef L12_DEBUG
        if (naux <= 4) { s_("D aux "); d_(i); s_(" got="); x_(auxv); s_(" want="); x_(r->aux); flush(); }
#endif
      }
    }
    if (r->flags & R_SKIP) { skip++; continue; }
    u64 u;
    if (res == RES_I || res == RES_L) {
      u = got == r->want ? 0 : BAD_ULP;
      if (u) nbad++;
    } else {
      int zs = (r->flags & R_ZS_ANY) != 0;
      u = ulp(got, r->want, width, zs);
      if (res == RES_DD || res == RES_FF) {
        u64 u2 = ulp(got2, r->aux, width, zs);
        if (u != BAD_ULP && (u2 == BAD_ULP || u2 > u)) u = u2;
      }
    }
#ifdef L12_DEBUG
    if ((u == BAD_ULP || nzs != zs0) && ndbg++ < 4) {
      s_("D res "); d_(i); s_(" a="); x_(r->a); s_(" b="); x_(r->b); s_(" c="); x_(r->c);
      s_(" got="); x_(got); s_(" want="); x_(r->want); flush();
    }
    zs0 = nzs;
#endif
    if (u == BAD_ULP) continue;
    int k = u == 0 ? 0 : u <= 1 ? 1 : u <= 2 ? 2 : u <= 4 ? 3 : u <= 16 ? 4 : u <= 1024 ? 5 : 6;
    b[k]++;
    if (u > maxu) { maxu = u; worst = i; }
  }
  s_("F ");
  s_(f->name);
  kv("n", f->n); kv("skip", skip);
  kv("u0", b[0]); kv("u1", b[1]); kv("u2", b[2]); kv("u4", b[3]); kv("u16", b[4]); kv("u1k", b[5]);
  kv("ubig", b[6]); kv("bad", nbad); kv("zs", nzs); kv("aux", naux); kv("max", maxu); kv("worst", worst);
  s_(" hash="); x_(h);
  flush();
}

#if DIRECTED
/* Darwin arm64 <fenv.h> values (recalled public header, unverified against a Mac). */
#define FE_INVALID 0x01
#define FE_DIVBYZERO 0x02
#define FE_OVERFLOW 0x04
#define FE_UNDERFLOW 0x08
#define FE_INEXACT 0x10
#define FE_ALL 0x9f
#define FE_UPWARD 0x400000
#define FE_DOWNWARD 0x800000
#define FE_TOWARDZERO 0xc00000

static u64 call(u64 fn, u64 d0, u64 d1, u64 x0) {
  u64 in[5] = {d0, d1, 0, x0, 0}, out[3];
  l12_call(fn, in, out);
  return out[0];
}
static u64 calli(u64 fn, u64 x0, u64 x1) {
  u64 in[5] = {0, 0, 0, x0, x1}, out[3];
  l12_call(fn, in, out);
  return (u64)(i64)(i32)(u32)out[2];
}
static u64 nfail;
static void check(const char *what, u64 got, u64 want) {
  s_(got == want ? "T ok " : "T FAIL ");
  s_(what);
  s_(" got="); x_(got);
  if (got != want) { s_(" want="); x_(want); nfail++; }
  flush();
}
#define D2_5 0x4004000000000000ul
#define DM2_5 0xc004000000000000ul
#define D0_5 0x3fe0000000000000ul

static void directed(void) {
  static const struct { u64 mode, up, dn, half; } rm[] = {
      {0, 0x4000000000000000ul, 0xc000000000000000ul, 0},
      {FE_UPWARD, 0x4008000000000000ul, 0xc000000000000000ul, 0x3ff0000000000000ul},
      {FE_DOWNWARD, 0x4000000000000000ul, 0xc008000000000000ul, 0},
      {FE_TOWARDZERO, 0x4000000000000000ul, 0xc000000000000000ul, 0}};
  for (int i = 0; i < 4; i++) {
    s_("round "); x_(rm[i].mode); s_(" fesetround"); flush();
    check("  fesetround", calli(ADDR__fesetround, rm[i].mode, 0), 0);
    check("  fegetround", calli(ADDR__fegetround, 0, 0), rm[i].mode);
    check("  rint(2.5)", call(ADDR__rint, D2_5, 0, 0), rm[i].up);
    check("  rint(-2.5)", call(ADDR__rint, DM2_5, 0, 0), rm[i].dn);
    check("  nearbyint(0.5)", call(ADDR__nearbyint, D0_5, 0, 0), rm[i].half);
  }
  check("fesetround(0x123) fails", calli(ADDR__fesetround, 0x123, 0) != 0, 1);
  check("fegetround unchanged", calli(ADDR__fegetround, 0, 0), FE_TOWARDZERO);
  calli(ADDR__fesetround, 0, 0);

  calli(ADDR__feclearexcept, FE_ALL, 0);
  check("fetestexcept after clear", calli(ADDR__fetestexcept, FE_ALL, 0), 0);
  call(ADDR__log, 0, 0, 0);
  check("log(0) raises DIVBYZERO", calli(ADDR__fetestexcept, FE_ALL, 0), FE_DIVBYZERO);
  calli(ADDR__feclearexcept, FE_ALL, 0);
  call(ADDR__sqrt, 0xbff0000000000000ul, 0, 0);
  check("sqrt(-1) raises INVALID", calli(ADDR__fetestexcept, FE_ALL, 0), FE_INVALID);
  calli(ADDR__feclearexcept, FE_ALL, 0);
  call(ADDR__exp, 0x408f400000000000ul, 0, 0); /* exp(1000) */
  check("exp(1000) raises OVERFLOW|INEXACT", calli(ADDR__fetestexcept, FE_ALL, 0), FE_OVERFLOW | FE_INEXACT);
  calli(ADDR__feclearexcept, FE_ALL, 0);
  check("feraiseexcept(UNDERFLOW)", calli(ADDR__feraiseexcept, FE_UNDERFLOW, 0), 0);
  check("  fetestexcept", calli(ADDR__fetestexcept, FE_ALL, 0), FE_UNDERFLOW);
  u64 flag = 0;
  check("fegetexceptflag", calli(ADDR__fegetexceptflag, (u64)&flag, FE_ALL), 0);
  calli(ADDR__feclearexcept, FE_ALL, 0);
  check("fesetexceptflag", calli(ADDR__fesetexceptflag, (u64)&flag, FE_ALL), 0);
  check("  fetestexcept", calli(ADDR__fetestexcept, FE_ALL, 0), FE_UNDERFLOW);

  u64 env[2] = {0, 0}, held[2] = {0, 0};
  calli(ADDR__fesetround, FE_UPWARD, 0);
  check("fegetenv", calli(ADDR__fegetenv, (u64)env, 0), 0);
  check("  env.fpcr rounding", env[1] & 0xc00000, FE_UPWARD);
  check("feholdexcept", calli(ADDR__feholdexcept, (u64)held, 0), 0);
  check("  flags cleared", calli(ADDR__fetestexcept, FE_ALL, 0), 0);
  calli(ADDR__feraiseexcept, FE_INEXACT, 0);
  check("feupdateenv", calli(ADDR__feupdateenv, (u64)held, 0), 0);
  check("  flags merged", calli(ADDR__fetestexcept, FE_ALL, 0), FE_UNDERFLOW | FE_INEXACT);
  check("  rounding restored", calli(ADDR__fegetround, 0, 0), FE_UPWARD);
  check("fesetenv(FE_DFL_ENV)", calli(ADDR__fesetenv, ADDR___FE_DFL_ENV, 0), 0);
  check("  rounding", calli(ADDR__fegetround, 0, 0), 0);
  check("  flags", calli(ADDR__fetestexcept, FE_ALL, 0), 0);
  check("fesetenv(env)", calli(ADDR__fesetenv, (u64)env, 0), 0);
  check("  rounding", calli(ADDR__fegetround, 0, 0), FE_UPWARD);
  calli(ADDR__fesetenv, ADDR___FE_DFL_ENV, 0);

  check("__math_errhandling", calli(ADDR____math_errhandling, 0, 0), 2);
  volatile i32 *sg = (volatile i32 *)ADDR__signgam;
  call(ADDR__lgamma, 0xbfe0000000000000ul, 0, 0); /* lgamma(-0.5) */
  check("signgam after lgamma(-0.5)", (u64)(i64)*sg, (u64)-1);
  call(ADDR__lgamma, D2_5, 0, 0);
  check("signgam after lgamma(2.5)", (u64)(i64)*sg, 1);
  static const char empty[1] = {0};
  check("nan(\"\")", call(ADDR__nan, 0, 0, (u64)empty), 0x7ff8000000000000ul);
  check("nanf(\"\")", call(ADDR__nanf, 0, 0, (u64)empty) & 0xffffffffu, 0x7fc00000u);

  for (u64 i = 0; i < UNSUP_ROWS; i++) {
    u64 before = ctl(CTL_UNSUP, 0, 0);
    s_("unsupported "); s_(unsup[i].name); flush();
    call(unsup[i].addr, 0x3ff0000000000000ul, 0, 0);
    check("  trapped once", ctl(CTL_UNSUP, 0, 0) - before, 1);
  }
  s_("DIRECTED fail="); d_(nfail); flush();
}
#endif

void el0_main(void) {
#if DIRECTED
  directed();
#endif
  for (u64 i = 0; i < FN_ROWS; i++) sweep(&fns[i]);
  s_("BATCH_END"); flush();
  ctl(CTL_EXIT, 0, 0);
}
