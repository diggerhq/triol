/* C05 fixture dylib /usr/lib/libc05fix.dylib (original, Apache-2.0).
 * Its initializer records that it ran first and what it was given. It imports getpid from
 * libSystem through a bound pointer, so it depends on libSystem and has a real bind stream
 * (A12 reads an empty classic bind stream as malformed). */
int getpid(void);
static int (*volatile const fix_getpid)(void) = getpid;
struct fix_state {
  long order;      /* bumped by each initializer: lib sees 0, exe sees 1 */
  long lib_seen;   /* order value the library initializer saw, plus 1 */
  long argc;
  char **argv;
  char **envp;
  char **apple;
  const void *vars;
  long pid;        /* getpid() as seen from the initializer */
};
static struct fix_state st;
#ifdef C05_ROUTINE
static volatile int first;
void fix_first(void) {
  if (st.order != 0 || first) __builtin_trap();
  first = 1;
}
#endif

__attribute__((constructor)) static void fix_init(int argc, char **argv, char **envp, char **apple,
                                                  const void *vars) {
#ifdef C05_ROUTINE
  if (first != 1) __builtin_trap();
#endif
  st.lib_seen = st.order + 1;
  st.order++;
  st.argc = argc;
  st.argv = argv;
  st.envp = envp;
  st.apple = apple;
  st.vars = vars;
  st.pid = fix_getpid();
}

struct fix_state *fix_state(void) { return &st; }
