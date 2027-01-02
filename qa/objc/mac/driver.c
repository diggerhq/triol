/* R05 Mac capture driver: runs one test of the suite against the system libobjc.
 * Usage: driver <objc-tests.dylib> <test>. Exit 0 always for a test that returns;
 * a SIGABRT prints the same "T0 FAULT 1 ABORT" line the host harness prints. */
#include <dlfcn.h>
#include <signal.h>
#include <stdio.h>
#include <unistd.h>

static void on_abort(int sig) { (void)sig; fflush(stdout); write(1, "T0 FAULT 1 ABORT\n", 17); _exit(134); }
static void on_segv(int sig) { (void)sig; fflush(stdout); write(1, "T0 FAULT 1 SIGSEGV\n", 19); _exit(139); }

int main(int argc, char **argv) {
    if (argc != 3) { fprintf(stderr, "usage: %s IMAGE TEST\n", argv[0]); return 2; }
    setvbuf(stdout, NULL, _IONBF, 0);
    signal(SIGABRT, on_abort); signal(SIGSEGV, on_segv); signal(SIGBUS, on_segv);
    void *h = dlopen(argv[1], RTLD_NOW | RTLD_GLOBAL);
    if (!h) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 2; }
    int (*run)(const char *) = (int (*)(const char *))dlsym(h, "tobjc_run");
    if (!run) { fprintf(stderr, "no tobjc_run\n"); return 2; }
    return run(argv[2]);
}
