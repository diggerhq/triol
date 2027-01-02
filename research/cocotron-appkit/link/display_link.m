#include <CoreVideo/CVDisplayLink.h>
#include <unistd.h>

static CVDisplayLinkRef expected;
static unsigned frames, failed;

static CVReturn tick(CVDisplayLinkRef link, const CVTimeStamp *now,
                     const CVTimeStamp *out, CVOptionFlags inFlags,
                     CVOptionFlags *outFlags, void *info) {
    if (link != expected || info != &frames || !now || !out || !outFlags ||
        inFlags || !now->hostTime || !out->hostTime || out->videoRefreshPeriod <= 0 ||
        !(out->flags & kCVTimeStampVideoRefreshPeriodValid))
        __atomic_store_n(&failed, 1, __ATOMIC_RELEASE);
    __atomic_add_fetch(&frames, 1, __ATOMIC_RELEASE);
    return kCVReturnSuccess;
}

static unsigned count(void) {
    return __atomic_load_n(&frames, __ATOMIC_ACQUIRE);
}

int main(void) {
    if (CVDisplayLinkCreateWithActiveCGDisplays(&expected) || !expected)
        return 80;
    if (CVDisplayLinkIsRunning(expected) ||
        CVDisplayLinkSetCurrentCGDisplay(expected, CGMainDisplayID()))
        return 81;
    if (CVDisplayLinkSetOutputCallback(expected, tick, &frames))
        return 82;
    for (int run = 0; run < 2; ++run) {
        unsigned start = count();
        if (CVDisplayLinkStart(expected) || !CVDisplayLinkIsRunning(expected))
            return 83;
        for (int i = 0; i < 500 && count() - start < 3; ++i)
            usleep(10000);
        if (CVDisplayLinkStop(expected) || CVDisplayLinkIsRunning(expected))
            return 84;
        unsigned stopped = count();
        if (stopped - start < 3 || __atomic_load_n(&failed, __ATOMIC_ACQUIRE))
            return 85;
        usleep(100000);
        if (count() != stopped)
            return 86;
    }
    CVDisplayLinkRelease(expected);
    return 37;
}
