#!/usr/bin/env python3
"""R01 artifact inspection (original, Apache-2.0): build/libobjc.A.dylib is a
thin arm64 (not arm64e) MH_DYLIB named /usr/lib/libobjc.A.dylib; it exports
every entry point in vectors/required-exports.txt and none of the port's
internal definitions; its imports, routed to owners, equal vectors/imports.json."""
import json, os, struct, sys
HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
from macho import MachO
from build import nm

# The legacy isa offset and port definitions must stay hidden.
PRIVATE_NAMES = ["_OBJC_IVAR_$_Object.isa",
                 "__dyld_lookup_section_info", "__dyld_objc_register_callbacks", "_getsectiondata",
                 "_getsegmentdata", "_dyld_program_sdk_at_least", "_os_unfair_recursive_lock_unlock",
                 "_os_unfair_lock_lock_with_options", "_sandbox_check", "_CRSetCrashLogMessage",
                 "_tirol_objc_unsupported", "_dispatch_queue_get_label", "_tirol_tramp_dlopen",
                 "_tirol_tramp_dlsym", "_tirol_tramp_image", "_tirol_tramp_segment"]
# Block trampolines are linked in (port/src/block_trampolines.mm): libobjc must
# not look anything up with dlopen/dlsym, the path that reached the separate
# libobjc-trampolines.dylib.
FORBIDDEN_IMPORTS = ["_dlopen", "_dlsym"]
PAGE = 0x4000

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
    exports = set(nm(dylib, "-gU"))
    if exports != set(open(os.path.join(build, "exports.txt")).read().split()):
        fails.append("exports.txt differs from dylib")
    for name in ("_OBJC_CLASS_$_Object", "_OBJC_METACLASS_$_Object"):
        if name in exports:
            addr = m.symbol(name)
            if not any(sec == "__objc_data" and start <= addr < start + size
                       for _, sec, start, size in m.sections):
                fails.append(f"{name} outside __objc_data")
    req = [l.strip() for l in open(os.path.join(HERE, "vectors", "required-exports.txt"))
           if l.strip() and not l.startswith("#")]
    fails += [f"missing export {s}" for s in req if s not in exports]
    fails += [f"private symbol exported {s}" for s in PRIVATE_NAMES if s in exports]
    got = json.load(open(os.path.join(build, "imports.json")))
    imported = {x for v in got["by_owner"].values() for x in v}
    fails += [f"imports {s}: block trampolines must come from libobjc itself" for s in FORBIDDEN_IMPORTS
              if s in imported]
    # The trampoline page layout port/src/trampolines.c relies on.
    text = next(sg for sg in m.segments if sg[0] == "__TEXT")
    impl, last = m.symbol("__objc_blockTrampolineImpl"), m.symbol("__objc_blockTrampolineLast")
    if impl % PAGE or last + 8 != impl + PAGE or impl - PAGE < text[1] or impl + PAGE > text[1] + text[2]:
        fails.append(f"trampoline page Impl {impl:#x} Last {last:#x} not one 16 KiB page inside __TEXT after a page")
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
