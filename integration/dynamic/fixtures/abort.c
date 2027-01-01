/* Call through a volatile pointer so a broken return remains observable. */
extern long c06_pid_seen(void);
static long (*volatile initialized)(void) = c06_pid_seen;
#if defined(EXIT134)
extern void _exit(int);
static void substitute(void) { _exit(134); }
#elif defined(TRAP)
static void substitute(void) { __builtin_trap(); }
#elif defined(RETURN)
static void substitute(void) {}
#else
extern void abort(void);
#define substitute abort
#endif
static void (*volatile terminate)(void) = substitute;

int main(void) {
    long pid = initialized();
    if (pid == 3) return 37;
    if (pid != 1 && pid != 2) return 95;
    terminate();
    return 96;
}
