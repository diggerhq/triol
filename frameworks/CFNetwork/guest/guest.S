// N07 guest entry points: CFNetwork's public C API, not implemented yet.
// Only link this object into the speculative guest; there is no host fallback.
// Each symbol raises the C06 unsupported SVC (T0 UNSUPPORTED), then stops
// hard if the handler resumes. Symbol names are public interface facts.
.text
.p2align 2
.macro pending symbol
.globl _\symbol
_\symbol:
    svc #0x1051
    brk #0x4e07
.endm

pending CFHTTPMessageCreateRequest
pending CFHTTPMessageCreateResponse
pending CFHTTPMessageCreateEmpty
pending CFHTTPMessageCopyHeaderFieldValue
pending CFHTTPMessageCopyAllHeaderFields
pending CFHTTPMessageSetHeaderFieldValue
pending CFHTTPMessageSetBody
pending CFHTTPMessageCopyBody
pending CFHTTPMessageAppendBytes
pending CFHTTPMessageIsHeaderComplete
pending CFHTTPMessageGetResponseStatusCode
pending CFHTTPMessageCopySerializedMessage
pending CFHTTPMessageCopyRequestURL
pending CFHTTPMessageCopyRequestMethod
pending CFReadStreamCreateForHTTPRequest
pending CFStreamCreatePairWithSocketToHost
pending CFHostCreateWithName
pending CFHostStartInfoResolution
pending CFHostGetAddressing
pending CFNetworkCopySystemProxySettings
pending CFNetworkCopyProxiesForURL
