// Entry points outside the L11 subset. Each reports itself and never returns:
// x16 holds the L11 id (1100 + n) and `brk #0x4c05` is the unsupported trap the
// L04 harness renders as T0 UNSUPPORTED (as L10 does). No prototypes here on
// purpose: the stubs only need the symbol.
static _Noreturn void trap(unsigned long id) {
#if defined(__aarch64__) && defined(__APPLE__)
  register unsigned long x16 __asm__("x16") = id;
  __asm__ volatile("brk #0x4c05" ::"r"(x16) : "memory");
#endif
  (void)id;
  __builtin_trap();
}
#define U(name, id)                                                            \
  void name(void);                                                             \
  void name(void) { trap(id); }
U(getpwnam_r, 1101)
U(getpwuid_r, 1102)
U(getgrnam_r, 1103)
U(getgrgid_r, 1104)
U(getpwent, 1105)
U(setpwent, 1106)
U(endpwent, 1107)
U(getgrent, 1108)
U(setgrent, 1109)
U(endgrent, 1110)
U(getgrouplist, 1111)
U(gethostbyname2, 1112)
U(gethostbyaddr, 1113)
U(getnameinfo, 1114)
U(getservbyname, 1115)
U(getservbyport, 1116)
U(getprotobyname, 1117)
U(getprotobynumber, 1118)
U(notify_register_dispatch, 1120)
U(notify_register_mach_port, 1121)
U(notify_register_signal, 1122)
U(notify_register_file_descriptor, 1123)
U(notify_get_state, 1124)
U(notify_set_state, 1125)
U(notify_suspend, 1126)
U(notify_resume, 1127)
