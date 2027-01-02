// SPDX-License-Identifier: Apache-2.0
// Standalone client for the real SDK. Run with the combined kernel library.
#include <dispatch/dispatch.h>
#include <mach/mach_time.h>
#include <time.h>

int main(void) {
    mach_timebase_info_data_t ratio;
    if (mach_timebase_info(&ratio) || !ratio.numer || !ratio.denom) return 1;
    const uint64_t ns = 50000000;
    const uint64_t ticks = (ns * ratio.denom + ratio.numer - 1) / ratio.numer;
    dispatch_semaphore_t sem = dispatch_semaphore_create(0);
    if (!sem) return 2;
    uint64_t start = mach_absolute_time();
    if (!dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, ns))) return 3;
    if (mach_absolute_time() - start < ticks) return 4;

    dispatch_semaphore_signal(sem);
    if (dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, ns))) return 5;
    dispatch_release(sem);

    const struct timespec interval = {0, ns};
    start = mach_absolute_time();
    if (nanosleep(&interval, NULL)) return 6;
    if (mach_absolute_time() - start < ticks) return 7;
    return 37;
}
