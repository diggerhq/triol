"""Per-unit changes to the frozen N01 profile."""
from pathlib import Path

HERE = Path(__file__).resolve().parent


def options(work):
    ext = work / 'src/darling/src/external'
    links = work / 'links'
    for name, target in {
        'arch/mach-o/arch.h': 'cctools/include/mach-o/arch.h',
        'log/os/log.h': 'xnu/libkern/os/log.h',
        'cdsa/security_cdsa_utils': 'security/OSX/libsecurity_cdsa_utils/lib',
    }.items():
        path = links / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.symlink_to(ext / target)
    return {
        'darling': ['-DDARLING'],
        'objc': ['-x', 'objective-c'],
        'frame': ['-include', HERE / 'shims/frame.h'],
        'compare': ['-include', HERE / 'shims/compare.h'],
        'cookie': ['-include', HERE / 'shims/cookie.h'],
        'exception': ['-include', 'Foundation/NSException.h'],
        'directories': ['-include', 'NSSystemDirectories.h'],
        'stderr': ['-DDARLING_NO_LIBDISPATCH=1'],
        'dns': ['-I', work / 'src/mDNSResponder/mDNSShared'],
        'dns-api': ['-DDNS_SD_SUPPORT=1'],
        'curl': ['-I', work / 'src/curl/include'],
        'cxx': ['-I', ext / 'libcxx/include'],
        'xml': ['-I', ext / 'libxml2/libxml2/include'],
        'xml-config': ['-I', ext / 'libxml2/Pregenerated Files/include'],
        'asn': ['-I', ext / 'security/darling/include'],
        'cdsa': ['-I', links / 'cdsa'],
        'log': ['-I', links / 'log'],
        'arch': ['-I', links / 'arch'],
        'checked-add': ['-I', HERE / 'shims'],
        'krb-error': ['-I', HERE / 'shims'],
    }


# Basenames are unique except for the two CFNetServices sources.
GROUPS = {
    'darling': 'CFHTTPAuthentication.c NSConnection.m NSData.m NSFileHandle.m NSKeyedArchiver.m NSPlatform.m NSPlatform_posix.m NSPort.m NSUserDefaults.m',
    'darling objc': 'CFRuntime.c',
    'objc': 'NSPredicateParser.tab.c',
    'frame': 'NSForwarding.m NSInvocation.m NSMethodSignature.m NSKeyedPortCoder.m NSXPCEncoder.m NSXPCSerializationObjC.m',
    'frame darling': 'NSUnkeyedPortCoder.m',
    'frame log': 'NSXPCDecoder.m NSXPCConnection.m',
    'log': 'NSTask.m NSXPCActivationCompletions.m _NSXPCDistantObject.m',
    'cookie': 'NSHTTPCookie.m',
    'compare': 'NSConstantNumbers.m',
    'exception': 'NSLayoutAnchor.m',
    'directories': 'CFSystemDirectories.c',
    'stderr': 'CFUtilities.c',
    'dns': 'src/CFNetServices.c',
    'dns dns-api': 'CFNetServiceBrowser.c CFNetServiceMonitor.c',
    'curl': 'NSCFURLSession.m NSCFURLSessionWebSocketTask.m NSURLSession.m NSURLSessionCurl.m NSURLSessionCurlErrors.m NSURLSessionHTTPAuth.c NSURLSessionTLS.c NSURLSessionUploadStream.c',
    'cxx': 'DarlingLayout.mm DarlingLayoutCatch.cpp',
    'xml xml-config': 'NSXMLDocument.m NSXMLElement.m NSXMLNode.m',
    'asn': 'spnegoDER.cpp',
    'cdsa': 'NtlmGenerator.cpp security_cdsa_utils.c',
    'krb-error cdsa asn': 'spnegoBlob.cpp',
    'arch': 'CFBundle_Binary.c CFBundle_Grok.c',
    'checked-add': 'CFRunLoop.c',
    'runtime.patch': 'GSObjCRuntime.m',
    'size.patch': 'ntlmBlobPriv.cpp',
    'blocked': 'spnegoKrb.cpp JavaScriptGlue.c NetServices/CFNetServices.c DeprecatedDNSServiceDiscovery.c CFSocketStream.c CFBasicHashFindBucket.m GSFFIInvocation.m',
}


def profile(file):
    key = Path(file).name
    if key == 'CFNetServices.c':
        key = '/'.join(file.split('/')[-2:])
    result, = [p for p, names in GROUPS.items() if key in names.split()]
    return result


def classify(file, error):
    if 'SecureTransportPriv.h' in error or 'JavaScriptGlue.h' in error:
        return 'private Apple header'
    if 'marg_list' in error or '_frame' in error:
        return 'objc4 ABI'
    if file.endswith(('GSObjCRuntime.m', 'ntlmBlobPriv.cpp')):
        return 'API signature mismatch'
    if file.endswith('NSPredicateParser.tab.c'):
        return 'Objective-C language'
    if 'darling' in profile(file).split() or 'FIND_BUCKET' in error:
        return 'Darling macro'
    return 'missing open header'
