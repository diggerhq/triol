// Only link this object in the speculative guest. No host fallback.
// The C06 unsupported SVC precedes a hard stop if the handler resumes.
.text
.p2align 2
.macro pending symbol
.globl _\symbol
_\symbol:
    svc #0x1051
    brk #0x5302
.endm

pending SecCertificateCreateWithData
pending SecCertificateCopyData
pending SecCertificateCopyKey
pending SecTrustCreateWithCertificates
pending SecTrustSetAnchorCertificates
pending SecTrustSetVerifyDate
pending SecTrustEvaluate
pending SecTrustEvaluateWithError
pending SecKeyCopyPublicKey
pending SecKeyVerifySignature
pending SecItemAdd
pending SecItemCopyMatching
pending SecItemUpdate
pending SecItemDelete
pending SecRandomCopyBytes
