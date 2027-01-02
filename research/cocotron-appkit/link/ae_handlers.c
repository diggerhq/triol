// Exercise the same dynamic handle and five C names as Foundation.
#include <AE/AE.h>
#include <dlfcn.h>

static OSErr callback(const AppleEvent *event, AppleEvent *reply, SRefCon ref) {
    return ref == (SRefCon)37 ? 0 : -1;
}

int main(void) {
    void *ae = dlopen("/System/Library/Frameworks/CoreServices.framework/Versions/A/"
                      "Frameworks/AE.framework/Versions/A/AE", RTLD_LAZY | RTLD_GLOBAL);
    if (!ae) return 41;
    __typeof__(&AEInstallEventHandler) install = dlsym(ae, "AEInstallEventHandler");
    __typeof__(&AERemoveEventHandler) remove = dlsym(ae, "AERemoveEventHandler");
    if (!install || !remove || !dlsym(ae, "AEDuplicateDesc") || !dlsym(ae, "AEDisposeDesc") ||
        !dlsym(ae, "AEGetAttributePtr")) return 42;
    AEEventHandlerUPP found = NULL;
    SRefCon ref = 0;
    const AEEventClass cls = 'Trol';
    const AEEventID id = 'test';
    if (install(cls, id, callback, (SRefCon)37, 0)) return 43;
    if (AEGetEventHandler(cls, id, &found, &ref, 0) || found != callback ||
        found(NULL, NULL, ref)) return 44;
    if (remove(cls, id, callback, 0)) return 45;
    if (AEGetEventHandler(cls, id, &found, &ref, 0) != errAEHandlerNotFound) return 46;
    return dlclose(ae) ? 47 : 37;
}
