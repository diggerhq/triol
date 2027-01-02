"""Writes the fixture plists with Python's plistlib (an independent plist writer).

These are authored here in the form macOS writes them (XML with the Apple DOCTYPE, or
bplist00). They are NOT captured from a Mac; see README.md "Evidence".
Run: python3 -I fixtures/gen.py fixtures
"""
import plistlib, sys, os

out = sys.argv[1]
def w(rel, obj, fmt=plistlib.FMT_XML):
    p = os.path.join(out, rel)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "wb") as f:
        plistlib.dump(obj, f, fmt=fmt, sort_keys=True)

w("LaunchDaemons/org.tirol.echod.plist", {
    "Label": "org.tirol.echod",
    "ProgramArguments": ["/usr/local/libexec/echod", "org.tirol.echo"],
    "MachServices": {"org.tirol.echo": True},
})
w("LaunchDaemons/org.tirol.hidden.plist", {
    "Label": "org.tirol.hidden",
    "Program": "/usr/local/libexec/probe",
    "ProgramArguments": ["probe", "org.tirol.hidden"],
    "MachServices": {"org.tirol.hidden": {"HideUntilCheckIn": True}},
})
w("LaunchDaemons/org.tirol.flaky.plist", {
    "Label": "org.tirol.flaky",
    "ProgramArguments": ["/usr/local/libexec/fail"],
    "RunAtLoad": True,
    "KeepAlive": True,
    "StandardOutPath": "/dev/null",
})
w("LaunchDaemons/org.tirol.interval.plist", {
    "Label": "org.tirol.interval",
    "ProgramArguments": ["/usr/bin/true"],
    "StartInterval": 300,
})
# Agents: one per session type, the Aqua one binary as Xcode and `plutil -convert
# binary1` leave them.
w("LaunchAgents/org.tirol.gui-echo.plist", {
    "Label": "org.tirol.gui-echo",
    "ProgramArguments": ["/usr/local/libexec/echod", "org.tirol.gui-echo"],
    "MachServices": {"org.tirol.gui-echo": True},
    "LimitLoadToSessionType": "Aqua",
    "EnvironmentVariables": {"LANG": "en_US.UTF-8"},
}, plistlib.FMT_BINARY)
w("LaunchAgents/org.tirol.bg-echo.plist", {
    "Label": "org.tirol.bg-echo",
    "ProgramArguments": ["/usr/local/libexec/echod", "org.tirol.bg-echo"],
    "MachServices": {"org.tirol.bg-echo": True},
    "LimitLoadToSessionType": ["Background"],
    "ProcessType": "Background",
})
w("Demo.app/Contents/XPCServices/org.tirol.Demo.Helper.xpc/Contents/Info.plist", {
    "CFBundleIdentifier": "org.tirol.Demo.Helper",
    "CFBundleExecutable": "Helper",
    "CFBundlePackageType": "XPC!",
    "CFBundleName": "Helper",
    "XPCService": {"ServiceType": "Application"},
})
# Every value type, for the XML/binary agreement test.
every = {
    "s": "caf\u00e9 <&>", "i": -42, "big": 2**40, "r": 1.5, "t": True, "f": False,
    "d": b"\x00\x01binary\xff", "a": [1, "two", [3]], "e": {}, "ea": [],
    "date": __import__("datetime").datetime(2001, 1, 2, 3, 4, 5),
    "u": "\u65e5\u672c",
}
w("every.xml.plist", every)
w("every.bin.plist", every, plistlib.FMT_BINARY)
