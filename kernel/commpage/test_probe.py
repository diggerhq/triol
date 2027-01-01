#!/usr/bin/env python3
"""probe.py must pass a real guest transcript and fail each single mutation of it."""
import os, re, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
PROBE = os.path.join(HERE, "probe.py")
BASE = open(os.path.join(HERE, "vectors", "transcript-max.txt")).read()
A53 = open(os.path.join(HERE, "vectors", "transcript-a53.txt")).read()


def run(text):
    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as f:
        f.write(text)
    try:
        r = subprocess.run([sys.executable, PROBE, f.name], capture_output=True, text=True)
    finally:
        os.unlink(f.name)
    fails = [l.split()[2] for l in r.stdout.splitlines() if l.startswith("GRADE fail")]
    return r.returncode, fails


def dump_byte(text, page, off, value):
    """Set one byte of a `K10Q DUMP` line."""
    row = off & ~31
    pat = re.compile(rf"^(K10Q DUMP {page} {row:03x} )([0-9a-f]{{64}})$", re.M)
    m = pat.search(text)
    assert m, (page, off)
    hexs = m.group(2)
    i = (off - row) * 2
    return text[:m.start(2)] + hexs[:i] + f"{value:02x}" + hexs[i + 2:] + text[m.end(2):]


def byte(text, page, off):
    row = off & ~31
    m = re.search(rf"^K10Q DUMP {page} {row:03x} ([0-9a-f]{{64}})$", text, re.M)
    return int(m.group(1)[(off - row) * 2:(off - row) * 2 + 2], 16)


def sub(a, b):
    def f(t):
        assert a in t, a
        return t.replace(a, b, 1)
    return f


def move_active(t):
    # The negative control: active CPUs written one byte late (0x35 instead of 0x34).
    n = byte(t, "RW", 0x34)
    return dump_byte(dump_byte(t, "RW", 0x34, 0), "RW", 0x35, n)


MUTATIONS = {
    "active_cpus_one_byte_late": (move_active, "rw_active_cpus"),
    "stray_byte": (lambda t: dump_byte(t, "RW", 0x2A, 1), "rw_no_stray_bytes"),
    "stray_byte_ro": (lambda t: dump_byte(t, "RO", 0x80, 7), "ro_no_stray_bytes"),
    "caps_bit_flip": (lambda t: dump_byte(t, "RW", 0x13, byte(t, "RW", 0x13) ^ 0x02), "rw_caps64"),
    "caps32_not_low_half": (lambda t: dump_byte(t, "RW", 0x20, byte(t, "RW", 0x20) ^ 0x10), "rw_caps32"),
    "signature": (lambda t: dump_byte(t, "RW", 0x3, ord("N")), "rw_signature"),
    "version": (lambda t: dump_byte(t, "RW", 0x1E, 2), "rw_version"),
    "ro_page_shift": (lambda t: dump_byte(t, "RO", 0x25, 12), "ro_user_shift64"),
    "user_timebase_none": (lambda t: dump_byte(t, "RW", 0x90, 0), "rw_user_timebase"),
    "boottime": (lambda t: dump_byte(t, "RW", 0xA0, byte(t, "RW", 0xA0) ^ 1), "rw_boottime_usec"),
    "map_writable": (sub("prot=u-r frame=own", "prot=u-rw frame=own"), "map_rw"),
    "map_other_frame": (sub("K10Q MAP RO va=0xfffff4000 prot=u-r frame=own", "K10Q MAP RO va=0xfffff4000 prot=u-r frame=other"), "map_ro"),
    "map_neighbor": (sub("K10Q MAP NEXT unmapped", "K10Q MAP NEXT mapped"), "map_neighbor_unmapped"),
    "abs_backwards": (sub("reads=1000000 backwards=0", "reads=1000000 backwards=1"), "abs_monotonic_1e6"),
    "abs_short_run": (sub("reads=1000000 backwards=0", "reads=999999 backwards=0"), "abs_monotonic_1e6"),
    "abs_negative_missed": (sub("ABS_NEG reads=100 backwards=1", "ABS_NEG reads=100 backwards=0"), "abs_negative_detected"),
    "timebase": (sub("K10Q TIMEBASE 16 1", "K10Q TIMEBASE 1 1"), "timebase_info"),
    "entropy_257_accepted": (sub("ENTROPY 257 errno=22", "ENTROPY 257 ok len=257"), "getentropy_257_einval"),
    "entropy_short": (sub("ENTROPY 32 ok len=32", "ENTROPY 32 ok len=31"), "getentropy_32"),
    "entropy_stale": (sub("repeat_differs=true", "repeat_differs=false"), "getentropy_fresh"),
    "sysctl_type": (sub("hw.memsize Q", "hw.memsize I"), "sysctl_type"),
    "sysctl_feat_value": (sub("FEAT_LSE I 1", "FEAT_LSE I 0"), "sysctl_feat"),
    "sysctl_legacy_value": (sub("armv8_crc32 I 1", "armv8_crc32 I 0"), "sysctl_legacy"),
    "sysctl_identity_answered": (sub("kern.osversion ERR 2 sysctl_kern_osversion", "kern.osversion A 25A1"), "sysctl_refused"),
    "t0_missing": (sub("T0 UNSUPPORTED k10 mach_absolute_time_trap\n", ""), "t0_unsupported_set"),
    "t0_extra": (sub("K10Q END", "T0 UNSUPPORTED k10 bsd_337\nK10Q END"), "t0_unsupported_set"),
    "no_end": (sub("K10Q END", ""), "transcript_complete"),
    "guest_panic": (sub("K10Q END", "K10Q RUST_PANIC\nK10Q END"), "no_guest_panic"),
}


def main():
    bad = 0
    rc, fails = run(BASE)
    print(f"{'ok' if rc == 0 else 'BAD'} baseline rc={rc} {fails}")
    bad += rc != 0
    for name, (mut, expect) in MUTATIONS.items():
        rc, fails = run(mut(BASE))
        ok = rc == 1 and any(f.startswith(expect) for f in fails)
        print(f"{'ok' if ok else 'BAD'} {name} rc={rc} fails={fails}")
        bad += not ok
    # No 16 KiB granule: refusal is graded as refusal (3), never pass; mapping anyway is a fail.
    rc, _ = run(A53)
    print(f"{'ok' if rc == 3 else 'BAD'} a53_refused rc={rc}")
    bad += rc != 3
    rc, _ = run(A53.replace("K10Q END", "K10Q MAP RW va=0xfffffc000 prot=u-r frame=own\nK10Q END"))
    print(f"{'ok' if rc == 1 else 'BAD'} a53_mapped_anyway rc={rc}")
    bad += rc != 1
    print(f"RESULT {'pass' if bad == 0 else 'fail'} bad={bad}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
