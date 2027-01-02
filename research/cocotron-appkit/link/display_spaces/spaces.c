// SPDX-License-Identifier: Apache-2.0
#include "display.h"

extern CFUUIDRef _CGSDisplayCopyUUID(uint32_t);
extern int TirolLiveWindow(uint32_t);
extern int TirolMainThread(void);

static CFUUIDRef copyDisplay(uint32_t display)
{
    if (!display)
        display = CGMainDisplayID();
    return display ? _CGSDisplayCopyUUID(display) : NULL;
}

__attribute__((constructor))
static void connectDisplay(void)
{
    TirolInstallDisplayCopy(copyDisplay);
}

uint32_t CGSDefaultConnectionForThread(void)
{
    // C05 has only the process-wide default. No per-thread override.
    return CGSMainConnectionID();
}

uint64_t CGSGetActiveSpace(uint32_t connection)
{
    if (!connection || connection != CGSMainConnectionID())
        return 0;
    uint32_t display = CGMainDisplayID();
    // The only desktop belongs to this connection and display. A new
    // connection after shutdown must not recognize the previous token.
    return display ? ((uint64_t)display << 32) | connection : 0;
}

uint32_t CGSSpaceGetType(uint32_t connection, uint64_t space)
{
    return space && space == CGSGetActiveSpace(connection) ? 0 : UINT32_MAX;
}

CFArrayRef CGSCopySpacesForWindows(uint32_t connection, uint32_t mask, CFArrayRef windows)
{
    // Ghostty uses allSpaces (7). currentSpace (5) selects the same desktop.
    if ((mask != 7 && mask != 5) || !windows || !TirolMainThread() ||
        CFGetTypeID(windows) != CFArrayGetTypeID())
        return NULL;
    uint64_t space = CGSGetActiveSpace(connection);
    if (!space || space > INT64_MAX)
        return NULL;
    CFIndex count = CFArrayGetCount(windows);
    int member = 0;
    for (CFIndex i = 0; i < count; ++i) {
        CFNumberRef number = CFArrayGetValueAtIndex(windows, i);
        int64_t value;
        if (!number || CFGetTypeID(number) != CFNumberGetTypeID() ||
            CFNumberIsFloatType(number) || !CFNumberGetValue(number, kCFNumberSInt64Type, &value) ||
            value <= 0 || value > UINT32_MAX)
            return NULL;
        if (TirolLiveWindow((uint32_t)value))
            member = 1;
    }
    if (!member)
        return CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks);
    CFNumberRef number = CFNumberCreate(NULL, kCFNumberSInt64Type, &space);
    if (!number)
        return NULL;
    const void *values[] = { number };
    CFArrayRef result = CFArrayCreate(NULL, values, 1, &kCFTypeArrayCallBacks);
    CFRelease(number);
    return result;
}
