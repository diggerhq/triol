// SPDX-License-Identifier: Apache-2.0
// Test inputs only. Use real CoreFoundation containers and UUID ownership.
#include "display.h"
#include <assert.h>
#include <stdio.h>
static uint32_t connection = 27, display = 82, live = 403;
static int mainThread = 1;
static CFUUIDRef identity;

uint32_t CGSMainConnectionID(void) { return connection; }
uint32_t CGMainDisplayID(void) { return display; }
int TirolMainThread(void) { return mainThread; }
int TirolLiveWindow(uint32_t number) { return live && number == live; }
CFUUIDRef _CGSDisplayCopyUUID(uint32_t number)
{
    return number && number == display ? CFRetain(identity) : NULL;
}

static CFNumberRef integer(int64_t n)
{
    return CFNumberCreate(NULL, kCFNumberSInt64Type, &n);
}

static CFArrayRef query(uint32_t mask, const void *value, const void *other)
{
    const void *values[] = { value, other };
    CFArrayRef ids = CFArrayCreate(NULL, values, other ? 2 : value ? 1 : 0, &kCFTypeArrayCallBacks);
    CFArrayRef spaces = CGSCopySpacesForWindows(connection, mask, ids);
    CFRelease(ids);
    return spaces;
}

int main(void)
{
    identity = CFUUIDCreate(NULL);
    CFUUIDRef a = CGDisplayCreateUUIDFromDisplayID(display);
    CFUUIDRef b = CGDisplayCreateUUIDFromDisplayID(0);
    assert(a && b && CFEqual(a, b) && !CGDisplayCreateUUIDFromDisplayID(1));
    CFRelease(a);
    assert(CFEqual(b, identity));
    CFRelease(b);
    CFRelease(identity);
    assert(CGSDefaultConnectionForThread() == connection);
    uint64_t s = CGSGetActiveSpace(connection);
    assert(s && CGSSpaceGetType(connection, s) == 0);
    assert(!CGSGetActiveSpace(0) && !CGSGetActiveSpace(connection + 1));
    assert(CGSSpaceGetType(connection, 0) == UINT32_MAX);
    assert(CGSSpaceGetType(connection + 1, s) == UINT32_MAX);
    CFNumberRef id = integer(live), unknown = integer(live + 1);
    for (int i = 0; i < 2; ++i) {
        CFArrayRef result = query(i ? 5 : 7, id, i ? unknown : id);
        assert(result && CFArrayGetCount(result) == 1);
        CFNumberRef token = CFRetain(CFArrayGetValueAtIndex(result, 0));
        CFRelease(result);
        int64_t n;
        assert(CFNumberGetValue(token, kCFNumberSInt64Type, &n) && (uint64_t)n == s);
        CFRelease(token);
    }
    assert(!CGSCopySpacesForWindows(connection, 7, NULL));
    assert(!CGSCopySpacesForWindows(connection, 7, (CFArrayRef)id));
    assert(!query(3, id, NULL) && !query(UINT32_MAX, id, NULL));
    assert(!query(7, id, kCFBooleanTrue));
    double value = live;
    CFNumberRef floating = CFNumberCreate(NULL, kCFNumberDoubleType, &value);
    assert(!query(7, floating, NULL));
    CFRelease(floating);
    int64_t bad[] = {0, -1, (int64_t)UINT32_MAX + 1};
    for (unsigned i = 0; i < 3; ++i) {
        CFNumberRef n = integer(bad[i]);
        assert(!query(7, n, NULL));
        CFRelease(n);
    }
    mainThread = 0;
    assert(!query(7, id, NULL));
    mainThread = 1;
    live = 0;
    CFArrayRef empty = query(7, id, unknown);
    assert(empty && CFArrayGetCount(empty) == 0);
    CFRelease(empty);
    empty = query(7, NULL, NULL);
    assert(empty && CFArrayGetCount(empty) == 0);
    CFRelease(empty);
    ++connection;
    assert(CGSSpaceGetType(connection, s) == UINT32_MAX);
    assert(CGSGetActiveSpace(connection) != s);
    display = 0;
    assert(!CGSGetActiveSpace(connection) && !CGDisplayCreateUUIDFromDisplayID(0));
    assert(!query(7, id, NULL));
    CFRelease(id);
    CFRelease(unknown);
    puts("PASS active space, window membership, stale IDs, masks, types and CF ownership");
}
