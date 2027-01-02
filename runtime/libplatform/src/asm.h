/* L06-1: symbol spelling shared by the Mach-O dylib and the ELF host-vector build. */
#ifdef __APPLE__
#define SYM(x) _##x
#define GLOBAL(x) .globl _##x
#define HIDE(x) .private_extern _##x
#else
#define SYM(x) x
#define GLOBAL(x) .globl x
#define HIDE(x) .hidden x
#endif
