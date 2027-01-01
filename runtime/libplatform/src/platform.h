/* L06-1 libsystem_platform: shared declarations. Apache-2.0, original code. */
#ifndef L06_1_PLATFORM_H
#define L06_1_PLATFORM_H

typedef __SIZE_TYPE__ size_t;
typedef unsigned char u8;
typedef unsigned int u32;
typedef unsigned long u64;
typedef int i32;
typedef long i64;
typedef __UINTPTR_TYPE__ uptr;
_Static_assert(sizeof(long) == 8 && sizeof(void *) == 8, "LP64 only");

#define EXPORT __attribute__((visibility("default"), used))
#define HIDDEN __attribute__((visibility("hidden")))
#define ALIAS(name) __attribute__((alias(#name)))

/* The system interface, one hidden function each (src/sys.S in the dylib, a
 * recording fake in the host vectors, tests/sys_fake.c). */
HIDDEN u64 l06_1_tsd(void);                 /* TPIDRRO_EL0 */
HIDDEN void l06_1_sigprocmask(int how, const u32 *set, u32 *old);
HIDDEN int l06_1_ulock_wait(u32 op, void *addr, u64 value, u32 timeout_us);
HIDDEN int l06_1_ulock_wake(u32 op, void *addr, u64 wake_value);
HIDDEN void l06_1_yield(void);
__attribute__((noreturn)) HIDDEN void l06_1_trap(u32 why);

/* Trap reasons: the immediate is fixed, x0 carries `why`. */
#define TRAP_UNLOCK_NOT_OWNER 1
#define TRAP_UNLOCK_UNLOCKED 2
#define TRAP_RECURSIVE_LOCK 3
#define TRAP_ASSERT_OWNER 4
#define TRAP_ASSERT_NOT_OWNER 5
#define TRAP_ONCE_RECURSIVE 6
#define TRAP_NO_OWNER_ID 7
#define TRAP_ULOCK 8

/* libsystem_kernel imports (L04 names; C names without the Mach-O underscore). Only
 * the ext part of the image (simple.c, signal.c, alloc.c) uses them; the core object
 * for C04 imports nothing. */
void *__mmap(void *addr, size_t len, int prot, int flags, int fd, long off);
int __munmap(void *addr, size_t len);
long __write_nocancel(int fd, const void *buf, size_t n);
int *__error(void);
#define PROT_RW 3
#define MAP_PRIVATE_ANON 0x1002 /* Darwin MAP_ANON 0x1000 | MAP_PRIVATE 0x2 */
#define MAP_FAILED ((void *)-1)
#define TRAP_NO_MEMORY 9
#define TRAP_SIGRETURN 10

#define UL_UNFAIR_LOCK 2
#define UL_COMPARE_AND_WAIT 1
#define ULF_NO_ERRNO 0x01000000u

#endif
