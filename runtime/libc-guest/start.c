// Test-only static startup. ABI from L05 darwin/_libc_init.h and Darling libsystem/init.c.
extern int main(int, char **);
extern long write(int, const void *, unsigned long);
extern void __pthread_init(void);
extern void exit(int) __attribute__((noreturn));
extern char header __asm("__mh_execute_header");
struct vars { void *header; int *argc; char ***argv, ***env, **name; };
struct callbacks { unsigned long version; void (*fn[7])(void); };
extern void _libc_initializer(const struct callbacks *, char **, char **, const struct vars *);
extern void libSystem_atfork_prepare(void), libSystem_atfork_parent(void), libSystem_atfork_child(void);
static const struct callbacks hooks = {2, {0,0,0,0,libSystem_atfork_prepare,
                                         libSystem_atfork_parent,libSystem_atfork_child}};
#include "args.h"
static char *empty[] = {0}, **env = empty, **args, *name;
static int count;
static struct vars vars = {&header, &count, &args, &env, &name};
void start(unsigned which) {
    if (which >= sizeof cases / sizeof cases[0]) __builtin_trap();
    args = cases[which];
    name = args[0];
    while (args[count]) ++count;
#ifndef LIBC_ONLY_DIAGNOSTIC
    __pthread_init();
#endif
    _libc_initializer(&hooks, env, empty, &vars);
    if (write(2, "L05-6 main\n", 11) != 11) __builtin_trap();
    exit(main(count, args));
}
