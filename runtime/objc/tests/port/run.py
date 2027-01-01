#!/usr/bin/env python3
"""R01 port tests driver (original, Apache-2.0). Builds the fixture images
and tests/port/test.c (port/src + L02/L06 stubs, aarch64-linux, qemu-aarch64),
runs every scenario and checks the output against this script's own reading
of the same Mach-O files (tools/macho.py) or against exact expected text.

  run.py DYLIB            all positive scenarios and the trap scenarios
  run.py DYLIB --negative additionally: the section check run against a copy
                          of the fixture whose __objc_classlist was renamed
                          must report a mismatch; retain/release run against a
                          copy of libobjc whose isa mask is patched back to the
                          arm64e value must fail
Prints one "PASS|FAIL <scenario>" line each; exit 0 only if all pass."""
import argparse, os, shutil, struct, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(HERE, "tools"))
from macho import MachO

KIND_SECT = ["__swift5_protos", "__swift5_proto", "__swift5_types", "__swift5_replace",
             "__swift5_replac2", "__swift5_acfuncs", "__objc_imageinfo", "__objc_selrefs",
             "__objc_msgrefs", "__objc_classrefs", "__objc_superrefs", "__objc_protorefs",
             "__objc_classlist", "__objc_nlclslist", "__objc_stublist", "__objc_catlist",
             "__objc_catlist2", "__objc_nlcatlist", "__objc_protolist", "__objc_fork_ok",
             "__objc_rawisa"]
# The fixture must exercise these kinds (non-empty there).
FIXTURE_KINDS = ["__objc_imageinfo", "__objc_selrefs", "__objc_classlist", "__objc_nlclslist",
                 "__objc_catlist", "__objc_protolist", "__objc_superrefs"]

CALLBACKS = """registrations 1
mapped 0 /usr/lib/libobjc.A.dylib mh=ok meta=null optimized=0
mapped 1 /tirol/fixture14.dylib mh=ok meta=null optimized=0
mapped 2 /tirol/fixture1012.dylib mh=ok meta=null optimized=0
init /usr/lib/libobjc.A.dylib mh=ok
init /tirol/fixture14.dylib mh=ok
init /tirol/fixture1012.dylib mh=ok
unmapped /tirol/fixture1012.dylib mh=ok
counts 3 3 1
end
"""
LOCK = """depth_after_two_locks 1
owned_by_a 1
owned_by_b 0
trylock_b 0
tryunlock4objc_b 0
word_after_one_unlock 0x0000000000000103
tryunlock4objc_a 1
word_after_release 0x0000000000000000
trylock_b_after 1
lock done
end
"""
LOCK_FOREIGN = LOCK.split("word_after_one_unlock")[0] + "trap objc_rlock_not_owner\n"
CALLBACKS_V3 = "trap objc_dyld_callbacks_version\n"

def run(cmd, **kw):
    return subprocess.run(cmd, check=True, text=True, capture_output=True, **kw)

def build_fixture(clang, ld, out, minos):
    obj = out + ".o"
    run([clang, "-target", f"arm64-apple-macos{minos}", "-x", "objective-c", "-fobjc-runtime=macosx-14.0",
         "-O1", "-c", os.path.join(HERE, "tests", "port", "fixture.m"), "-o", obj])
    run([ld, "-arch", "arm64", "-platform_version", "macos", minos, minos, "-dylib",
         "-install_name", "/tirol/fixture.dylib", "-undefined", "dynamic_lookup", "-o", out, obj])

def expected_sections(paths):
    lines = []
    for i, p in enumerate(paths):
        m = MachO(p)
        base = next(s[1] for s in m.segments if s[3] == 0 and s[4])
        for k, name in enumerate(KIND_SECT):
            segs = ["__TEXT"] if k <= 5 else ["__DATA", "__DATA_CONST", "__DATA_DIRTY"]
            hit = next(((a, sz) for seg in segs for (sg, sc, a, sz) in m.sections
                        if sg == seg and sc == name), None)
            lines.append(f"sect {i} {k} {hit[0] - base if hit else -1} {hit[1] if hit else 0}")
        uuid = "none"
        off = 32
        for _ in range(struct.unpack_from("<I", m.data, 16)[0]):
            cmd, size = struct.unpack_from("<2I", m.data, off)
            if cmd == 0x1b:
                uuid = m.data[off + 8:off + 24].hex()
            off += size
        lines.append(f"uuid {i} {uuid}")
    return "\n".join(lines) + "\nend\n"

def build_version(path):
    m = MachO(path)
    off = 32
    for _ in range(struct.unpack_from("<I", m.data, 16)[0]):
        cmd, size = struct.unpack_from("<2I", m.data, off)
        if cmd == 0x32:
            return struct.unpack_from("<3I", m.data, off + 8)  # platform, minos, sdk
        if cmd == 0x24:  # LC_VERSION_MIN_MACOSX: version, sdk
            return (1,) + struct.unpack_from("<2I", m.data, off + 8)
        off += size
    raise ValueError(path)

def expected_sdk(paths):
    q = [("macOS_10_11", 1, 0x000a0b00), ("macOS_10_13", 1, 0x000a0d00), ("fall_2018", 1, 0x000a0e00),
         ("fall_2020", 1, 0x000b0000), ("iOS_10_0", 2, 0x000a0000), ("macOS_14_0", 1, 0x000e0000),
         ("macOS_15_0", 1, 0x000f0000)]
    lines = []
    for i in (1, 2):
        platform, minos, sdk = build_version(paths[i])
        lines.append(f"platform {i} {platform}")
        for name, plat, ver in q:
            ok = plat == platform
            lines.append(f"sdk {i} {name} {int(ok and sdk >= ver)} {int(ok and minos >= ver)}")
    return "\n".join(lines) + "\nend\n"

def build_test(clang, imgs, out):
    res = run([clang, "-print-resource-dir"]).stdout.strip()
    srcs = [os.path.join(HERE, "tests", "port", "test.c"),
            os.path.join(HERE, "tests", "stubs", "dyld", "dyld_stub.c"),
            os.path.join(HERE, "tests", "stubs", "libpthread", "lock_stub.c")]
    srcs += [os.path.join(HERE, "port", "src", s) for s in ("dyld_glue.c", "lock.c", "platform.c", "trampolines.c")]
    run([clang, "--target=aarch64-linux-gnu", "-fuse-ld=lld", "-ffreestanding", "-nostdlib", "-static",
         "-nostdinc", "-fno-stack-protector", "-fblocks", "-O1", "-Wall", "-Werror",
         "-Wno-unused-function", "-DTIROL_PORT_TEST=1",
         "-isystem", os.path.join(HERE, "port", "include"), "-isystem", os.path.join(res, "include"),
         "-isystem", os.path.join(HERE, "tests", "stubs", "blocks", "include"),
         "-I", os.path.join(HERE, "port", "src")]
        + [f'-DIMG{i}="{p}"' for i, p in enumerate(imgs)] + ["-o", out] + srcs)

RETAIN_RELEASE = "retain self rc 2 class ok\nrelease rc 1\nend\n"
TRAMPOLINE = "segment 0x0000000000004000 0x0000000000008000\ntramp 0 ok\ntramp 1 ok\ntramp 2043 ok\nend\n"
# and x17, x16, #0xffffffff8 (Tirol) / #0x7ffffffffff8 (isa.h's macOS arm64e value)
AND_TIROL, AND_ARM64E = bytes.fromhex("11827d92"), bytes.fromhex("11ae7d92")  # llvm-mc -show-encoding

def text_args(dylib, *names):
    m = MachO(dylib)
    text = next(s for s in m.segments if s[0] == "__TEXT")
    return [hex(m.symbol(n) - text[1]) for n in names] + [hex(text[4])]

def scenario(exe, name, *args):
    r = subprocess.run(["qemu-aarch64", exe, name, *args], text=True, capture_output=True)
    return r.returncode, r.stdout

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dylib")
    ap.add_argument("--negative", action="store_true")
    ap.add_argument("--clang", default=os.environ.get("CLANG", "clang"))
    ap.add_argument("--ld", default=os.environ.get("LD64", "ld64.lld"))
    a = ap.parse_args()
    tmp = tempfile.mkdtemp(prefix="r01-port-")
    ok = True
    def report(name, good, detail=""):
        nonlocal ok
        ok &= good
        print(("PASS " if good else "FAIL ") + name + (("\n" + detail) if detail and not good else ""))
    try:
        f14, f1012 = os.path.join(tmp, "fixture14.dylib"), os.path.join(tmp, "fixture1012.dylib")
        build_fixture(a.clang, a.ld, f14, "14.0")
        build_fixture(a.clang, a.ld, f1012, "10.12")
        imgs = [os.path.abspath(a.dylib), f14, f1012]
        m = MachO(f14)
        missing = [n for n in FIXTURE_KINDS if not any(sc == n and sz for (_, sc, _, sz) in m.sections)]
        report("fixture_covers_kinds", not missing, "missing: " + " ".join(missing))
        exe = os.path.join(tmp, "test")
        build_test(a.clang, imgs, exe)
        rc, outp = scenario(exe, "sections")
        report("sections", rc == 0 and outp == expected_sections(imgs), outp)
        rc, outp = scenario(exe, "sdk")
        report("sdk", rc == 0 and outp == expected_sdk(imgs), outp)
        rc, outp = scenario(exe, "callbacks")
        report("callbacks", rc == 0 and outp == CALLBACKS, outp)
        rc, outp = scenario(exe, "lock")
        report("lock", rc == 0 and outp == LOCK, outp)
        rc, outp = scenario(exe, "callbacks_v3")
        report("negative callbacks_v3 traps", rc == 3 and outp == CALLBACKS_V3, outp)
        rc, outp = scenario(exe, "lock_foreign_unlock")
        report("negative lock_foreign_unlock traps", rc == 3 and outp == LOCK_FOREIGN, outp)
        rr = text_args(imgs[0], "_objc_retain", "_objc_release")
        rc, outp = scenario(exe, "retain_release", *rr)
        report("retain_release", rc == 0 and outp == RETAIN_RELEASE, outp or f"rc {rc}")
        tr = text_args(imgs[0], "__objc_blockTrampolineImpl", "__objc_blockTrampolineStart",
                       "__objc_blockTrampolineLast")
        rc, outp = scenario(exe, "trampoline", *tr)
        report("trampoline", rc == 0 and outp == TRAMPOLINE, outp or f"rc {rc}")
        rc, outp = scenario(exe, "trampoline_whole_text", *tr)
        report("negative trampoline laid out from the whole __TEXT fails",
               not (rc == 0 and "tramp 0 ok" in outp), outp)
        if a.negative:
            lib = open(imgs[0], "rb").read()
            n = lib.count(AND_TIROL)
            mutlib = os.path.join(tmp, "libobjc.mut.dylib")
            open(mutlib, "wb").write(lib.replace(AND_TIROL, AND_ARM64E))
            exe3 = os.path.join(tmp, "test-mutlib")
            build_test(a.clang, [mutlib, f14, f1012], exe3)
            rc, outp = scenario(exe3, "retain_release", *rr)
            report(f"negative arm64e isa mask ({n} sites) breaks retain_release",
                   n > 0 and not (rc == 0 and outp == RETAIN_RELEASE), outp)
            mut = os.path.join(tmp, "fixture14.mut.dylib")
            data = open(f14, "rb").read()
            assert data.count(b"__objc_classlist") == 1
            open(mut, "wb").write(data.replace(b"__objc_classlist", b"__objc_classlisX"))
            exe2 = os.path.join(tmp, "test-mut")
            build_test(a.clang, [imgs[0], mut, f1012], exe2)
            rc, outp = scenario(exe2, "sections")
            caught = outp != expected_sections(imgs)
            report("negative renamed __objc_classlist is caught", caught)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    return 0 if ok else 1

if __name__ == "__main__":
    sys.exit(main())
