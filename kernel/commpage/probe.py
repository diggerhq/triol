#!/usr/bin/env python3
"""Independent layout probe for K10: grade a guest transcript against vectors/layout.json.

Usage: probe.py TRANSCRIPT [--vectors FILE]

Expectations come only from the `K10Q RAW` / `K10Q MEASURED rtc=` lines (the CPU's own
registers, counter, device tree and RTC) and from the hand-written reference in
vectors/layout.json. Nothing is imported from the Rust crate, so a field written at a wrong
offset there shows up here as a wrong or stray byte.
Prints one `GRADE pass|fail <check> <detail>` line per check; exit 0 only if all pass.
"""
import argparse, json, math, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))


def field(v, lsb):
    return (v >> lsb) & 0xF


class Grader:
    def __init__(self):
        self.fails = 0
        self.refused = False

    def check(self, ok, name, detail=""):
        print(f"GRADE {'pass' if ok else 'fail'} {name} {detail}".rstrip())
        if not ok:
            self.fails += 1
        return ok


def features(ref, regs):
    have = {}
    for name, (reg, lsb, minimum) in ref["id_fields"].items():
        have[name] = field(regs[reg], lsb) >= minimum
    fp, simd = field(regs["pfr0"], 16), field(regs["pfr0"], 20)
    have["fp"] = fp != 0xF
    have["advsimd"] = simd != 0xF
    have["fp16"] = fp == 1 and simd == 1
    return have


def expected_caps(ref, have, ncpu, line):
    b = ref["cap_bits"]
    c = 1 << b["event"]
    direct = ["fp16", "fhm", "lse", "crc32", "sha512", "sha3", "fcma", "flagm", "flagm2",
              "dotprod", "rdm", "specres", "sb", "frintts", "lrcpc", "lrcpc2", "jscvt", "dpb",
              "dpb2", "lse2", "csv2", "csv3", "dit"]
    for f in direct:
        if have[f]:
            c |= 1 << b[f]
    if have["fp"]:
        c |= (1 << b["vfp"]) | (1 << b["fma"])
    if have["advsimd"]:
        c |= (1 << b["advsimd"]) | (1 << b["hpfpcvt"])
    if all(have[f] for f in ("aes", "pmull", "sha1", "sha256")):
        c |= 1 << b["crypto"]
    c |= {32: 1 << b["cache32"], 64: 1 << b["cache64"], 128: 1 << b["cache128"]}.get(line, 0)
    if ncpu == 1:
        c |= 1 << b["up"]
    return c | (min(ncpu, 255) << ref["ncpu_shift"])


def parse(lines):
    t = {"dump": {"RW": {}, "RO": {}}, "map": {}, "sysctl": {}, "entropy": {}, "unsup": [],
         "tags": set(), "other": []}
    for ln in lines:
        w = ln.split()
        if not w:
            continue
        if w[0] == "T0" and len(w) >= 4 and w[1] == "UNSUPPORTED":
            t["unsup"].append(w[3])
            continue
        if w[0] != "K10Q" or len(w) < 2:
            continue
        tag = w[1]
        t["tags"].add(tag)
        kv = dict(x.split("=", 1) for x in w[2:] if "=" in x)
        if tag == "RAW":
            t["raw"] = {k: int(v, 0) for k, v in kv.items()}
        elif tag == "MEASURED" and "rtc" in kv:
            t["rtc"] = int(kv["rtc"])
        elif tag == "DUMP" and len(w) == 5:
            t["dump"][w[2]][int(w[3], 16)] = bytes.fromhex(w[4])
        elif tag == "DUMP" and len(w) == 4:
            t["dump_tail"] = kv.get("tail")
        elif tag == "MAP":
            t["map"][w[2]] = w[3:]
        elif tag == "SYSCTL":
            t["sysctl"][w[2]] = w[3:]
        elif tag == "ENTROPY":
            t["entropy"][w[2]] = w[3:]
        else:
            t.setdefault(tag, []).append(w[2:])
    return t


def page(chunks, length):
    out = bytearray(length)
    seen = bytearray(length)
    for off, b in chunks.items():
        if off + len(b) <= length:
            out[off:off + len(b)] = b
            seen[off:off + len(b)] = b"\x01" * len(b)
    return bytes(out), all(seen)


def le(b, off, size):
    return int.from_bytes(b[off:off + size], "little")


def grade(lines, ref):
    g = Grader()
    t = parse(lines)
    g.check("END" in t["tags"], "transcript_complete")
    g.check("RUST_PANIC" not in t["tags"], "no_guest_panic")
    raw = t.get("raw")
    if not g.check(raw is not None and "rtc" in t, "raw_present"):
        return g
    regs = {k: raw[k] for k in ("isar0", "isar1", "pfr0", "mmfr2")}
    have = features(ref, regs)
    ncpu, mem = raw["ncpu"], raw["memsize"]
    line = 4 << ((raw["ctr"] >> 16) & 0xF)
    shift = 14 if field(raw["mmfr0"], 20) != 0 else None
    if shift is None:
        # No 16 KiB granule: the only right outcome is a refusal before anything is mapped.
        g.refused = t.get("FAIL") == [["build", "Granule16Absent"]] and not t["map"]
        g.check(g.refused, "granule16_absent_refused", str(t.get("FAIL")))
        return g
    caps = expected_caps(ref, have, ncpu, line)
    g.check("FAIL" not in t["tags"], "no_guest_failure", str(t.get("FAIL")))

    # Mapping: both pages user read-only, backed by their own frames, nothing next to them.
    for tag, base in (("RW", ref["rw_base"]), ("RO", ref["ro_base"])):
        m = t["map"].get(tag, [])
        g.check(m == [f"va={base}", "prot=u-r", "frame=own"], f"map_{tag.lower()}", " ".join(m))
    g.check(t["map"].get("NEXT") == ["unmapped"], "map_neighbor_unmapped")

    # RW page: every byte is either a reference field with its expected value, or zero.
    rw, full = page(t["dump"]["RW"], 0x300)
    g.check(full, "rw_dump_complete")
    want = {
        "signature": int.from_bytes(ref["signature"].encode().ljust(16, b"\0"), "little"),
        "caps64": caps,
        "version": ref["version"],
        "caps32": caps & 0xFFFF_FFFF,
        "user_shift32": shift,
        "user_shift64": shift,
        "cache_line": line,
        "clusters": 1,
        "active_cpus": ncpu,
        "physical_cpus": ncpu,
        "logical_cpus": ncpu,
        "kernel_shift": shift,
        "memsize": mem,
        "user_timebase": ref["user_timebase_spec"],
        "boottime_usec": t["rtc"] * 1_000_000,
    }
    covered = bytearray(len(rw))
    for name, (off, size) in ref["rw"].items():
        if off >= len(rw):
            continue
        end = min(off + size, len(rw))
        covered[off:end] = b"\x01" * (end - off)
        exp = want.get(name, 0)
        got = int.from_bytes(rw[off:end], "little")
        g.check(got == exp, f"rw_{name}", f"off={off:#x} got={got:#x} want={exp:#x}")
    g.check(rw[0x20 + ref["ncpus_byte_of_caps32"]] == ncpu, "rw_ncpus_byte", f"got={rw[0x22]}")
    stray = [i for i in range(len(rw)) if not covered[i] and rw[i]]
    g.check(not stray, "rw_no_stray_bytes", " ".join(f"{i:#x}" for i in stray[:8]))
    g.check(t.get("dump_tail") == "zero", "rw_tail_zero")

    ro, full = page(t["dump"]["RO"], 0x100)
    g.check(full, "ro_dump_complete")
    covered = bytearray(len(ro))
    for name, (off, size) in ref["ro"].items():
        covered[off:off + size] = b"\x01" * size
        exp = shift if name.endswith("shift32") or name.endswith("shift64") or name == "kernel_shift" else 0
        got = le(ro, off, size)
        g.check(got == exp, f"ro_{name}", f"off={off:#x} got={got} want={exp}")
    stray = [i for i in range(len(ro)) if not covered[i] and ro[i]]
    g.check(not stray, "ro_no_stray_bytes", " ".join(f"{i:#x}" for i in stray[:8]))

    # Time.
    n = ref["monotonic_reads"]
    g.check(t.get("ABS") == [[f"reads={n}", "backwards=0"]], "abs_monotonic_1e6", str(t.get("ABS")))
    neg = t.get("ABS_NEG", [[]])[0]
    g.check(len(neg) == 2 and neg[1] != "backwards=0", "abs_negative_detected", " ".join(neg))
    cont = t.get("CONT", [])
    g.check(["between=true"] in cont and ["reads=10000", "backwards=0"] in cont, "continuous_time")
    hz = raw["cntfrq"]
    k = math.gcd(10**9, hz) if hz else 1
    g.check(t.get("TIMEBASE") == [[str(10**9 // k), str(hz // k)]], "timebase_info", str(t.get("TIMEBASE")))
    g.check(t.get("ABS_NONE") == [["mach_absolute_time_trap"]], "abs_no_user_timebase_traps")

    # Entropy.
    e, er = t["entropy"], ref["errno"]
    rng = have["rng"]
    g.check(t.get("RNG") == [["present" if rng else "absent"]], "rng_decoded")
    for size in (0, 1, 32, 256):
        got = e.get(str(size), [])
        if rng:
            ok = got[:2] == ["ok", f"len={size}"] and got[2].endswith("=true")
        else:
            ok = got == [f"errno={er['ENOTSUP']}", "entropy_source"]
        g.check(ok, f"getentropy_{size}", " ".join(got))
    g.check(e.get(str(ref["getentropy_max"] + 1)) == [f"errno={er['EINVAL']}"], "getentropy_257_einval")
    if rng:
        g.check(e.get("fault") == [f"errno={er['EFAULT']}"], "getentropy_fault_efault")
        g.check("repeat_differs=true" in e, "getentropy_fresh")

    # Sysctls: Mac type and value.
    s = t["sysctl"]
    for name, typ in ref["sysctl_types"].items():
        got = s.get(name, [])
        g.check(bool(got) and got[0] == typ, f"sysctl_type {name}", " ".join(got))
    vals = {
        "hw.optional.arm64": "1", "hw.cpu64bit_capable": "1", "hw.ncpu": str(ncpu),
        "hw.activecpu": str(ncpu), "hw.logicalcpu_max": str(ncpu), "hw.pagesize": "16384",
        "hw.memsize": str(mem), "hw.tbfrequency": str(hz), "hw.machine": "arm64",
    }
    for name, v in vals.items():
        got = s.get(name, [])
        g.check(got[1:] == [v], f"sysctl_value {name}", " ".join(got))
    g.check(s.get("kern.boottime", [])[1:] == [str(t["rtc"]), "0"], "sysctl_value kern.boottime")
    for leaf, feat in ref["feat_sysctl"].items():
        name = "hw.optional.arm." + leaf
        g.check(s.get(name) == ["I", str(int(have[feat]))], f"sysctl_feat {name}", " ".join(s.get(name, [])))
    for name, feat in ref["legacy_sysctl"].items():
        g.check(s.get(name) == ["I", str(int(have[feat]))], f"sysctl_legacy {name}", " ".join(s.get(name, [])))
    for name in ref["must_refuse"]:
        got = s.get(name, [])
        g.check(got[:2] == ["ERR", str(er["ENOENT"])], f"sysctl_refused {name}", " ".join(got))

    # Every refusal seen in the transcript surfaced as T0 UNSUPPORTED, with a valid tag.
    tags = set(t["unsup"])
    g.check(all(re.fullmatch(r"[0-9a-z_]{1,32}", x) for x in tags), "t0_tags_valid")
    need = {"mach_absolute_time_trap"} | {v[2] for v in s.values() if v[0] == "ERR" and len(v) > 2}
    if not rng:
        need.add("entropy_source")
    g.check(tags == need, "t0_unsupported_set", " ".join(sorted(tags ^ need)))
    return g


def main():
    p = argparse.ArgumentParser()
    p.add_argument("transcript")
    p.add_argument("--vectors", default=os.path.join(HERE, "vectors", "layout.json"))
    a = p.parse_args()
    ref = json.load(open(a.vectors))
    lines = [ln.rstrip("\n") for ln in open(a.transcript) if not ln.startswith("#")]
    g = grade(lines, ref)
    if g.fails:
        print(f"RESULT fail failed={g.fails}")
        sys.exit(1)
    # A CPU without a 16 KiB granule grades as a correct refusal (exit 3), never as a pass.
    print("RESULT refused" if g.refused else "RESULT pass")
    sys.exit(3 if g.refused else 0)


if __name__ == "__main__":
    main()
