#include "probe.h"
#ifdef __APPLE__
#include <dispatch/dispatch.h>

int main(void) {
    dispatch_queue_t queue = dispatch_queue_create("I06", DISPATCH_QUEUE_SERIAL);
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_source_t timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, queue);
    CHECK(timer && done);
    __block unsigned events = 0;
    dispatch_source_set_event_handler(timer, ^{
        events |= 2;
        dispatch_semaphore_signal(done);
    });
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_MSEC), queue, ^{
        events |= 1;
        dispatch_source_set_timer(timer, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_MSEC),
                                  DISPATCH_TIME_FOREVER, 0);
    });
    dispatch_resume(timer);
    CHECK(dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)) == 0);
    CHECK(events == 3);
    dispatch_source_cancel(timer);
    puts("after=1 source_timer=1");
}
#else
#include <sys/timerfd.h>
#include <stdint.h>

int main(void) {
    CHECK(usleep(10000) == 0);
    int fd = timerfd_create(CLOCK_MONOTONIC, 0);
    struct itimerspec spec = {.it_value.tv_nsec = 10000000};
    CHECK(fd >= 0 && timerfd_settime(fd, 0, &spec, NULL) == 0);
    uint64_t ticks;
    CHECK(read(fd, &ticks, sizeof ticks) == sizeof ticks && ticks == 1);
    puts("dispatch=unsupported linux_timerfd=1");
}
#endif
