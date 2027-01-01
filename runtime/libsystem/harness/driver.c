/* C04 test harness, EL0 driver (test configuration only). Apache-2.0.
 * Calls the guest library's exports at the addresses A12's plan bound for the demo
 * executable (gen.h) and reports each check as a "C04 T PASS|FAIL <name>" line. */
#include "common.h"
#include "gen.h"

u64 call_checked(u64 fn, u64 a0, u64 a1, u64 a2, u64 *flags);
u64 ctl(u64 op, u64 a0, u64 a1);

static u64 failures;

static u64 slen(const char *s) { u64 n = 0; while (s[n]) n++; return n; }

static void say(const char *a, const char *b) {
  char line[160];
  u64 n = 0;
  for (const char *p = a; *p && n < sizeof line; p++) line[n++] = *p;
  for (const char *p = b; *p && n < sizeof line; p++) line[n++] = *p;
  ctl(CTL_PRINT, (u64)line, n);
}

static void check(const char *name, int ok) {
  if (!ok) failures++;
  say(ok ? "PASS " : "FAIL ", name);
}

/* Library entry points. */
static u64 lib_write(u64 fd, u64 buf, u64 len, u64 *fl) { return call_checked(ADDR_write, fd, buf, len, fl); }
static u64 lib_getpid(u64 *fl) { return call_checked(ADDR_getpid, 0, 0, 0, fl); }
static i32 *lib_error(u64 *fl) { return (i32 *)call_checked(ADDR___error, 0, 0, 0, fl); }

static void script(struct script *s, u64 x16, u64 carry, u64 x0) {
  s->want_x16 = x16;
  s->check_args = 0;
  s->carry = carry;
  s->x0 = x0;
  s->resume_after_exit = 0;
  s->armed = 1;
  ctl(CTL_SCRIPT, (u64)s, 0);
}

static const u8 challenge[16] = {0x00, 0x01, 0x7f, 0x80, 0xfe, 0xff, 0x0a, 0x20,
                                 0x54, 0x30, 0x20, 0x44, 0x41, 0x54, 0x41, 0x1b};
static const char errtext[] = "c04 stderr\n";

struct block { u64 slot0; i32 err; i32 pad; };
static struct block thread_a __attribute__((aligned(16)));
static struct block thread_b __attribute__((aligned(16)));

void el0_main(void) {
  u64 fl = 0, all = 0;
  struct script s;
  i32 *err = lib_error(&fl);
  all |= fl;

  check("errno_main_is_library_static", (u64)err == ERRNO_STATIC);
  *err = 1234;

  /* getpid: stable positive, errno untouched. */
  u64 p1 = lib_getpid(&fl); all |= fl;
  u64 p2 = lib_getpid(&fl); all |= fl;
  check("getpid_positive_stable", p1 == 4242 && p2 == p1);
  check("getpid_success_keeps_errno", *err == 1234);

  /* write: exact bytes to stdout and stderr, count returned, errno untouched. */
  u64 n = lib_write(1, (u64)challenge, 16, &fl); all |= fl;
  check("write_stdout_16", n == 16 && *err == 1234);
  n = lib_write(2, (u64)errtext, slen(errtext), &fl); all |= fl;
  check("write_stderr", n == slen(errtext) && *err == 1234);

  /* Raw failures from the fake kernel become -1 + errno. */
  n = lib_write(99, (u64)challenge, 16, &fl); all |= fl;
  check("write_ebadf", n == (u64)-1 && *err == 9);
  n = lib_write((u64)-1, (u64)challenge, 16, &fl); all |= fl;
  check("write_ebadf_negative_fd", n == (u64)-1 && *err == 9);
  n = lib_write(1, 0x10, 4, &fl); all |= fl;
  check("write_efault", n == (u64)-1 && *err == 14);
  n = lib_write(1, (u64)challenge, 0x80000000ul, &fl); all |= fl;
  check("write_einval_len", n == (u64)-1 && *err == 22);
  n = lib_write(1, 0x10, 0, &fl); all |= fl;
  check("write_zero_ok_errno_kept", n == 0 && *err == 22);

  /* Scripted raw results: every carry-set errno is passed through; carry clear is
   * success whatever x0 holds (no Linux-style negative-range test). */
  script(&s, 4, 1, 78);
  n = lib_write(1, (u64)challenge, 16, &fl); all |= fl;
  check("raw_c1_enosys", n == (u64)-1 && *err == 78);
  script(&s, 4, 1, 35);
  n = lib_write(1, (u64)challenge, 16, &fl); all |= fl;
  check("raw_c1_eagain", n == (u64)-1 && *err == 35);
  script(&s, 20, 1, 1);
  n = lib_getpid(&fl); all |= fl;
  check("raw_c1_getpid_eperm", n == (u64)-1 && *err == 1);
  *err = 555;
  script(&s, 4, 0, (u64)-1);
  n = lib_write(1, (u64)challenge, 16, &fl); all |= fl;
  check("raw_c0_all_ones_is_success", n == (u64)-1 && *err == 555);
  script(&s, 4, 0, (u64)-4095);
  n = lib_write(1, (u64)challenge, 16, &fl); all |= fl;
  check("raw_c0_linux_range_is_success", n == (u64)-4095 && *err == 555);
  script(&s, 20, 0, 0x100000000ul + 7);
  n = lib_getpid(&fl); all |= fl;
  check("raw_c0_x0_untouched", n == 0x100000007ul && *err == 555);
  script(&s, 4, 1, 0x7fffffff);
  n = lib_write(1, (u64)challenge, 16, &fl); all |= fl;
  check("raw_c1_errno_low32", n == (u64)-1 && *err == 0x7fffffff);

  /* B02 replay: the raw results B02's kernel model produced for these inputs. */
  u64 b02_ok = 1;
  for (u64 i = 0; i < B02_ROWS; i++) {
    const struct b02row *r = &b02[i];
    s.want_x16 = r->x16;
    s.want_x0 = r->x0;
    s.want_x1 = r->x1;
    s.want_x2 = r->x2;
    s.check_args = 1;
    s.carry = r->c;
    s.x0 = r->rx0;
    s.resume_after_exit = 0;
    s.armed = 1;
    ctl(CTL_SCRIPT, (u64)&s, 0);
    *err = 777;
    u64 got = r->x16 == 4 ? lib_write(r->x0, r->x1, r->x2, &fl) : lib_getpid(&fl);
    all |= fl;
    if (got != r->want_ret || *err != (i32)r->want_errno || s.armed) b02_ok = 0;
  }
  check("b02_replay", b02_ok && B02_ROWS > 0);

  /* Per-thread errno: two thread blocks through TPIDRRO_EL0, then back to main. */
  *err = 0;
  thread_a.pad = thread_b.pad = 0x5a5a5a5a;
  ctl(CTL_TPIDRRO, (u64)&thread_a, 0);
  i32 *ea = lib_error(&fl); all |= fl;
  n = lib_write(99, (u64)challenge, 1, &fl); all |= fl;
  ctl(CTL_TPIDRRO, (u64)&thread_b, 0);
  i32 *eb = lib_error(&fl); all |= fl;
  n = lib_write(1, 0x10, 1, &fl); all |= fl;
  check("errno_thread_a", ea == &thread_a.err && thread_a.err == 9 && thread_a.slot0 == 0 && thread_a.pad == 0x5a5a5a5a);
  check("errno_thread_b", eb == &thread_b.err && thread_b.err == 14 && thread_b.slot0 == 0 && thread_b.pad == 0x5a5a5a5a);
  ctl(CTL_TPIDRRO, 0, 0);
  i32 *em = lib_error(&fl); all |= fl;
  check("errno_main_isolated", em == err && *err == 0);

  check("callee_saved_x18_sp_preserved", all == 0);
  check("svc_count", ctl(CTL_NSVC, 0, 0) == 18 + B02_ROWS);
  check("no_failures", failures == 0);

  /* exit with status 37: must not return. */
  call_checked(ADDR_exit, 37, 0, 0, &fl);
  say("FAIL ", "exit_returned");
}

/* The __exit alias: full 64-bit x0 goes to the kernel, which keeps the low 32 bits. */
void el0_exit_alias(void) {
  u64 fl;
  call_checked(ADDR__exit, 0xffffffff00000125ul, 0, 0, &fl);
  say("FAIL ", "exit_alias_returned");
}

/* A kernel that resumes after exit: the library must stop, never report success. */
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
  call_checked(ADDR_exit, 3, 0, 0, &fl);
  say("FAIL ", "exit_resumed_returned");
}
