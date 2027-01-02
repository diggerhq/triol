"""Generate scratch sources and additive export lists from pinned Darling."""
import hashlib
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
LS = """_OBJC_CLASS_$_LSBundleProxy
__LSApplicationCheckIn
__LSGetCurrentApplicationASN
__LSSetApplicationInformationItem
__LSSetApplicationLaunchServicesServerConnectionStatus
__kLSDisplayNameKey
__kLSPersistenceSuppressRelaunchAtLoginKey
_kLSQuarantineAgentBundleIdentifierKey
_kLSQuarantineTypeKey
_kLSQuarantineTypeWebDownload"""
HI = "_SetApplicationIsDaemon\n__RegisterApplication"
AX = "__AXUIElementNotifyProcessSuspendStatus"
CC = "__CSCheckFixDisable"


def pinned(path, digest):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"wrong source revision: {path}")
    return data.decode()


def prepare(root, out):
    out.mkdir()
    ls = root / "src/frameworks/CoreServices/src/LaunchServices"
    hi = root / "src/frameworks/ApplicationServices/HIServices/src"
    running = pinned(ls / "LSRunning.m", "ddf2a1a974c4af233477bb42d18bdd3c864cc7995c9c78386afa20a144e5c5b8")
    proxy = pinned(ls / "LSBundleProxy.m", "bb00493747e19e6b0987c439b370027f9457b8b717413d0fb67619bb6f6fc44e")
    pinned(ls / "constants.c", "3dab17e0552de7e318534ddca3f5c723e7dabb81b79cdc562d85ebadb2bbff28")
    ax = pinned(hi / "AXTransport.c", "d6e05acbce89bb415d7bd7a78592856eed2d4a99ff350eab062ce4f9e7390161")

    # Keep real XPC by default. Only explicitly standalone builds use local identity.
    a = running.index("void _LSSetApplicationLaunchServicesServerConnectionStatus")
    b = running.index("LSASNRef _LSASNCreateWithPid", a)
    running = running[:a] + running[b:]
    a = running.index("CFDictionaryRef _LSApplicationCheckIn")
    b = running.index("CFMutableDictionaryRef modAppInfo", a)
    running = running[:a] + """
static pid_t asnToPid(LSASNRef);
""" + (HERE / "policy.inc").read_text() + """
CFDictionaryRef _LSApplicationCheckIn(LSSessionID sessionID, CFDictionaryRef applicationInfo)
{
    if (sessionID != kLSDefaultSessionID || !applicationInfo ||
        CFGetTypeID(applicationInfo) != CFDictionaryGetTypeID() || !permitCheckIn(applicationInfo))
        return NULL;
    """ + running[b:]
    running = running.replace("pid_t pid = registeredProcess(LSD_OP_ASN_CHECKIN, NULL);", """
#ifdef TIROL_STANDALONE
    pid_t pid = getpid();
#elif LSD_USE_MACH_TRANSPORT
    pid_t pid = -1;
#else
    pid_t pid = registeredProcess(LSD_OP_ASN_CHECKIN, NULL);
#endif""").replace("return modAppInfo;\n#endif", "return modAppInfo;")
    running = "#include <Block.h>\n" + running
    a = running.index("if (asnToPid(asn) != getpid()")
    running = running[:a] + """if (key && (CFEqual(key, _kLSDisplayNameKey) ||
        CFEqual(key, _kLSPersistenceSuppressRelaunchAtLoginKey) ||
        CFEqual(key, CFSTR("LSActivePageUserVisibleOriginsKey"))))
        return setMetadata(sessionID, asn, key, value, info);

    """ + running[a:]
    a = running.index("if (pid < 0 || !what")
    running = running[:a] + """if (pid == getpid() && what && sessionID == kLSDefaultSessionID) {
        CFTypeRef item = copyMetadata(what);
        if (item)
            return item;
    }
    """ + running[a:]
    running = running.replace("kCFBundleIdentifierKey };", """kCFBundleIdentifierKey,
        _kLSPersistenceSuppressRelaunchAtLoginKey, CFSTR("LSActivePageUserVisibleOriginsKey") };""")
    (out / "LSRunning.m").write_text(running)
    # Return the concrete base proxy. Do not pull in the forwarding subclass.
    (out / "LSBundleProxy.m").write_text(proxy.replace("LSApplicationProxy", "LSBundleProxy"))
    a = ax.index("static AXError performForSender(")
    b = ax.index("{", a) + 1
    ax = ax[:a] + (HERE / "suspend.inc").read_text() + ax[a:b] + """
    *result = NULL;
    if (atomic_load(&suspended))
        return kAXErrorCannotComplete;
""" + ax[b:]
    (out / "AXTransport.c").write_text(ax)
    for name, names in (("LaunchServices", LS), ("HIServices", HI), ("CarbonCore", CC), ("AX", AX)):
        (out / (name + ".add")).write_text(names + "\n")


if __name__ == "__main__":
    prepare(*(Path(arg) for arg in sys.argv[1:]))
