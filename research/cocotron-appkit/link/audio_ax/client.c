// SPDX-License-Identifier: Apache-2.0
#include "api.h"

extern long write(int, const void *, unsigned long);
#define CHECK(expr) do { if (!(expr)) return 100 + __LINE__; } while (0)

int main(void)
{
    Address p = { 'prun', 'glob', 0 };
    U32 size = 8, data[] = { 42, 51 };
    CHECK(AudioObjectHasProperty(1, &p));
    CHECK(!AudioObjectGetPropertyData(1, &p, 0, 0, &size, data));
    CHECK(!data[0] && data[1] == 51 && size == 4);
    p.selector = 'dOut';
    data[0] = 19;
    size = 3;
    CHECK(AudioObjectGetPropertyData(1, &p, 0, 0, &size, data) == '!siz');
    CHECK(data[0] == 19 && size == 3);
    CHECK(!AudioObjectGetPropertyDataSize(1, &p, 0, 0, &size) && size == 4);
    CHECK(!AudioObjectGetPropertyData(1, &p, 0, 0, &size, data) && !data[0]);
    CHECK(AudioObjectGetPropertyData(data[0], &p, 0, 0, &size, data) == '!obj');
    CHECK(!AudioObjectHasProperty(0, &p));
    CHECK(AudioObjectGetPropertyData(1, &p, 1, data, &size, data) == 'nope');
    CHECK(AudioObjectGetPropertyData(1, &p, 0, 0, &size, 0) == 'nope');
    CHECK(AudioObjectAddPropertyListenerBlock(1, &p, 0, 0) == 'nope');
    CHECK(AudioObjectRemovePropertyListenerBlock(1, &p, 0, 0) == 'nope');
    // Opaque non-null token for the refusal path. No Blocks runtime is linked.
    // A provider must neither invoke nor retain this value.
    Listener token = (Listener)(void *)data;
    CHECK(AudioObjectAddPropertyListenerBlock(1, &p, 0, token) == 'unop');
    CHECK(AudioObjectRemovePropertyListenerBlock(1, &p, 0, token) == 'unop');
    p.selector = 'dev#';
    CHECK(!AudioObjectGetPropertyData(1, &p, 0, 0, &size, 0) && size == 0);
    p.element = 1;
    CHECK(!AudioObjectHasProperty(1, &p));
    CHECK(AudioObjectGetPropertyDataSize(1, &p, 0, 0, &size) == 'who?');
    CHECK(!_AXGetClientForCurrentRequestUntrusted());
    _AXSetClientIdentificationOverride(7);
    CHECK(_AXGetClientForCurrentRequestUntrusted() == 7);
    CHECK(_AXUIElementUseSecondaryAXThread(1) == -25208);
    CHECK(!_AXUIElementRequestServicedBySecondaryAXThread());
    CHECK(!_AXUIElementUseSecondaryAXThread(0));
    _AXSetClientIdentificationOverride(0);
    CHECK(!_AXGetClientForCurrentRequestUntrusted());
    CHECK(write(1, "audio AX passed\n", 16) == 16);
    return 37;
}
