/* L12: <fenv.h> for Darwin arm64. Original code, Apache-2.0.
 * Darwin layout (public fenv.h): fenv_t = { unsigned long long __fpsr, __fpcr; },
 * fexcept_t = unsigned short; exception bits are the FPSR cumulative bits (IOC 0x01,
 * DZC 0x02, OFC 0x04, UFC 0x08, IXC 0x10, IDC 0x80 as FE_FLUSHTOZERO); rounding modes
 * are the FPCR RMode field (0, 0x400000 up, 0x800000 down, 0xC00000 toward zero). */
typedef struct { unsigned long long fpsr, fpcr; } l12_fenv_t;
typedef unsigned short l12_fexcept_t;

#define EXC_MASK 0x9Fu
#define RMODE_MASK 0xC00000u

const l12_fenv_t _FE_DFL_ENV = {0, 0};

static unsigned long long get_fpsr(void) { unsigned long long v; __asm__ volatile("mrs %0, fpsr" : "=r"(v)); return v; }
static void set_fpsr(unsigned long long v) { __asm__ volatile("msr fpsr, %0" ::"r"(v)); }
static unsigned long long get_fpcr(void) { unsigned long long v; __asm__ volatile("mrs %0, fpcr" : "=r"(v)); return v; }
static void set_fpcr(unsigned long long v) { __asm__ volatile("msr fpcr, %0" ::"r"(v)); }

int feclearexcept(int e) { set_fpsr(get_fpsr() & ~(unsigned long long)(e & EXC_MASK)); return 0; }
int feraiseexcept(int e) { set_fpsr(get_fpsr() | (unsigned long long)(e & EXC_MASK)); return 0; }
int fetestexcept(int e) { return (int)(get_fpsr() & (unsigned long long)(e & EXC_MASK)); }
int fegetexceptflag(l12_fexcept_t *f, int e) { *f = (l12_fexcept_t)(get_fpsr() & (unsigned)(e & EXC_MASK)); return 0; }
int fesetexceptflag(const l12_fexcept_t *f, int e) {
  unsigned long long m = (unsigned long long)(e & EXC_MASK);
  set_fpsr((get_fpsr() & ~m) | (*f & m));
  return 0;
}
int fegetround(void) { return (int)(get_fpcr() & RMODE_MASK); }
int fesetround(int r) {
  if ((unsigned)r & ~RMODE_MASK) return 1;
  set_fpcr((get_fpcr() & ~(unsigned long long)RMODE_MASK) | (unsigned)r);
  return 0;
}
int fegetenv(l12_fenv_t *env) { env->fpsr = get_fpsr(); env->fpcr = get_fpcr(); return 0; }
int fesetenv(const l12_fenv_t *env) { set_fpsr(env->fpsr); set_fpcr(env->fpcr); return 0; }
int feholdexcept(l12_fenv_t *env) {
  fegetenv(env);
  set_fpsr(env->fpsr & ~(unsigned long long)EXC_MASK);
  set_fpcr(env->fpcr & ~0x9F00ull);  /* trap enables off (non-stop mode) */
  return 0;
}
int feupdateenv(const l12_fenv_t *env) {
  unsigned long long raised = get_fpsr() & EXC_MASK;
  fesetenv(env);
  feraiseexcept((int)raised);
  return 0;
}
