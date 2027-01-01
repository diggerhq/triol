/* Test stand-in for the N03 run loop. Original Tirol test code. */
#include "runloop.h"

#include <time.h>

#define MAX_SOURCES 8

static struct {
    rl_source_fn fn;
    void *ctx;
} sources[MAX_SOURCES];
static int count;

void rl_add_source(rl_source_fn fn, void *ctx)
{
    if (count < MAX_SOURCES) {
        sources[count].fn = fn;
        sources[count].ctx = ctx;
        count++;
    }
}

void rl_remove_all(void)
{
    count = 0;
}

static double now(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + ts.tv_nsec / 1e9;
}

int rl_run(double seconds)
{
    double end = now() + seconds;
    while (now() < end) {
        int busy = 0;
        for (int i = 0; i < count; i++)
            busy += sources[i].fn(sources[i].ctx, 50) > 0;
        if (!busy)
            return 0;
    }
    return -1;
}
