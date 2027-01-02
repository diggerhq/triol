// Included in AXTransport.c. Reject new requests before dispatch to providers.
static atomic_bool suspended;

AXError _AXUIElementNotifyProcessSuspendStatus(int status)
{
    if (status != 0 && status != 1)
        return kAXErrorIllegalArgument;
    atomic_store(&suspended, status == 1);
    return kAXErrorSuccess;
}
