// SPDX-License-Identifier: Apache-2.0
// Run C05's actual argument decoding and lookup installation in ARM64 user mode.
#define C05_LOOKUP
#include "../../../../runtime/start/guest/start.c"

extern int *_NSGetArgc(void);
extern char ***_NSGetArgv(void);
extern void _program_vars_init(const struct tvars *);

extern int swift_argc(void) __attribute__((swiftcall));
extern char **swift_argv(void) __attribute__((swiftcall));

// Single-threaded test recorder for the Darwin dispatch_once_f dependency.
static int callbacks;
void record_once(long *token, void *context, void (*function)(void *)) {
    if (*token || callbacks++) tstart_raw_exit(73);
    function(context);
    *token = -1;
}

static int count;
static char **vector, **environment;
static const char *program;
static u64 slot;
static u64 block[8] __attribute__((aligned(16)));
static char path[] = "/bin/terminal", empty[] = "", option[] = "--help";

void tstart_raw_exit(u64 status) {
    register u64 code __asm__("x0") = status;
    __asm__ volatile("mov x8, #93\nsvc #0" : : "r"(code) : "x8", "memory");
    __builtin_unreachable();
}

void tstart_unregistered(void) { tstart_raw_exit(90); }

static void initialize_crt(int argc, char **argv, char **envp, char **apple,
                           const struct tvars *vars) {
    if (argc != 3 || argv != (char **)&block[1] || envp != (char **)&block[5] ||
        apple != (char **)&block[7]) tstart_raw_exit(91);
    _program_vars_init(vars);
}

int tstart_call_main(int argc, char **argv, char **envp, char **apple, u64 entry) {
    if (_NSGetArgc() != &count || _NSGetArgv() != &vector) return 71;
    if (*_NSGetArgc() != argc || *_NSGetArgv() != argv || argc != 3 ||
        argv[0] != path || argv[1] != empty || argv[2] != option || argv[3] ||
        environment != envp || program != path + 5 || !slot) return 72;
#ifdef SHORT_VECTOR
    argv[2] = 0;
#endif
#ifdef REPLACED_VECTOR
    // Keep every entry identical while changing the vector's address.
    static char *other[] = {path, empty, option, 0};
    vector = other;
#endif
    if (swift_argc() != 3) return 74;
    if (swift_argv() != argv) return 77;
    // Swift caches the vector, but recounts its entries on each argc access.
    argv[2] = 0;
    if (swift_argc() != 2 || swift_argv() != argv || count != 3) return 75;
    argv[2] = option;
    if (swift_argc() != 3 || swift_argv() != argv || callbacks != 1) return 76;
    return 0;
}

static void put(u8 *p, u64 word) { __builtin_memcpy(p, &word, 8); }

void _start(void) {
    // Two store entries, a main executable and the interpreter. Header bytes
    // are compared by C05 but no fixture instructions are loaded from them.
    static u8 store[160], h[205];
    put(store, S_MAGIC);
    put(store+8, 2ul | (sizeof store << 32));
    for (unsigned i = 0; i < 2; ++i) {
        u8 *e = store + 16 + i*32;
        put(e, (80 + i*2) | (2ul << 32));
        put(e+8, i ? KIND_INTERP : KIND_EXEC);
        put(e+16, 96 + i*32);
        put(e+24, 32);
    }
    __builtin_memcpy(store+80, "/m/d", 4);
    block[0] = 3;
    block[1] = (u64)path;
    block[2] = (u64)empty;
    block[3] = (u64)option;
#ifdef UNTERMINATED
    block[4] = (u64)option;
#endif
    block[5] = (u64)"A=B";
    put(h, H_MAGIC | (128ul << 48));
    put(h+8, sizeof h | ((u64)(FLAG_LOOKUP | FLAG_VARS) << 32));
    put(h+16, 16384);
    put(h+24, (u64)(store+96));
    put(h+40, (u64)(store+128));
    put(h+56, (u64)store);
    put(h+64, sizeof store);
    put(h+72, (u64)block);
    put(h+80, 1 | (1ul << 32));
    put(h+88, 152 | (2ul << 32));
    put(h+96, 154 | (2ul << 32));
    put(h+104, 128);
    put(h+112, 136);
    put(h+128, (u64)initialize_crt);
    put(h+136, (u64)(store+96));
    __builtin_memcpy(h+152, "/m/d", 4);
    put(h+157, (u64)&slot);
    h[165] = 1;
    put(h+169, (u64)&count);
#ifdef WRONG_CELL
    static char **other;
    put(h+177, (u64)&other);
#else
    put(h+177, (u64)&vector);
#endif
    put(h+185, (u64)&environment);
    put(h+193, (u64)&program);
    __builtin_memcpy(h+202, "/m", 3);
    tstart_c(h, block);
}
