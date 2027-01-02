// SPDX-License-Identifier: Apache-2.0
#include "RemoteAX.h"
#include "ElementCodec.h"
#include <unistd.h>

CFDataRef TirolAXCopyRemoteToken(AXUIElementRef local) {
    AXServerToken token;
    if (!local || !AXServerGetToken(local, &token) || !primaryToken(token))
        return NULL;
    // AXServerGetToken verifies local ownership and the running server version.
    return encodeElement(local, getpid(), local->pidVersion);
}

AXUIElementRef TirolAXCreateRemoteElement(CFDataRef data) {
    AXUIElementRef element = decodeElement(data, getpid());
    if (!element) return NULL;
    // The transport checks the registry version before sending, then the
    // reply's audit PID/version. A local request bypasses both (rejected above).
    CFTypeRef role = NULL;
    AXError status = AXUIElementCopyAttributeValue(element, CFSTR("AXRole"), &role);
    Boolean live = status == kAXErrorSuccess && role &&
        CFGetTypeID(role) == CFStringGetTypeID() && CFStringGetLength(role) > 0;
    if (role) CFRelease(role);
    if (live) return element;
    CFRelease(element);
    return NULL;
}
