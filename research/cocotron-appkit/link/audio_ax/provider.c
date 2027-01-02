// SPDX-License-Identifier: Apache-2.0
#include "api.h"

// This guest has no HAL devices, audio streams or notification service.
static int validate(U32 id, const Address *a)
{
    if (id != 1)
        return '!obj';
    if (!a)
        return 'nope';
    if (a->scope != 'glob' || a->element)
        return 'who?';
    switch (a->selector) {
    case 'prun':
    case 'dOut':
    case 'dev#':
        return 0;
    default:
        return 'who?';
    }
}

unsigned char AudioObjectHasProperty(U32 id, const Address *a)
{
    return !validate(id, a);
}

int AudioObjectGetPropertyDataSize(U32 id, const Address *a, U32 n, const void *q, U32 *size)
{
    int error = validate(id, a);
    if (error)
        return error;
    if (n || q || !size)
        return 'nope';
    *size = a->selector == 'dev#' ? 0 : sizeof(U32);
    return 0;
}

int AudioObjectGetPropertyData(U32 id, const Address *a, U32 n, const void *q, U32 *size, void *out)
{
    U32 needed;
    int error = AudioObjectGetPropertyDataSize(id, a, n, q, &needed);
    if (error)
        return error;
    if (!size || (needed && !out))
        return 'nope';
    if (*size < needed)
        return '!siz';
    // Process inactive and kAudioDeviceUnknown are both zero.
    if (needed)
        __builtin_memset(out, 0, sizeof(U32));
    *size = needed;
    return 0;
}

int AudioObjectSetPropertyData(U32 id, const Address *a, U32 n, const void *q, U32 size, const void *data)
{
    U32 needed;
    int error = AudioObjectGetPropertyDataSize(id, a, n, q, &needed);
    if (error)
        return error;
    if (needed && !data)
        return 'nope';
    if (size != needed)
        return '!siz';
    // No writable properties, even when the supplied value matches a read.
    return 'unop';
}

static int listener(U32 id, const Address *a, Listener block)
{
    int error = validate(id, a);
    if (error)
        return error;
    return block ? 'unop' : 'nope';
}

int AudioObjectAddPropertyListenerBlock(U32 id, const Address *a, void *queue, Listener block)
{
    (void)queue;
    return listener(id, a, block);
}

int AudioObjectRemovePropertyListenerBlock(U32 id, const Address *a, void *queue, Listener block)
{
    (void)queue;
    return listener(id, a, block);
}

// Process-wide client identity for testing, never an authorization decision.
static _Atomic int override;
int _AXGetClientForCurrentRequestUntrusted(void) { return override; }
void _AXSetClientIdentificationOverride(int client) { override = client; }
_Bool _AXUIElementRequestServicedBySecondaryAXThread(void) { return 0; }
int _AXUIElementUseSecondaryAXThread(_Bool enable) { return enable ? -25208 : 0; }
