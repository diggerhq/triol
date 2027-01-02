# SPDX-License-Identifier: Apache-2.0
"""Build and check the measured Objective-C UserNotifications subset."""

import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.appkit import exports
from link.check import digest, output, probe
from link.strict import CF, FD, OBJC, SYSTEM

require = probe.require_equal
cache, src, sdk, thin, work = (Path(x).resolve() for x in sys.argv[1:])
name = "/System/Library/Frameworks/UserNotifications.framework/Versions/A/UserNotifications"
classes = [
    "MutableNotificationContent",
    "NotificationAction",
    "NotificationCategory",
    "NotificationRequest",
    "NotificationSound",
    "UserNotificationCenter",
]
api = {"_OBJC_CLASS_$_UN" + s for s in classes} | {
    "_UNNotificationDefaultActionIdentifier",
    "_UNNotificationDismissActionIdentifier",
}
require("Ghostty", digest(thin), probe.PIN["sha256"])
data = thin.read_bytes()
require("ordinal 23", probe.macho.read(data)["dylibs"][22]["name"], name)
require(
    "notification demand",
    {(n, w) for n, o, w in probe.chained(data) if o == 23},
    {(n, False) for n in api},
)
darling = src / "darling"
pin = "2e20fd3dfb6c93ffa52a38288c779be77bd256a0"
require("Darling", output("git", "-C", darling, "rev-parse", "HEAD"), [pin])
directory = "src/frameworks/UserNotifications"
root = darling / directory / "src"
subprocess.run(
    ["git", "-C", darling, "diff", "--exit-code", pin, "--", directory], check=True
)
headers = darling / "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
work.mkdir()
# Remove the optimistic initializer only. NSObject initialization leaves the
# status at NotDetermined and the alert channels at NotSupported.
settings = work / "UNNotificationSettings.m"
source = (root / settings.name).read_text()
begin = source.index("- (instancetype)init\n")
end = source.index("- (id)copyWithZone:", begin)
require("original status", "UNAuthorizationStatusAuthorized" in source[begin:end], True)
settings.write_text(source[:begin] + source[end:])
files = [
    root / ("UNNotification" + s + ".m")
    for s in (
        "",
        "ActionIcon",
        "Attachment",
        "Trigger",
        "Action",
        "Category",
        "Content",
        "Request",
        "Sound",
        "Response",
    )
]
files += [
    root / "UNMutableNotificationContent.m",
    settings,
    HERE / "Center.m",
    HERE / "Client.m",
]
for f in files:
    subprocess.run(
        [
            cache / "tc/usr/bin/clang",
            "-target",
            "arm64-apple-macos14",
            "-isysroot",
            headers,
            "-F",
            headers / "System/Library/Frameworks/CoreServices.framework/Frameworks",
            "-O2",
            "-fblocks",
            "-DDARLING",
            "-c",
            f,
            "-o",
            work / (f.stem + ".o"),
        ],
        check=True,
        env=dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs")),
    )
ld = [
    "ld64.lld",
    "-arch",
    "arm64",
    "-platform_version",
    "macos",
    "14",
    "14",
    "-syslibroot",
    sdk,
    "-Z",
    "-ignore_auto_link",
    "-no_uuid",
    "-fixup_chains",
    "-adhoc_codesign",
    "-undefined",
    "error",
    "--error-limit=0",
]
ids = [FD, CF, OBJC, SYSTEM]
libs = [sdk / i[1:] for i in ids]
listing = work / "exports"
listing.write_text("".join(n + "\n" for n in sorted(api)))
provider = work / "UserNotifications"
client = work / "client"
subprocess.run(
    [
        *ld,
        "-dylib",
        "-install_name",
        name,
        "-compatibility_version",
        "1",
        "-current_version",
        "1",
        "-exported_symbols_list",
        listing,
        work / "Center.o",
        *sorted(work.glob("UN*.o")),
        *libs,
        "-o",
        provider,
    ],
    check=True,
)
require("exports", exports(provider), api)
require("identity", probe.macho.read(provider.read_bytes())["id"], name)
cmd = [*ld, "-pagezero_size", "0x4000", work / "Client.o"]
negative = subprocess.run(
    [*cmd, *libs, "-o", work / "without"], check=False, text=True, capture_output=True
)
require("omission fails", negative.returncode != 0, True)
require(
    "omitted symbols",
    {s.split()[-1] for s in negative.stderr.splitlines() if "undefined symbol:" in s},
    api,
)
subprocess.run([*cmd, provider, *libs, "-o", client], check=True)
for path, deps in [(provider, ids), (client, [name, *ids])]:
    raw = path.read_bytes()
    image = probe.macho.read(raw)
    require("signature", image["signature"]["kind"], "linker-signed")
    require(
        "loads",
        [(d["name"], d["kind"]) for d in image["dylibs"]],
        [(n, "load") for n in deps],
    )
    imports = probe.chained(raw)
    require(
        "strong imports", all(0 < o <= len(deps) and not w for n, o, w in imports), True
    )
    print(path.name, digest(path), len(imports), "imports")
require("consumer", {n for n, o, w in imports if o == 1}, api)
selectors = set(probe.macho.read(data)["selectors"]) & set(image["selectors"])
methods = "\n".join(output("llvm-nm", provider))
checks = {
    "UNUserNotificationCenter": "currentNotificationCenter delegate setDelegate: requestAuthorizationWithOptions:completionHandler: getNotificationSettingsWithCompletionHandler: setNotificationCategories: addNotificationRequest:withCompletionHandler: removeDeliveredNotificationsWithIdentifiers:",
    "UNNotificationSettings": "authorizationStatus",
    "UNNotificationAction": "actionWithIdentifier:title:options:",
    "UNNotificationCategory": "categoryWithIdentifier:actions:intentIdentifiers:options:",
    "UNMutableNotificationContent": "setTitle: setSubtitle: setBody: setCategoryIdentifier: setUserInfo: setSound:",
    "UNNotificationRequest": "requestWithIdentifier:content:trigger: identifier content",
    "UNNotificationSound": "defaultSound",
}
for cls, names in checks.items():
    for selector in names.split():
        require(
            selector, selector in selectors and f"[{cls} {selector}]" in methods, True
        )
print(
    "PASS 8 imports, exact omission and",
    sum(len(s.split()) for s in checks.values()),
    "selectors",
)
