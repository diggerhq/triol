/* Additional EL0 checks, silent on success to preserve the original transcript.
 * The ELF harness normally passes variadic arguments in registers. Supply a
 * Darwin stack slot explicitly and put a different value in x2. */
__attribute__((naked)) static u64 darwin_open(u64 path, u64 flags, u64 mode, u64 fn) {
  __asm__("stp x2, x30, [sp, #-16]!\n"
          "mov x2, #0\n"
          "blr x3\n"
          "ldp x2, x30, [sp], #16\n"
          "ret");
}

extern int posix_spawn(int *, const char *, void *, void *, char **, char **);
extern int mach_port_get_refs(u32, u32, u32, u32 *);
extern int mach_eventlink_create(u32, u32, u32 *);

static void public_guest(void) {
  struct script s;
  u64 fl;
  i32 *err = lib_error();
  script(&s, 37, 1, 3);
  s.check_args = 1;
  s.want_x0 = 17;
  s.want_x1 = 9;
  s.want_x2 = 1;
  if (call_checked(ADDR_kill, 17, 9, 0, &fl) != ~0ul || *err != 3 || s.armed)
    check("kill_argument_or_errno", 0);

  script(&s, 398, 0, 7);
  s.check_args = 1;
  s.want_x0 = 123;
  s.want_x1 = 0x200;
  s.want_x2 = 0644;
  if (darwin_open(123, 0x200, 0644, ADDR_open_NOCANCEL) != 7 || s.armed)
    check("open_nocancel_stack_mode", 0);

  script(&s, (u64)-89, 1, 4);
  if (call_checked(ADDR_mach_timebase_info, 0, 0, 0, &fl) != 4 || *err != 3 || s.armed)
    check("mach_timebase_info_carry", 0);

  script(&s, 244, 1, 13);
  if (posix_spawn(0, "/probe", 0, 0, 0, 0) != 13 || *err != 3 || s.armed)
    check("spawn_selector_or_errno", 0);

  static const u8 refs[] = {W(0x1513), W(40), W(FAKE_TASK), W(0), W(0), W(3207),
                            NDR, W(FAKE_PORT), W(1)};
  static const u8 ok[] = {REPLY_HDR(40, 3307), W(0), W(73)};
  static const u8 wrong[] = {REPLY_HDR(40, 3308), W(0), W(74)};
  u32 count = 0;
  serve(refs, sizeof refs, ok, sizeof ok);
  if (mach_port_get_refs(FAKE_TASK, FAKE_PORT, 1, &count) || count != 73 || ms.armed)
    check("port_get_refs", 0);
  serve(refs, sizeof refs, wrong, sizeof wrong);
  if (mach_port_get_refs(FAKE_TASK, FAKE_PORT, 1, &count) != -301 || count != 73 || ms.armed)
    check("port_get_refs_bad_id", 0);

  static const u8 create[] = {W(0x1513), W(36), W(FAKE_TASK), W(0), W(0), W(716200), NDR, W(1)};
  static const u8 pair[] = {W(0x80000012), W(52), W(0), W(0), W(0), W(716300), W(2),
                            W(21), W(0), W(0x110000), W(22), W(0), W(0x110000)};
  u32 result[2];
  serve(create, sizeof create, pair, sizeof pair);
  if (mach_eventlink_create(FAKE_TASK, 1, result) || result[0] != 21 || result[1] != 22 || ms.armed)
    check("eventlink_create", 0);
}
