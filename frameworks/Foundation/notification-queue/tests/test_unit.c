/* N03-2 unit checks that the line driver cannot express: own queues and
 * centres, observer lifecycle, wake-ups, limits, and cross-thread use. */
#define _GNU_SOURCE
#include "stub_runloop.h"
#include "trnq.h"

#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures, checks;
#define CHECK(c) do { checks++; if (!(c)) { failures++; fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)

typedef struct rec { int posts; char last[64]; void *center_seen; } rec;
static void rec_post(void *center, const char *name, void *object, void *user_info) {
    (void)object; (void)user_info;
    rec *r = center;
    r->posts++;
    r->center_seen = center;
    snprintf(r->last, sizeof r->last, "%s", name);
}

static void unit_own_queue(void) {
    rec r = {0};
    trnq_queue *q = trnq_queue_create(&r, rec_post);
    CHECK(q);
    CHECK(trnq_queue_create(&r, NULL) == NULL);
    CHECK(stub_rl_observers() == 0);
    CHECK(trnq_enqueue_style(q, "n", NULL, NULL, TRNQ_POST_NOW));
    CHECK(r.posts == 1 && r.center_seen == &r);
    CHECK(stub_rl_observers() == 0);               /* PostNow needs no observer */
    unsigned w = stub_rl_wakeups();
    CHECK(trnq_enqueue_style(q, "a", NULL, NULL, TRNQ_POST_ASAP));
    CHECK(trnq_enqueue_style(q, "b", NULL, NULL, TRNQ_POST_WHEN_IDLE));
    CHECK(stub_rl_observers() == 1);               /* installed once */
    CHECK(stub_rl_wakeups() == w + 2);
    stub_rl_pass(TRNQ_DEFAULT_MODE, NULL, NULL, NULL);
    CHECK(r.posts == 3 && strcmp(r.last, "b") == 0);
    CHECK(trnq_enqueue_style(q, "c", NULL, NULL, TRNQ_POST_ASAP));
    trnq_queue_destroy(q);                         /* drops c, removes observer */
    CHECK(stub_rl_observers() == 0);
    stub_rl_pass(TRNQ_DEFAULT_MODE, NULL, NULL, NULL);
    CHECK(r.posts == 3);
}

static void unit_limits(void) {
    rec r = {0};
    trnq_queue *q = trnq_queue_create(&r, rec_post);
    char big[TRNQ_MAX_NAME + 2];
    memset(big, 'x', sizeof big - 1);
    big[sizeof big - 1] = 0;
    CHECK(!trnq_enqueue_style(q, big, NULL, NULL, TRNQ_POST_NOW));
    big[TRNQ_MAX_NAME] = 0;
    CHECK(trnq_enqueue_style(q, big, NULL, NULL, TRNQ_POST_NOW));
    CHECK(!trnq_enqueue_style(q, NULL, NULL, NULL, TRNQ_POST_NOW));
    char mode[TRNQ_MAX_MODE_NAME + 2];
    memset(mode, 'm', sizeof mode - 1);
    mode[sizeof mode - 1] = 0;
    const char *modes[] = {mode, NULL};
    CHECK(!trnq_enqueue(q, "n", NULL, NULL, TRNQ_POST_ASAP, 0, modes));
    mode[TRNQ_MAX_MODE_NAME] = 0;
    CHECK(trnq_enqueue(q, "n", NULL, NULL, TRNQ_POST_ASAP, 0, modes));
    CHECK(trnq_dequeue_matching(q, "n", NULL, TRNQ_COALESCE_ON_NAME) == 1);

    static int senders[TRNQ_MAX_PENDING + 1];
    for (int i = 0; i < TRNQ_MAX_PENDING; i++)
        CHECK(trnq_enqueue(q, "f", &senders[i], NULL, TRNQ_POST_ASAP, 0, NULL) || (fprintf(stderr, "at %d\n", i), 0));
    CHECK(!trnq_enqueue(q, "f", &senders[TRNQ_MAX_PENDING], NULL, TRNQ_POST_ASAP, 0, NULL)); /* full */
    CHECK(trnq_enqueue(q, "f", &senders[7], NULL, TRNQ_POST_ASAP, TRNQ_COALESCE_ON_SENDER, NULL)); /* coalescing frees one */
    CHECK(trnq_queue_pending(q, TRNQ_POST_ASAP) == TRNQ_MAX_PENDING);
    CHECK(trnq_enqueue(q, "g", NULL, NULL, TRNQ_POST_NOW, TRNQ_COALESCE_ON_NAME, NULL)); /* PostNow never counts */
    CHECK(trnq_dequeue_matching(q, "f", NULL, TRNQ_COALESCE_ON_NAME) == TRNQ_MAX_PENDING);
    trnq_queue_destroy(q);
}

static void unit_no_runloop(void) {
    rec r = {0};
    trnq_set_runloop_ops(NULL);
    trnq_queue *q = trnq_queue_create(&r, rec_post);
    CHECK(!trnq_enqueue_style(q, "a", NULL, NULL, TRNQ_POST_ASAP)); /* no loop to post on */
    CHECK(trnq_enqueue_style(q, "a", NULL, NULL, TRNQ_POST_NOW));
    CHECK(r.posts == 1);
    trnq_queue_destroy(q);
    trnq_set_runloop_ops(stub_rl_ops());
}

static void unit_default_queue(void) {
    CHECK(trnq_queue_default() == NULL);   /* no default centre yet */
    rec r = {0};
    trnq_set_default_center(&r, rec_post);
    trnq_queue *a = trnq_queue_default();
    CHECK(a && a == trnq_queue_default());
}

/* Another thread enqueues and dequeues on this thread's queue while it runs
 * passes. Run under TSan by check.sh when available. */
typedef struct shared { trnq_queue *q; } shared;
static void *hammer(void *p) {
    shared *s = p;
    for (int i = 0; i < 2000; i++) {
        trnq_enqueue(s->q, i % 2 ? "x" : "y", NULL, NULL, i % 3 ? TRNQ_POST_ASAP : TRNQ_POST_WHEN_IDLE, TRNQ_COALESCE_ON_NAME, NULL);
        if (i % 5 == 0) trnq_dequeue_matching(s->q, "y", NULL, TRNQ_COALESCE_ON_NAME);
    }
    return NULL;
}
static void unit_cross_thread(void) {
    rec r = {0};
    shared s = {trnq_queue_create(&r, rec_post)};
    /* Install the observer on this thread first: the stub loop is not locked. */
    CHECK(trnq_enqueue_style(s.q, "warm", NULL, NULL, TRNQ_POST_ASAP));
    pthread_t th;
    CHECK(pthread_create(&th, NULL, hammer, &s) == 0);
    for (int i = 0; i < 500; i++) stub_rl_pass(TRNQ_DEFAULT_MODE, NULL, NULL, NULL);
    pthread_join(th, NULL);
    stub_rl_pass(TRNQ_DEFAULT_MODE, NULL, NULL, NULL);
    CHECK(trnq_queue_pending(s.q, TRNQ_POST_ASAP) == 0 && trnq_queue_pending(s.q, TRNQ_POST_WHEN_IDLE) == 0);
    trnq_queue_destroy(s.q);
}

int main(void) {
    trnq_set_runloop_ops(stub_rl_ops());
    unit_own_queue();
    unit_limits();
    unit_no_runloop();
    unit_default_queue();
    unit_cross_thread();
    printf("unit: %d/%d checks passed\n", checks - failures, checks);
    return failures ? 1 : 0;
}
