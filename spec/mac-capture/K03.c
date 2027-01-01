#include "probe.h"
#include <setjmp.h>
#include <signal.h>
#include <stdint.h>
#include <sys/mman.h>
#include <sys/time.h>

static sigjmp_buf resume;
static volatile sig_atomic_t segv, alarmed, segv_code, alarm_code;
static void *fault;

static void observe(int sig, siginfo_t *info, void *context) {
    (void)context;
    if (sig == SIGSEGV && !segv && info->si_addr == fault) {
        segv_code = info->si_code;
        segv = 1;
        siglongjmp(resume, 1);
    }
    if (sig == SIGALRM && segv && !alarmed) {
        alarm_code = info->si_code;
        alarmed = 1;
        return;
    }
    _exit(2);
}

#ifdef __APPLE__
#include <mach/mach.h>
#include <pthread.h>
#include <stdatomic.h>

extern boolean_t mach_exc_server(mach_msg_header_t *, mach_msg_header_t *);
static mach_port_t port;
static atomic_int received;
static long long mach_code;

kern_return_t catch_mach_exception_raise(mach_port_t dest, mach_port_t thread,
        mach_port_t task, exception_type_t type, mach_exception_data_t codes,
        mach_msg_type_number_t count) {
    CHECK(dest == port && type == EXC_BAD_ACCESS && count == 2);
    CHECK((uintptr_t)codes[1] == (uintptr_t)fault);
    mach_code = codes[0];
    mach_port_deallocate(mach_task_self(), thread);
    mach_port_deallocate(mach_task_self(), task);
    atomic_store(&received, 1);
    // Decline the exception so Darwin translates it to the BSD signal.
    return KERN_FAILURE;
}

// EXCEPTION_DEFAULT never requests either state variant.
#define STATE_ARGS exception_type_t type, mach_exception_data_t codes, \
    mach_msg_type_number_t count, int *flavor, thread_state_t old, \
    mach_msg_type_number_t old_count, thread_state_t new_state, \
    mach_msg_type_number_t *new_count
kern_return_t catch_mach_exception_raise_state(mach_port_t dest, STATE_ARGS) {
    _exit(3);
}
kern_return_t catch_mach_exception_raise_state_identity(mach_port_t dest,
        mach_port_t thread, mach_port_t task, STATE_ARGS) {
    _exit(4);
}

static void *serve(void *arg) {
    (void)arg;
    CHECK(mach_msg_server_once(mach_exc_server, 4096, port, 0) == KERN_SUCCESS);
    return NULL;
}
#endif

int main(void) {
    struct sigaction action = {.sa_sigaction = observe, .sa_flags = SA_SIGINFO};
    sigemptyset(&action.sa_mask);
    CHECK(sigaction(SIGSEGV, &action, NULL) == 0);
    CHECK(sigaction(SIGALRM, &action, NULL) == 0);
    sigset_t blocked, prior;
    sigemptyset(&blocked);
    sigaddset(&blocked, SIGALRM);
    CHECK(sigprocmask(SIG_BLOCK, &blocked, &prior) == 0);
#ifdef __APPLE__
    mach_port_t task = mach_task_self();
    CHECK(mach_port_allocate(task, MACH_PORT_RIGHT_RECEIVE, &port) == KERN_SUCCESS);
    CHECK(mach_port_insert_right(task, port, port, MACH_MSG_TYPE_MAKE_SEND) == KERN_SUCCESS);
    pthread_t server;
    CHECK(pthread_create(&server, NULL, serve, NULL) == 0);
    CHECK(thread_set_exception_ports(mach_thread_self(), EXC_MASK_BAD_ACCESS, port,
          EXCEPTION_DEFAULT | MACH_EXCEPTION_CODES, THREAD_STATE_NONE) == KERN_SUCCESS);
#endif
    // Keep guard pages mapped around the hole. Darwin can deliver SIGBUS
    // for a protection fault, so exercise an invalid address instead.
    size_t page = (size_t)getpagesize();
    char *base = mmap(NULL, page * 3, PROT_NONE, MAP_ANON | MAP_PRIVATE, -1, 0);
    CHECK(base != MAP_FAILED);
    fault = base + page;
    if (sigsetjmp(resume, 1) == 0) {
        CHECK(munmap(fault, page) == 0);
        (void)*(volatile unsigned char *)fault;
        return 1;
    }
#ifdef __APPLE__
    CHECK(atomic_load(&received) && pthread_join(server, NULL) == 0);
    printf("EXC_BAD_ACCESS code=%lld addr=fault\n", mach_code);
#else
    puts("mach=unsupported");
#endif
    struct itimerval timer = {.it_value.tv_usec = 10000};
    CHECK(setitimer(ITIMER_REAL, &timer, NULL) == 0);
    sigdelset(&prior, SIGALRM);
    while (!alarmed) sigsuspend(&prior);
    printf("SIGSEGV code=%d addr=fault\nSIGALRM code=%d\n", segv_code, alarm_code);
}
