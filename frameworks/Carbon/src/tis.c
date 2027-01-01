/* Text Input Sources subset (U18): the keyboard layouts X04 ships.
 * Original implementation. Sources are immortal framework-owned objects;
 * CFRetain/CFRelease on them are balanced no-ops (tirol_cf.h adapter). */
#include <Carbon/Carbon.h>
#include <stddef.h>
#include "ports.h"

CFStringRef kTISPropertyInputSourceID, kTISPropertyLocalizedName, kTISPropertyInputSourceCategory,
    kTISPropertyInputSourceType, kTISPropertyInputModeID, kTISPropertyInputSourceIsASCIICapable,
    kTISPropertyInputSourceIsEnableCapable, kTISPropertyInputSourceIsSelectCapable,
    kTISPropertyInputSourceIsEnabled, kTISPropertyInputSourceIsSelected, kTISPropertyUnicodeKeyLayoutData,
    kTISPropertyIconRef, kTISCategoryKeyboardInputSource, kTISTypeKeyboardLayout, kTISTypeKeyboardInputMode,
    kTISNotifySelectedKeyboardInputSourceChanged, kTISNotifyEnabledKeyboardInputSourcesChanged;

struct source {
    const char *id;
    const char *name;
    CFStringRef id_str, name_str;
    CFTypeRef obj;
};

/* Index = X04 layout number (ports.h). */
static struct source sources[] = {
    {"com.apple.keylayout.US", "U.S.", NULL, NULL, NULL},
    {"com.apple.keylayout.German", "German", NULL, NULL, NULL},
    {"com.apple.keylayout.ABC", "ABC", NULL, NULL, NULL},
};
#define NSOURCES ((int)(sizeof sources / sizeof sources[0]))

static CFStringRef str(const char *s) { return CFStringCreateWithCString(NULL, s, kCFStringEncodingUTF8); }

__attribute__((constructor)) static void tis_load(void)
{
    static const struct { CFStringRef *slot; const char *value; } keys[] = {
        {&kTISPropertyInputSourceID, "TISPropertyInputSourceID"},
        {&kTISPropertyLocalizedName, "TISPropertyLocalizedName"},
        {&kTISPropertyInputSourceCategory, "TISPropertyInputSourceCategory"},
        {&kTISPropertyInputSourceType, "TISPropertyInputSourceType"},
        {&kTISPropertyInputModeID, "TISPropertyInputModeID"},
        {&kTISPropertyInputSourceIsASCIICapable, "TISPropertyInputSourceIsASCIICapable"},
        {&kTISPropertyInputSourceIsEnableCapable, "TISPropertyInputSourceIsEnableCapable"},
        {&kTISPropertyInputSourceIsSelectCapable, "TISPropertyInputSourceIsSelectCapable"},
        {&kTISPropertyInputSourceIsEnabled, "TISPropertyInputSourceIsEnabled"},
        {&kTISPropertyInputSourceIsSelected, "TISPropertyInputSourceIsSelected"},
        {&kTISPropertyUnicodeKeyLayoutData, "TISPropertyUnicodeKeyLayoutData"},
        {&kTISPropertyIconRef, "TISPropertyIconRef"},
        {&kTISCategoryKeyboardInputSource, "TISCategoryKeyboardInputSource"},
        {&kTISTypeKeyboardLayout, "TISTypeKeyboardLayout"},
        {&kTISTypeKeyboardInputMode, "TISTypeKeyboardInputMode"},
        {&kTISNotifySelectedKeyboardInputSourceChanged, "TISNotifySelectedKeyboardInputSourceChanged"},
        {&kTISNotifyEnabledKeyboardInputSourcesChanged, "TISNotifyEnabledKeyboardInputSourcesChanged"},
    };
    for (size_t i = 0; i < sizeof keys / sizeof keys[0]; i++) *keys[i].slot = str(keys[i].value);
    for (int i = 0; i < NSOURCES; i++) {
        sources[i].id_str = str(sources[i].id);
        sources[i].name_str = str(sources[i].name);
        sources[i].obj = tirol_cf_static_object("TISInputSource", &sources[i]);
    }
}

static const struct source *source_of(TISInputSourceRef ref)
{
    return ref ? tirol_cf_static_payload(ref, "TISInputSource") : NULL;
}

/* "Copy" returns a +1 reference the caller releases; on immortal objects
 * the retain keeps the contract without lifetime effects. */
static TISInputSourceRef copy_current(void)
{
    int i = tirol_input_layout_current();
    if (i < 0 || i >= NSOURCES) return NULL;
    return CFRetain(sources[i].obj);
}

TISInputSourceRef TISCopyCurrentKeyboardInputSource(void) { return copy_current(); }
/* Every X04 layout is a keyboard layout and ASCII-capable (no IME ships). */
TISInputSourceRef TISCopyCurrentKeyboardLayoutInputSource(void) { return copy_current(); }
TISInputSourceRef TISCopyCurrentASCIICapableKeyboardInputSource(void) { return copy_current(); }
TISInputSourceRef TISCopyCurrentASCIICapableKeyboardLayoutInputSource(void) { return copy_current(); }

OSStatus TISSelectInputSource(TISInputSourceRef ref)
{
    const struct source *s = source_of(ref);
    if (s == NULL) return paramErr;
    return tirol_input_layout_select((int)(s - sources)) == 0 ? noErr : paramErr;
}

void *TISGetInputSourceProperty(TISInputSourceRef ref, CFStringRef key)
{
    const struct source *s = source_of(ref);
    if (s == NULL || key == NULL) return NULL;
    if (CFEqual(key, kTISPropertyInputSourceID)) return (void *)s->id_str;
    if (CFEqual(key, kTISPropertyLocalizedName)) return (void *)s->name_str;
    if (CFEqual(key, kTISPropertyInputSourceCategory)) return (void *)kTISCategoryKeyboardInputSource;
    if (CFEqual(key, kTISPropertyInputSourceType)) return (void *)kTISTypeKeyboardLayout;
    if (CFEqual(key, kTISPropertyInputModeID)) return NULL; /* layouts have no input mode */
    if (CFEqual(key, kTISPropertyInputSourceIsASCIICapable) || CFEqual(key, kTISPropertyInputSourceIsEnableCapable) ||
        CFEqual(key, kTISPropertyInputSourceIsSelectCapable) || CFEqual(key, kTISPropertyInputSourceIsEnabled))
        return (void *)kCFBooleanTrue;
    if (CFEqual(key, kTISPropertyInputSourceIsSelected))
        return (void *)(s - sources == tirol_input_layout_current() ? kCFBooleanTrue : kCFBooleanFalse);
    if (CFEqual(key, kTISPropertyUnicodeKeyLayoutData)) {
        tirol_unsupported("ktispropertyunicodekeylayoutdata");
        return NULL;
    }
    if (CFEqual(key, kTISPropertyIconRef)) {
        tirol_unsupported("ktispropertyiconref");
        return NULL;
    }
    return NULL; /* unknown keys return NULL, as for an absent property */
}

TISInputSourceRef TISCopyInputSourceForLanguage(CFStringRef language)
{
    (void)language;
    tirol_unsupported("tiscopyinputsourceforlanguage");
    return NULL;
}

CFArrayRef TISCreateInputSourceList(CFDictionaryRef properties, Boolean all)
{
    (void)properties;
    (void)all;
    tirol_unsupported("tiscreateinputsourcelist");
    return NULL;
}
