// Fixed US input source. CF owns the storage and callers release each Copy.
typedef const void *Ref;
extern Ref CFStringCreateWithCString(Ref, const char *, unsigned);
extern Ref CFDataCreate(Ref, const unsigned char *, long);
extern Ref CFRetain(Ref);
extern void CFRelease(Ref);
extern unsigned char CFEqual(Ref, Ref);

// Eager binds avoid a lazy dyld helper before framework initialization.
#define IMPORT(f) static __typeof__(&f) volatile call_##f = f
IMPORT(CFStringCreateWithCString);
IMPORT(CFDataCreate);
IMPORT(CFRetain);
IMPORT(CFRelease);
IMPORT(CFEqual);

Ref kTISPropertyInputSourceID;
Ref kTISPropertyUnicodeKeyLayoutData;
static Ref source, identifier, layout;
static const unsigned char us[] = {
#include "layout.inc"
};

static Ref string(const char *s) {
    return call_CFStringCreateWithCString(0, s, 0x08000100);
}

__attribute__((constructor)) static void initialize(void) {
    Ref idKey = string("TISPropertyInputSourceID");
    Ref dataKey = string("TISPropertyUnicodeKeyLayoutData");
    Ref name = string("com.apple.keylayout.US");
    Ref data = call_CFDataCreate(0, us, sizeof us);
    // A private CF object gives the opaque source its own retain count.
    Ref token = call_CFDataCreate(0, (const unsigned char *)"US", 2);
    if (!idKey || !dataKey || !name || !data || !token) {
        if (idKey) call_CFRelease(idKey);
        if (dataKey) call_CFRelease(dataKey);
        if (name) call_CFRelease(name);
        if (data) call_CFRelease(data);
        if (token) call_CFRelease(token);
        return;
    }
    kTISPropertyInputSourceID = idKey;
    kTISPropertyUnicodeKeyLayoutData = dataKey;
    identifier = name;
    layout = data;
    source = token;
}

Ref TISCopyCurrentKeyboardInputSource(void) {
    return source ? call_CFRetain(source) : 0;
}

Ref TISCopyCurrentKeyboardLayoutInputSource(void) {
    return source ? call_CFRetain(source) : 0;
}

Ref TISGetInputSourceProperty(Ref input, Ref key) {
    if (!input || input != source || !key) return 0;
    if (call_CFEqual(key, kTISPropertyInputSourceID)) return identifier;
    if (call_CFEqual(key, kTISPropertyUnicodeKeyLayoutData)) return layout;
    return 0;
}

// No input isolation service is available. Never advertise protection.
int EnableSecureEventInput(void) { return -4; }
int DisableSecureEventInput(void) { return -4; }
