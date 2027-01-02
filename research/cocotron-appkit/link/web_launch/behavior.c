#include <CoreFoundation/CoreFoundation.h>
#include <Block.h>
#include <assert.h>
#include <stdatomic.h>
#include <signal.h>
#include <unistd.h>
#define HOST_TEST 1
#define TIROL_STANDALONE 1
typedef int OSStatus, LSSessionID, AXError, AXOperation;
typedef CFTypeRef LSASNRef;
typedef bool (^LSServerConnectionAllowedBlock)(CFDictionaryRef);
typedef struct { UInt32 highLongOfPSN, lowLongOfPSN; } ProcessSerialNumber;
enum { noErr=0, unimpErr=-4, paramErr=-50, memFullErr=-108, procNotFound=-600,
       kLSDefaultSessionID=-2, kAXErrorSuccess=0, kAXErrorCannotComplete=-25204,
       kAXErrorInvalidUIElement=-25202, kAXErrorIllegalArgument=-25201,
       kAXOperationObserverAdd=10, kAXOperationObserverClose=12, kAXOperationAttributeNames=1 };
CFTypeRef _LSGetCurrentApplicationASN(void);
CFDictionaryRef _LSCopyApplicationInformation(int, CFTypeRef, int);
LSASNRef _LSASNCreateWithPid(CFAllocatorRef, pid_t);
static int calls;
static AXError perform(int op, uint64_t token, CFStringRef key, CFTypeRef arg, CFTypeRef *out)
{
    calls++;
    return 42;
}
#define axObserverRequest(...) 43
#include "units.h"
#include "daemon.c"

int main(void)
{
    const int s = kLSDefaultSessionID;
    assert(!_CSCheckFix(CFSTR("unknown")));
    _CSCheckFixDisable();
    assert(!_CSCheckFix(CFSTR("unknown")));
    assert(!_LSGetCurrentApplicationASN());
    assert(!_LSApplicationCheckIn(s, NULL));
    _LSSetApplicationLaunchServicesServerConnectionStatus(5, NULL);
    ProcessSerialNumber psn = {9, 9};
    assert(_RegisterApplication(NULL, &psn) == procNotFound && psn.lowLongOfPSN == 9);
    _LSSetApplicationLaunchServicesServerConnectionStatus(0, ^bool(CFDictionaryRef options) {
        _LSSetApplicationLaunchServicesServerConnectionStatus(0, NULL);
        return false;
    });
    assert(_RegisterApplication(NULL, NULL) == procNotFound && !_LSGetCurrentApplicationASN());
    assert(!SetApplicationIsDaemon(true) && GetApplicationIsDaemon());
    assert(!_RegisterApplication(NULL, &psn));
    assert(!psn.highLongOfPSN && psn.lowLongOfPSN == getpid());
    CFTypeRef asn = _LSGetCurrentApplicationASN();
    assert(asn && !_RegisterApplication(NULL, NULL) && asn == _LSGetCurrentApplicationASN());
    CFTypeRef type = _LSCopyApplicationInformationItem(s, asn, _kLSApplicationTypeKey);
    assert(CFEqual(type, _kLSApplicationBackgroundOnlyTypeKey));
    CFRelease(type);
    assert(!SetApplicationIsDaemon(false) && !GetApplicationIsDaemon());
    type = _LSCopyApplicationInformationItem(s, asn, _kLSApplicationTypeKey);
    assert(CFEqual(type, _kLSApplicationForegroundTypeKey));
    CFRelease(type);
    CFMutableStringRef name = CFStringCreateMutable(NULL, 0);
    CFStringAppend(name, CFSTR("Page"));
    CFDictionaryRef info = NULL;
    assert(!_LSSetApplicationInformationItem(s, asn, _kLSDisplayNameKey, name, &info));
    CFStringAppend(name, CFSTR(" changed"));
    CFRelease(name);
    assert(CFEqual(CFDictionaryGetValue(info, _kLSDisplayNameKey), CFSTR("Page")));
    CFRelease(info);
    CFTypeRef foreign = _LSASNCreateWithPid(NULL, getpid()+1);
    assert(_LSSetApplicationInformationItem(s, foreign, _kLSDisplayNameKey, CFSTR("other"), &info));
    assert(!info);
    CFRelease(foreign);
    assert(_LSSetApplicationInformationItem(s, asn, _kLSDisplayNameKey, (CFStringRef)kCFBooleanTrue, NULL));
    CFTypeRef item = _LSCopyApplicationInformationItem(s, asn, _kLSDisplayNameKey);
    assert(CFEqual(item, CFSTR("Page")));
    CFRelease(item);
    CFStringRef key = _kLSPersistenceSuppressRelaunchAtLoginKey;
    assert(!_LSSetApplicationInformationItem(s, asn, key, (CFStringRef)kCFBooleanTrue, NULL));
    item = _LSCopyApplicationInformationItem(s, asn, key);
    assert(item == kCFBooleanTrue);
    CFRelease(item);
    assert(CFEqual(kLSQuarantineTypeKey, CFSTR("LSQuarantineType")));
    assert(CFEqual(kLSQuarantineTypeWebDownload, CFSTR("LSQuarantineTypeWebDownload")));
    assert(CFEqual(kLSQuarantineAgentBundleIdentifierKey, CFSTR("LSQuarantineAgentBundleIdentifier")));
    CFTypeRef result = kCFBooleanTrue;
    assert(!_AXUIElementNotifyProcessSuspendStatus(1));
    assert(_AXUIElementNotifyProcessSuspendStatus(7) == kAXErrorIllegalArgument);
    assert(performForSender(1, 0, 0, 0, NULL, NULL, &result) == kAXErrorCannotComplete && !result && !calls);
    assert(!_AXUIElementNotifyProcessSuspendStatus(0));
    assert(performForSender(1, 0, 0, 0, NULL, NULL, &result) == 42 && calls == 1);
    puts("registration, policy, metadata, constants and AX dispatch passed");
}
