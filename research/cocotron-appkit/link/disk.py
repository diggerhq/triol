"""Host-only DiskArbitration import check for the AppKit baseline."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shlex
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import BASE, exports
from link.check import AK, UI, appkit_sources, digest, measure, object_name, output, probe
from link.onyx import diagnostic, require, verify


DA = "/System/Library/Frameworks/DiskArbitration.framework/Versions/A/DiskArbitration"
API = set("""_DADiskCopyDescription _DADiskCopyWholeDisk _DADiskCreateFromVolumePath
_DADiskEject _DADiskGetBSDName _DADiskUnmount _DARegisterDiskAppearedCallback
_DARegisterDiskDescriptionChangedCallback _DARegisterDiskDisappearedCallback
_DARegisterDiskUnmountApprovalCallback _DASessionCreate _DASessionScheduleWithRunLoop
_DASessionUnscheduleFromRunLoop _kDADiskDescriptionVolumeNameKey
_kDADiskDescriptionVolumePathKey""".split())


def build(a):
    pins = measure.load("pins.json")
    for name, pin in dict(pins["repos"], darling=pins["darling"], objc4=pins["objc4"]).items():
        require(name, output("git", "-C", a.src/name, "rev-parse", "HEAD"), [pin["rev"]])
    root = a.src/"darling/src/frameworks/DiskArbitration"
    names = ("DAClient.c", "DADisk.c", "DADissenter.c", "DASession.c", "DASessionEvents.c")
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = [f"-ffile-prefix-map={a.src}=/tirol-src", "-DDARLING", "-I" + str(root/"include")]
    flags += measure.header_map(str(a.src), str(a.work), profile)
    (a.work/"objc4-include").mkdir()
    (a.work/"objc4-include/objc").symlink_to(a.src/"objc4/runtime")

    def compile_one(name):
        obj = a.work/(name + ".o")
        cmd = measure.command(str(a.src), str(a.work), profile, None,
                              "clang", str(root/name), str(obj), flags)
        subprocess.run(cmd, check=True)
        return obj

    with ThreadPoolExecutor(a.jobs) as pool:
        return list(pool.map(compile_one, names))


def run(a):
    baseline = a.base/"AppKit"
    require("AppKit baseline", digest(baseline), BASE)
    a.work.mkdir()
    units = build(a)
    (a.work/"DiskArbitration.inputs").write_text(shlex.join(map(str, units)) + "\n")
    info, public, imports = diagnostic(a.work, DA, units, [], ("1", "1"))
    demand = set((a.work/"DiskArbitration.flat").read_text().splitlines())
    require("DiskArbitration exports", digest(a.work/"DiskArbitration.exports"),
            "2e0f8e8d63ccfe77416ddf549dfc85e7bae1907a8ca4534a78906a9514a38948")
    require("XPC transport and run loop", {"_xpc_connection_create_mach_service",
            "_xpc_connection_set_event_handler", "_CFRunLoopRemoveSource"} <= demand, True)
    require("DiskArbitration imports", digest(a.work/"DiskArbitration.flat"),
            "95434dd3568a11bfc197736a812408eba06ad31d8875589e3bcfeb753dd74bb4")
    verify(info, imports, demand, [])
    image = a.work/"DiskArbitration"
    objects = [a.base/("constructor.o" if n == "AppKit/NSApplication.m" else object_name(n))
               for n in appkit_sources()]
    require("AppKit objects", len(objects), 414)
    ui = a.base/"UIFoundation"
    info, direct, binds = diagnostic(a.work, AK, objects, ["-reexport_library", ui, image],
                                     ("45", "1499.11"))
    require("AppKit exports", direct, exports(baseline))
    requests = {n for n, _, _ in probe.chained(baseline.read_bytes())}
    require("DiskArbitration imports", requests & public, API)
    verify(info, binds, requests, [(UI, exports(ui), 40), (DA, public, 15)],
           weak_flat={"__LSOpenFileOnHost"}, reexports={UI})
    print("Host only. AppKit binds 15 DiskArbitration imports.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("src", "base", "work"):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument("--jobs", type=int, default=4)
    run(parser.parse_args())
