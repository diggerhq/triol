#!/usr/bin/env python3
"""R01 artifact inspection (original, Apache-2.0): build/libobjc.A.dylib is a
thin arm64 (not arm64e) MH_DYLIB named /usr/lib/libobjc.A.dylib; it exports
every entry point in vectors/required-exports.txt and none of the port's
internal definitions; its imports, routed to owners, equal vectors/imports.json."""
import json, os, struct, sys
HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
from macho import MachO

# Port definitions that must stay hidden inside libobjc.
PORT_INTERNAL = ["__dyld_lookup_section_info", "__dyld_objc_register_callbacks", "_getsectiondata",
                 "_getsegmentdata", "_dyld_program_sdk_at_least", "_os_unfair_recursive_lock_unlock",
                 "_os_unfair_lock_lock_with_options", "_sandbox_check", "_CRSetCrashLogMessage",
                 "_tirol_objc_unsupported", "_dispatch_queue_get_label"]

def main():
    build = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "build")
    dylib = os.path.join(build, "libobjc.A.dylib")
    m = MachO(dylib)
    fails = []
    cpusub = struct.unpack_from("<I", m.data, 8)[0] & 0xffffff
    if m.filetype != 6: fails.append(f"filetype {m.filetype} != MH_DYLIB")
    if cpusub != 0: fails.append(f"cpusubtype {cpusub} (arm64e is 2; Tirol profile is arm64)")
    if b"/usr/lib/libobjc.A.dylib\0" not in bytes(m.data[:32 + struct.unpack_from('<I', m.data, 20)[0]]):
        fails.append("install name is not /usr/lib/libobjc.A.dylib")
    exports = set(open(os.path.join(build, "exports.txt")).read().split())
    req = [l.strip() for l in open(os.path.join(HERE, "vectors", "required-exports.txt"))
           if l.strip() and not l.startswith("#")]
    fails += [f"missing export {s}" for s in req if s not in exports]
    fails += [f"port symbol exported {s}" for s in PORT_INTERNAL if s in exports]
    got = json.load(open(os.path.join(build, "imports.json")))
    want = json.load(open(os.path.join(HERE, "vectors", "imports.json")))
    if got["by_owner"] != want["by_owner"]:
        for o in sorted(set(got["by_owner"]) | set(want["by_owner"])):
            g, w = set(got["by_owner"].get(o, [])), set(want["by_owner"].get(o, []))
            for s in sorted(g - w): fails.append(f"new import {s} ({o})")
            for s in sorted(w - g): fails.append(f"import gone {s} ({o})")
    for f in fails: print("FAIL", f)
    print(f"inspect: {len(req)} required exports, {got['exports']} exports, {got['imports']} imports"
          f" in {len(got['by_owner'])} owners: {'FAIL' if fails else 'PASS'}")
    return 1 if fails else 0

if __name__ == "__main__":
    sys.exit(main())
