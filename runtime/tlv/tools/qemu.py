#!/usr/bin/env python3
"""L01 QEMU gate: build the harness, run it, compare with vectors/v0.txt, then check
that every mutant of the guest runtime fails the same comparison.

Usage: tools/qemu.py JQ_BLOB [--no-mutants]
JQ_BLOB is `ttlv <untouched jq> --blob OUT`. Prints one line per result; exit 0 only if
the transcript matches and every mutant is caught. No QEMU/clang -> exit 2 (unsupported)."""
import difflib, os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GOLDEN = os.path.join(HERE, "vectors", "v0.txt")

# (name, file, old, new): each breaks one property the transcript must notice.
MUTANTS = [
    ("shared_block", "tlv.c", "  u64 *t = tsd();\n  u8 *b = (u8 *)t[key];",
     "  u64 *t = tlv_initial_tsd;\n  u8 *b = (u8 *)t[key];"),
    ("thunk_clobbers_x1", "tlv_thunk.S", "        ldp     x1, x2, [sp, #16]",
     "        mov     x1, #0\n        ldr     x2, [sp, #24]"),
    ("fast_path_ignores_offset", "tlv_thunk.S", "        add     x0, x17, x16\n",
     "        mov     x0, x17\n"),
    ("tail_not_zeroed", "tlv.c", "    for (; i < im->size; i++) b[i] = 0;\n", ""),
    ("init_not_copied", "tlv.c", "    for (; i < im->init_size; i++) b[i] = im->init[i];\n", ""),
    ("half_template_copy", "tlv.c", "    for (; i < im->init_size; i++) b[i] = im->init[i];\n",
     "    for (; i < im->init_size / 2; i++) b[i] = im->init[i];\n"),
    ("stop_without_reason", "tlv_thunk.S", "        mov     x16, #TLV_STOP_UNBOUND\n", ""),
    ("alignment_ignored", "tlv.c", "  u64 b = ((u64)raw + 8 + align - 1) & ~(align - 1);",
     "  u64 b = (u64)raw + 16;"),
    ("teardown_keeps_blocks", "tlv.c", "      block_free((void *)t[key]);\n", "      (void)block_free;\n"),
    ("atexit_fifo", "tlv.c",
     "  e->next = (struct dtor *)t[TLV_KEY_ATEXIT];\n  t[TLV_KEY_ATEXIT] = (u64)e;",
     "  struct dtor *h = (struct dtor *)t[TLV_KEY_ATEXIT];\n"
     "  if (h) { e->next = h->next; h->next = e; } else { e->next = 0; t[TLV_KEY_ATEXIT] = (u64)e; }"),
    ("register_skips_thunk_check", "tlv.c", "(void *)t != (void *)_tlv_bootstrap || ", "(void)t, "),
    ("register_partial_batch", "tlv.c",
     "    if ((void *)t != (void *)_tlv_bootstrap || d[i].key != 0 || d[i].offset >= size)\n      return TLV_EINVAL;",
     "    if ((void *)t != (void *)_tlv_bootstrap || d[i].key != 0 || d[i].offset >= size)\n      return TLV_EINVAL;\n    d[i].key = 0x7e;"),
]


# (name, k01 cargo feature, required failure line): harness-kernel negative controls.
KERNEL_MUTANTS = [
    ("kernel_fp_not_switched", "break-fp-switch", "L01 T worker FPSR.QC isolated across join FAIL"),
]


def build(out, guest, features=""):
    env = dict(os.environ, GUEST=guest, K01_FEATURES=features)
    r = subprocess.run([os.path.join(HERE, "harness", "build.sh"), out], env=env,
                       capture_output=True, text=True)
    if r.returncode:
        sys.stderr.write(r.stderr)
    return r.returncode == 0


def run(elf, blob):
    cmd = ["qemu-system-aarch64", "-M", "virt,gic-version=3", "-cpu", "cortex-a57", "-m", "256M",
           "-nographic", "-monitor", "none", "-nic", "none", "-kernel", elf,
           "-device", f"loader,file={blob},addr=0x48000000,force-raw=on"]
    try:
        r = subprocess.run(cmd, capture_output=True, timeout=180)
    except subprocess.TimeoutExpired:
        return "TIMEOUT\n", "", None
    return (r.stdout.decode(errors="replace").replace("\r", ""),
            r.stderr.decode(errors="replace"), r.returncode)


def main():
    args = sys.argv[1:]
    if not args:
        print(__doc__)
        return 64
    blob, mutants = args[0], "--no-mutants" not in args
    for tool in ("clang", "ld.lld", "qemu-system-aarch64"):
        if not shutil.which(tool):
            print(f"unsupported: {tool} not found")
            return 2
    golden = open(GOLDEN).read()
    fails = 0
    with tempfile.TemporaryDirectory() as tmp:
        if not build(os.path.join(tmp, "base"), os.path.join(HERE, "guest")):
            print("fail: harness build")
            return 1
        got, err, rc = run(os.path.join(tmp, "base", "tlv.elf"), blob)
        if got == golden:
            print(f"pass: qemu transcript matches vectors/v0.txt ({golden.count(chr(10))} lines)")
        else:
            print(f"fail: qemu transcript differs from vectors/v0.txt (qemu exit {rc})")
            if err.strip():
                print("qemu stderr:\n" + err.rstrip())
            sys.stdout.writelines(difflib.unified_diff(golden.splitlines(True), got.splitlines(True),
                                                       "vectors/v0.txt", "qemu"))
            fails += 1
        if mutants:
            for name, feature, expected in KERNEL_MUTANTS:
                out = os.path.join(tmp, "k_" + name)
                if not build(out, os.path.join(HERE, "guest"), feature):
                    print(f"fail: mutant {name} does not build")
                    fails += 1
                    continue
                got, err, rc = run(os.path.join(out, "tlv.elf"), blob)
                if (rc != 0 or not got.startswith("L01 K BOOT\n") or
                        not got.endswith("L01 K END\n") or expected not in got.splitlines()):
                    print(f"fail: mutant {name} NOT caught (qemu exit {rc})")
                    fails += 1
                else:
                    print(f"pass: mutant {name} caught: {expected}")
            for name, f, old, new in MUTANTS:
                g = os.path.join(tmp, "g_" + name)
                shutil.copytree(os.path.join(HERE, "guest"), g)
                p = os.path.join(g, f)
                src = open(p).read()
                if src.count(old) != 1:
                    print(f"fail: mutant {name}: anchor not found exactly once in guest/{f}")
                    fails += 1
                    continue
                open(p, "w").write(src.replace(old, new))
                out = os.path.join(tmp, "b_" + name)
                if not build(out, g):
                    print(f"fail: mutant {name} does not build")
                    fails += 1
                    continue
                got, err, rc = run(os.path.join(out, "tlv.elf"), blob)
                if not got.startswith("L01 K BOOT"):
                    print(f"fail: mutant {name}: harness did not boot (qemu exit {rc}) {err.strip()[:200]}")
                    fails += 1
                elif got == golden:
                    print(f"fail: mutant {name} NOT caught")
                    fails += 1
                else:
                    first = next((l for l in got.splitlines() if l not in golden.splitlines()), "?")
                    print(f"pass: mutant {name} caught: {first}")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
