// Stand-in for liblaunch's bootstrap client (stub: Y01 serves look_up2 but no
// client library is on main). Only the symbols libsystem_info imports; it
// traps if called, so a guest run cannot pass through it silently.
typedef unsigned int mach_port_t;
mach_port_t bootstrap_port;
int bootstrap_look_up(mach_port_t bp, const char *name, mach_port_t *out) {
  (void)bp, (void)name, (void)out;
  register unsigned long x16 __asm__("x16") = 1199;
  __asm__ volatile("brk #0x4c05" ::"r"(x16) : "memory");
  __builtin_trap();
}
