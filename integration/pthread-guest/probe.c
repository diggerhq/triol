// Original L06-5 probe, Apache-2.0. Build without TIROL on the reference Mac.
#ifdef TIROL
#include "l06_pthread.h"
extern long write(int, const void *, unsigned long);
extern void __pthread_init(void);
#else
#include <pthread.h>
#include <pthread/qos.h>
#include <sched.h>
#include <unistd.h>
#endif

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_once_t once = PTHREAD_ONCE_INIT;
static int count, runs;

static void initialize(void) {
    sched_yield();
    ++runs;
}

static void *worker(void *error) {
    qos_class_t cls;
    int priority;
    if (pthread_get_qos_class_np(pthread_self(), &cls, &priority) ||
        cls != QOS_CLASS_USER_INITIATED || priority != -2 ||
        qos_class_self() != cls || pthread_once(&once, initialize))
        return error;
    for (int i = 0; i < 8; ++i) {
        if (pthread_mutex_lock(&lock)) return error;
        int old = count;
        sched_yield();
        count = old + 1;
        if (pthread_mutex_unlock(&lock)) return error;
    }
    return 0;
}

int main(void) {
#ifdef TIROL
    __pthread_init(); // L06 launch TSD adoption until libSystem does it.
#endif
    pthread_attr_t attr;
    pthread_t threads[4];
    qos_class_t cls;
    int priority;
    if (pthread_attr_init(&attr) ||
        pthread_attr_set_qos_class_np(&attr, QOS_CLASS_USER_INITIATED, -2) ||
        pthread_attr_get_qos_class_np(&attr, &cls, &priority) ||
        cls != QOS_CLASS_USER_INITIATED || priority != -2) return 1;
    for (int i = 0; i < 4; ++i)
        if (pthread_create(&threads[i], &attr, worker, &attr)) return 2;
    for (int i = 0; i < 4; ++i) {
        void *result;
        if (pthread_join(threads[i], &result) || result) return 3;
    }
    if (pthread_attr_destroy(&attr) || count != 32 ||
        pthread_once(&once, initialize)) return 4;
    if (runs < 1 || runs > 9) return 5;
    static char line[] = "mutex=32 once=0 qos=user-initiated/-2\n";
    line[sizeof("mutex=32 once=") - 1] += runs;
    return write(1, line, sizeof line - 1) == sizeof line - 1 ? 0 : 6;
}
