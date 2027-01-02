// Signed C05 fixture. The provider borrows the interpreter's libdyld slot.
typedef unsigned W;
typedef unsigned long U;
#define DEFAULT ((void *)-2)
#ifdef PROVIDER
__attribute__((section("__DATA,__dyld"))) static volatile U slot[2] = {0, 0};
extern void exit(int);
static void *resolve(const char *name) {
    int (*lookup)(const char *, void **) = (void *)slot[1];
    void *fn = 0;
    if (!lookup || !lookup(name, &fn) || !fn) exit(80);
    return fn;
}
void *dlsym(void *handle, const char *name) {
    void *(*symbol)(void *, const char *, void *) = resolve("__dyld_dlsym_internal");
    return symbol(handle, name, __builtin_return_address(0));
}
// Test-only termination marker. No libc signal machinery in C04.
_Noreturn void abort(void) {
    exit(86);
    __builtin_unreachable();
}
int priority(void) { return 2; }
int provider_value = 17;
int scope_check(void) {
    void *(*open_image)(const char *, int, void *) = resolve("__dyld_dlopen_internal");
    int (*close_image)(void *) = resolve("__dyld_dlclose");
    const char *(*error)(void) = resolve("__dyld_dlerror");
    int (*first)(void) = dlsym(DEFAULT, "priority");
    if (!first || first() != 1 || error()) return 81;
    if (dlsym(DEFAULT, "provider_value") != &provider_value ||
        !dlsym(DEFAULT, "getpid")) return 82;
    if (dlsym(DEFAULT, "_priority") || dlsym(DEFAULT, "priorit") ||
        dlsym(DEFAULT, "") || dlsym(DEFAULT, 0) ||
        dlsym((void *)-1, "priority") || dlsym(0, "priority") ||
        !error() || error()) return 83;
    void *h = open_image("/usr/lib/system/libdyld.dylib", 2, 0);
    if (!h || dlsym(h, "priority") != priority ||
        dlsym(h, "catch_exception_raise") || !error() ||
        close_image(h) || dlsym(h, "priority") ||
        dlsym(DEFAULT, "priority") != first || error() ||
        !close_image(DEFAULT)) return 84;
    return 0;
}
#else
extern int exc_server(W *, W *);
extern int scope_check(void);
int priority(void) { return 1; }
#ifndef OMIT
static W seen;
int catch_exception_raise(W port, W thread, W task, int type, int *code, W n) {
    ++seen;
    if (port != 33 || thread != 99 || task != 101 || type != 6 ||
        n != 2 || code[0] != -7) return 5;
    return code[1] + 5;
}
#endif
int main(void) {
    W msg[19] = {0x80001112, 76, 17, 33, 0, 2401, 2, 99, 0, 17<<16,
                 101, 0, 17<<16, 0, 1, 6, 2, -7, 42};
    W reply[9];
    int rc = scope_check();
    if (rc) return rc;
    msg[16] = 3;
    if (!exc_server(msg, reply) || (int)reply[8] != -304) return 85;
    msg[16] = 2;
    if (!exc_server(msg, reply)) return 87;
#ifdef OMIT
    return 88;
#else
    if (seen != 1 || reply[8] != 47 || reply[5] != 2501 ||
        reply[1] != 36 || reply[2] != 17) return 89;
    return 37;
#endif
}
#endif
