"""Exercise generated code with Linux CoreFoundation and GNUstep, no SDK."""
from pathlib import Path
import re
import subprocess
import sys

from prepare import HERE, prepare


def span(text, start, end):
    a = text.index(start)
    return text[a:text.index(end, a)]


dar, out, swift, base, objc = map(Path, sys.argv[1:])
prepare(dar, out)
src = dar / "src/frameworks"
ls = src / "CoreServices/src/LaunchServices"
hi = src / "ApplicationServices/HIServices/src"
running = (out / "LSRunning.m").read_text()
ax = (out / "AXTransport.c").read_text()
processes = (hi / "Processes.cpp").read_text()
# Linux does not provide libproc. Exclude the unrelated file and bundle lookups.
units = [
    span(running, "static CFTypeRef g_ourASN", "LSASNRef _LSCopyLSASNForAuditToken"),
    span(running, "static pid_t asnToPid(LSASNRef asn)", "static CFStringRef copyProcessExecutablePath"),
    span(running, "OSStatus _LSSetApplicationInformationItem", "if (CFEqual(what, _kLSExecutablePathKey))"),
    span(running, "if (CFEqual(what, _kLSApplicationTypeKey)", "static int comparePids"),
    span(running, "LSASNRef _LSASNCreateWithPid(CFAllocatorRef", "#if !LSD_USE_MACH_TRANSPORT"),
    span(processes, "OSErr GetCurrentProcess(", "// The frontmost process").replace("nullptr", "NULL"),
    span(ax, "static atomic_bool suspended", "static AXError performForSender"),
    span(ax, "static AXError performForSender", "\n}") + "\n}",
    span((ls.parent / "CarbonCore/CoreServicesPriv.cpp").read_text(), "Boolean _CSCheckFix(", "// Returns the CPU"),
]
# Linux CFSTR is a statement expression, so declare these as macros.
keys = re.findall(r'const CFStringRef (\w+) = (CFSTR\("[^"]+"\));', (ls / "constants.c").read_text())
(out / "units.h").write_text("".join(f"#define {k} {v}\n" for k, v in keys) + "\n".join(units))


def test(name, flags):
    subprocess.run(["clang", "-I", out, HERE / (name + (".m" if name == "proxy" else ".c")),
                    *flags, "-o", out / name], check=True)
    subprocess.run([out / name, out / "Browser.app/Browser"], check=True)


test("behavior", ["-fblocks", "-I", swift, "-I", swift / "Block", "-L", swift / "linux",
                  f"-Wl,-rpath,{swift}/linux", "-lFoundation", "-lBlocksRuntime"])
# Exercise real proxy code with a test-only process path and GNUstep bundle.
header = (ls / "LSBundleProxy.h").read_text().replace("#include <mach/message.h>", "")
body = (out / "LSBundleProxy.m").read_text()
(out / "proxy.inc").write_text(header + "\n" + body[body.index("@implementation"):])
app = out / "Browser.app"
(app / "Resources").mkdir(parents=True)
(app / "Browser").touch(mode=0o755)
(app / "Info.plist").touch()
(app / "Resources/Info-gnustep.plist").write_text(
    '{ CFBundleIdentifier = "org.example.browser"; NSExecutable = "Browser"; CFBundleExecutable = "Browser"; }')
test("proxy", ["-fobjc-runtime=gnustep-2.0", "-fblocks", "-fconstant-string-class=NSConstantString",
               "-I", base / "include", "-I", objc / "include", "-L", base / "lib", "-L", objc / "lib",
               f"-Wl,-rpath,{base}/lib:{objc}/lib", "-lgnustep-base", "-lobjc"])
