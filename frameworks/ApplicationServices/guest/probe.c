// Link against the actual guest CoreFoundation and ApplicationServices.
extern const void *const kAXTrustedCheckOptionPrompt;
extern const void *const kCFBooleanTrue;
extern const void *const kCFBooleanFalse;
extern unsigned char AXIsProcessTrusted(void);
extern unsigned char AXIsProcessTrustedWithOptions(const void *);
extern unsigned char CFEqual(const void *, const void *);
extern const void *CFDictionaryCreate(const void *, const void **, const void **,
                                      long, const void *, const void *);
extern void CFRelease(const void *);

int main(void) {
    const void *key = kAXTrustedCheckOptionPrompt;
    if (!key || !CFEqual(key, __builtin___CFStringMakeConstantString("AXTrustedCheckOptionPrompt")))
        return 41;
    if (CFEqual(key, __builtin___CFStringMakeConstantString("AXOtherKey"))) return 42;
    if (AXIsProcessTrusted() || AXIsProcessTrustedWithOptions(0)) return 43;
    for (int prompt = 0; prompt < 2; ++prompt) {
        const void *value = prompt ? kCFBooleanTrue : kCFBooleanFalse;
        if (!value) return 44;
        const void *options = CFDictionaryCreate(0, &key, &value, 1, 0, 0);
        if (!options) return 45;
        unsigned char trusted = AXIsProcessTrustedWithOptions(options);
        CFRelease(options);
        if (trusted || AXIsProcessTrusted()) return 46;
    }
    return 37;
}
