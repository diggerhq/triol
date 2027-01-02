// Included in LSRunning.m. Share its ASN and type lock with existing clients.
static uint64_t connectionFlags;
static CFMutableDictionaryRef metadata;

static bool permitCheckIn(CFDictionaryRef options)
{
    pthread_mutex_lock(&g_typeLock);
    bool enabled = !(connectionFlags & 1);
    LSServerConnectionAllowedBlock filter = g_connectionAllowedBlock
        ? Block_copy(g_connectionAllowedBlock) : NULL;
    pthread_mutex_unlock(&g_typeLock);
    // A caller's filter may itself change policy.
    bool allowed = enabled && (!filter || filter(options));
    if (filter)
        Block_release(filter);
    return allowed;
}

void _LSSetApplicationLaunchServicesServerConnectionStatus(
    uint64_t flags, LSServerConnectionAllowedBlock filter)
{
    LSServerConnectionAllowedBlock next = filter ? Block_copy(filter) : NULL;
    pthread_mutex_lock(&g_typeLock);
    LSServerConnectionAllowedBlock previous = g_connectionAllowedBlock;
    g_connectionAllowedBlock = next;
    if (flags & 2)
        g_applicationType = _kLSApplicationBackgroundOnlyTypeKey;
    else if (connectionFlags & 2)
        g_applicationType = _kLSApplicationForegroundTypeKey;
    connectionFlags = flags;
    pthread_mutex_unlock(&g_typeLock);
    if (previous)
        Block_release(previous);
}

static CFTypeRef copyMetadata(CFTypeRef key)
{
    pthread_mutex_lock(&g_typeLock);
    CFTypeRef value = metadata ? CFDictionaryGetValue(metadata, key) : NULL;
    if (value)
        CFRetain(value);
    pthread_mutex_unlock(&g_typeLock);
    return value;
}

static OSStatus setMetadata(int session, LSASNRef asn, CFStringRef key,
                            CFTypeRef value, CFDictionaryRef *info)
{
    if (session != kLSDefaultSessionID || asnToPid(asn) != getpid() ||
        !_LSGetCurrentApplicationASN() || !value)
        return paramErr;
    CFTypeRef snapshot = NULL;
    if (CFEqual(key, _kLSDisplayNameKey) && CFGetTypeID(value) == CFStringGetTypeID())
        snapshot = CFStringCreateCopy(NULL, value);
    else if (CFEqual(key, _kLSPersistenceSuppressRelaunchAtLoginKey) &&
             CFGetTypeID(value) == CFBooleanGetTypeID())
        snapshot = CFRetain(value);
    else if (CFEqual(key, CFSTR("LSActivePageUserVisibleOriginsKey")) &&
             CFGetTypeID(value) == CFArrayGetTypeID())
        snapshot = CFArrayCreateCopy(NULL, value);
    else
        return paramErr;
    if (!snapshot)
        return memFullErr;
    pthread_mutex_lock(&g_typeLock);
    if (!metadata)
        metadata = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks,
                                            &kCFTypeDictionaryValueCallBacks);
    bool ok = metadata != NULL;
    if (ok)
        CFDictionarySetValue(metadata, key, snapshot);
    pthread_mutex_unlock(&g_typeLock);
    CFRelease(snapshot);
    if (!ok)
        return memFullErr;
    if (info)
        *info = _LSCopyApplicationInformation(session, asn, 0);
    return noErr;
}
