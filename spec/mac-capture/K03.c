#include "probe.h"
#include <setjmp.h>
#include <signal.h>
#include <stdint.h>
#include <sys/mman.h>
#include <sys/time.h>

#ifdef __APPLE__
#include <stdatomic.h>
_Static_assert(ATOMIC_INT_LOCK_FREE == 2, "signal handler requires lock-free loads");
static atomic_int received;
#endif
static sigjmp_buf resume;
static volatile sig_atomic_t segv, alarmed, segv_code, alarm_code;
static void *fault;

static void observe(int sig, siginfo_t *info, void *context) {
    (void)context;
    if (sig == SIGSEGV && !segv && info->si_addr == fault) {
#ifdef __APPLE__
        if (!atomic_load(&received)) _exit(3);
#endif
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
#include <mach/mig_errors.h>
#include <mach/ndr.h>
#include <string.h>

static mach_port_t port;
static long long mach_code;

// The thread port requests only mach_exception_raise (mach_exc 2405).
// Read the packed message in order, including both transferred port rights.
// This avoids linking an SDK-version-specific table of unrelated MIG calls.
static boolean_t handle(mach_msg_header_t *request, mach_msg_header_t *reply) {
    CHECK(request->msgh_local_port == port && request->msgh_id == 2405);
    CHECK(request->msgh_bits & MACH_MSGH_BITS_COMPLEX);
    const unsigned char *cursor = (const unsigned char *)(request + 1);
    const unsigned char *end = (const unsigned char *)request + request->msgh_size;
    mach_msg_body_t body;
    mach_msg_port_descriptor_t rights[2];
    NDR_record_t ndr;
    int32_t type;
    uint32_t count;
    int64_t codes[2];
#define TAKE(field) do { \
    CHECK(cursor <= end && (size_t)(end - cursor) >= sizeof(field)); \
    memcpy(&(field), cursor, sizeof(field)); \
    cursor += sizeof(field); \
} while (0)
    TAKE(body);
    CHECK(body.msgh_descriptor_count == 2);
    TAKE(rights);
    CHECK(rights[0].type == MACH_MSG_PORT_DESCRIPTOR && rights[1].type == MACH_MSG_PORT_DESCRIPTOR);
    TAKE(ndr);
    CHECK(ndr.int_rep == NDR_record.int_rep);
    TAKE(type);
    TAKE(count);
    CHECK(type == EXC_BAD_ACCESS && count == 2);
    TAKE(codes);
#undef TAKE
    CHECK((uintptr_t)codes[1] == (uintptr_t)fault);
    mach_code = codes[0];
    atomic_store(&received, 1);

    // Decline so Darwin forwards to the task's BSD signal handler.
    // mach_msg_server_once destroys the request rights on an error reply.
    mig_reply_error_t *error = (mig_reply_error_t *)reply;
    *error = (mig_reply_error_t){
        .Head = {
            .msgh_bits = MACH_MSGH_BITS(MACH_MSGH_BITS_REMOTE(request->msgh_bits), 0),
            .msgh_size = sizeof(*error),
            .msgh_remote_port = request->msgh_remote_port,
            .msgh_id = request->msgh_id + 100,
        },
        .NDR = NDR_record,
        .RetCode = KERN_FAILURE,
    };
    return TRUE;
}

static void *serve(void *arg) {
    (void)arg;
    CHECK(mach_msg_server_once(handle, 4096, port, 0) == KERN_SUCCESS);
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
