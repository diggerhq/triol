#include "probe.h"
#include <pthread.h>

static __thread volatile int value = 17;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t ready = PTHREAD_COND_INITIALIZER;
static int arrived;

static void *worker(void *arg) {
    int id = *(int *)arg;
    CHECK(pthread_mutex_lock(&lock) == 0);
    CHECK(value == 17);
    value = id;
    if (++arrived == 4)
        CHECK(pthread_cond_broadcast(&ready) == 0);
    while (arrived < 4)
        CHECK(pthread_cond_wait(&ready, &lock) == 0);
    CHECK(value == id);
    CHECK(pthread_mutex_unlock(&lock) == 0);
    return NULL;
}

int main(void) {
    pthread_t threads[4];
    int ids[] = {1, 2, 3, 4};
    for (int i = 0; i < 4; i++)
        CHECK(pthread_create(&threads[i], NULL, worker, &ids[i]) == 0);
    for (int i = 0; i < 4; i++)
        CHECK(pthread_join(threads[i], NULL) == 0);
    CHECK(value == 17);
    puts("tls=1,2,3,4 main=17");
}
