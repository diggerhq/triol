// SPDX-License-Identifier: Apache-2.0
// Included in TextServices.c after g_tsmLock. WebHTMLView has no input
// context in password fields. Never redirect NULL to the active document.
static CFArrayRef password_sources;

static OSStatus password_set(UInt32 size, const void *bytes)
{
    CFArrayRef sources;
    if (!bytes || size != sizeof sources)
        return paramErr;
    memcpy(&sources, bytes, sizeof sources);
    if (!sources || CFGetTypeID(sources) != CFArrayGetTypeID())
        return paramErr;
    // Retain the contents even if the caller used non-retaining callbacks.
    CFIndex count = CFArrayGetCount(sources);
    CFMutableArrayRef next = CFArrayCreateMutable(NULL, count, &kCFTypeArrayCallBacks);
    if (!next)
        return memFullErr;
    for (CFIndex i = 0; i < count; ++i) {
        const void *item = CFArrayGetValueAtIndex(sources, i);
        if (!item || CFGetTypeID(item) != CFDictionaryGetTypeID() ||
            CFDictionaryGetValue(item, kTISPropertyInputSourceIsASCIICapable) != kCFBooleanTrue ||
            CFDictionaryGetValue(item, kTISPropertyInputSourceIsEnabled) != kCFBooleanTrue ||
            !CFDictionaryGetValue(item, kTISPropertyInputSourceCategory) ||
            !CFEqual(kTISCategoryKeyboardInputSource,
                     CFDictionaryGetValue(item, kTISPropertyInputSourceCategory))) {
            CFRelease(next);
            return paramErr;
        }
        CFArrayAppendValue(next, item);
    }
    pthread_mutex_lock(&g_tsmLock);
    CFArrayRef old = password_sources;
    password_sources = next;
    pthread_mutex_unlock(&g_tsmLock);
    if (old)
        CFRelease(old);
    return noErr;
}

static OSStatus password_get(UInt32 size, UInt32 *actual, void *buffer)
{
    OSStatus result = tsmDocPropertyNotFoundErr;
    pthread_mutex_lock(&g_tsmLock);
    if (password_sources) {
        if (actual)
            *actual = sizeof password_sources;
        result = noErr;
        if (buffer) {
            if (size < sizeof password_sources)
                result = tsmDocPropertyBufferTooSmallErr;
            else
                memcpy(buffer, &password_sources, sizeof password_sources);
        }
    }
    pthread_mutex_unlock(&g_tsmLock);
    return result;
}

static OSStatus password_remove(void)
{
    pthread_mutex_lock(&g_tsmLock);
    CFArrayRef old = password_sources;
    password_sources = NULL;
    pthread_mutex_unlock(&g_tsmLock);
    if (!old)
        return tsmDocPropertyNotFoundErr;
    CFRelease(old);
    return noErr;
}
