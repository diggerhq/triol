#include "probe.h"
#include <pthread.h>
#include <stdatomic.h>
#ifdef __APPLE__
#include <pthread/qos.h>
#endif

static struct {
    pthread_mutex_t mutex;
    pthread_once_t once;
    unsigned total;
} runs[100] = {[0 ... 99] = {PTHREAD_MUTEX_INITIALIZER, PTHREAD_ONCE_INIT, 0}};
static unsigned seed;
static atomic_int calls;

static void init(void) { calls++; }

static void *worker(void *arg) {
    unsigned n = *(unsigned *)arg;
#ifdef __APPLE__
    qos_class_t requested = n & 1 ? QOS_CLASS_UTILITY : QOS_CLASS_USER_INITIATED;
    CHECK(pthread_set_qos_class_self_np(requested, 0) == 0);
    qos_class_t actual;
    int priority;
    CHECK(pthread_get_qos_class_np(pthread_self(), &actual, &priority) == 0);
    CHECK(actual == requested && priority == 0);
#endif
    CHECK(pthread_once(&runs[seed].once, init) == 0);
    for (unsigned i = 0; i < n; i++) {
        CHECK(pthread_mutex_lock(&runs[seed].mutex) == 0);
        runs[seed].total++;
        CHECK(pthread_mutex_unlock(&runs[seed].mutex) == 0);
    }
    return NULL;
}

int main(void) {
    unsigned sum = 0;
    for (seed = 0; seed < 100; seed++) {
        unsigned counts[] = {1 + seed * 37 % 101, 1 + seed * 53 % 101};
        pthread_t a, b;
        calls = 0;
        CHECK(pthread_create(&a, NULL, worker, counts) == 0);
        CHECK(pthread_create(&b, NULL, worker, counts + 1) == 0);
        CHECK(pthread_join(a, NULL) == 0 && pthread_join(b, NULL) == 0);
        CHECK(calls == 1 && runs[seed].total == counts[0] + counts[1]);
        sum += runs[seed].total;
    }
#ifdef __APPLE__
    printf("seeds=100 once=100 total=%u qos=matched\n", sum);
#else
    printf("seeds=100 once=100 total=%u qos=unsupported\n", sum);
#endif
}
