// Standalone HI has no WindowServer. Express daemon status through LS.
#ifndef HOST_TEST
#include <HIServices/HIServices.h>
#include <CarbonCore/MacErrors.h>
#include <LaunchServices/LaunchServicesPriv.h>
#endif
#include <stdatomic.h>
static atomic_bool daemonMode;

OSStatus SetApplicationIsDaemon(Boolean enabled)
{
    _LSSetApplicationLaunchServicesServerConnectionStatus(enabled ? 2 : 0, NULL);
    atomic_store(&daemonMode, !!enabled);
    return noErr;
}

Boolean GetApplicationIsDaemon(void)
{
    return atomic_load(&daemonMode);
}

OSStatus _RegisterApplication(CFDictionaryRef options, ProcessSerialNumber *out)
{
    if (options && CFGetTypeID(options) != CFDictionaryGetTypeID())
        return paramErr;
    CFDictionaryRef empty = NULL;
    if (!options) {
        empty = CFDictionaryCreate(NULL, NULL, NULL, 0,
                                   &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
        if (!empty)
            return memFullErr;
        options = empty;
    }
    CFDictionaryRef result = _LSApplicationCheckIn(kLSDefaultSessionID, options);
    if (empty)
        CFRelease(empty);
    if (!result)
        return procNotFound;
    CFRelease(result);
    return out ? GetCurrentProcess(out) : noErr;
}
