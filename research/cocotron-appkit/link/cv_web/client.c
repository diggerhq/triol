// SPDX-License-Identifier: Apache-2.0
#include <CoreGraphics/CGDirectDisplay.h>
#include <CoreVideo/CVDisplayLink.h>
#include <mach/mach_time.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
#define CHECK(x)                                                                               \
    do {                                                                                       \
        if (!(x)) {                                                                            \
            write(2, #x "\n", sizeof(#x));                                                     \
            return 40 + __LINE__;                                                              \
        }                                                                                      \
    } while (0)
static void val(const char *name, unsigned long x) {
    char buf[17] = "0000000000000000\n";
    for (int i = 15; i >= 0; i--, x >>= 4)
        buf[i] = "0123456789abcdef"[x & 15];
    write(2, name, __builtin_strlen(name));
    write(2, buf, 17);
}
static _Atomic unsigned count, failed;
static CVDisplayLinkRef linkRef;
static _Atomic uint64_t last, first, period;
static CVReturn tick(CVDisplayLinkRef link, const CVTimeStamp *now, const CVTimeStamp *next,
                     CVOptionFlags flags, CVOptionFlags *out, void *ctx) {
    if (!now || !next) {
        failed = 1;
        return kCVReturnError;
    }
    if (pthread_main_np() || link != linkRef || ctx != &count || flags || !out ||
        next->hostTime <= now->hostTime || now->hostTime <= last || !now->videoRefreshPeriod)
        failed = 1;
    if (!count) {
        first = now->hostTime;
        period = now->videoRefreshPeriod;
    }
    if (!(now->flags & kCVTimeStampVideoRefreshPeriodValid) ||
        now->videoTimeScale != 1000000000 || now->videoRefreshPeriod != period ||
        next->videoRefreshPeriod != period)
        failed = 1;
    last = now->hostTime;
    if (count == 2 && CVDisplayLinkStop(link) != 0)
        failed = 1;
    count++;
    return 0;
}
int main(void) {
    CGDirectDisplayID display = CGMainDisplayID();
    val("display ", display);
    CGDisplayModeRef mode = display ? CGDisplayCopyDisplayMode(display) : NULL;
    CHECK(display == 1 && mode);
    unsigned rate = mode ? (unsigned)(CGDisplayModeGetRefreshRate(mode) * 1000 + 0.5) : 0;
    if (mode)
        CGDisplayModeRelease(mode);
    val("rate ", rate);
    CHECK(!CVDisplayLinkCreateWithCGDisplay(display, &linkRef) && linkRef);
    CVTime time = CVDisplayLinkGetNominalOutputVideoRefreshPeriod(linkRef);
    val("value ", time.timeValue);
    val("scale ", time.timeScale);
    CHECK(time.timeValue == 1000 && time.timeScale == (rate ? rate : 60000) && !time.flags);
    CHECK(!CVDisplayLinkSetOutputCallback(linkRef, tick, &count));
    CVReturn rc = CVDisplayLinkStart(linkRef);
    val("start ", (unsigned)rc);
    CHECK(!rc);
    mach_timebase_info_data_t tb;
    CHECK(!mach_timebase_info(&tb));
    uint64_t start = mach_absolute_time();
    // C05 schedules its cooperative worker on syscall boundaries.
    while (count < 3 && (mach_absolute_time() - start) * tb.numer / tb.denom < 1000000000ULL)
        getppid();
    val("count ", count);
    CHECK(count == 3 && !failed);
    uint64_t span = (last - first) * tb.numer / tb.denom;
    val("span_ns ", span);
    val("period_ns ", period);
    CHECK(rate == 0 && period > 16665000 && period < 16668000 && span >= period);
    start = mach_absolute_time();
    while ((mach_absolute_time() - start) * tb.numer / tb.denom < 50000000)
        getppid();
    CHECK(count == 3 && !CVDisplayLinkStop(linkRef));
    CVDisplayLinkRelease(linkRef);
    write(2, "stopped\n", 8);
    return 37;
}
