/* L02 fixtures: Umbrella.framework (re-exports Inner). Original code, Apache-2.0. */
#include "t.h"
int inner_value(void);
int umbrella_fn(void) { return inner_value() + 1; }
/* Initializers get argc, argv, envp, apple and the program variables. */
__attribute__((constructor)) static void umbrella_init(int argc, char **argv) {
  t_puts("init Umbrella argc=");
  t_dec(argc);
  t_puts(" argv0=");
  t_puts(argv[0]);
  t_nl();
}
