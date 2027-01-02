#!/usr/bin/env python3
"""Independent UCA oracle and grader for L05-5-1 (original, Apache-2.0).

This is a straight reading of UTS #10 (UCA 16.0.0) over the pinned CLDR 46
root table, written separately from collate_gen.py: full canonical
decomposition (NFD) with canonical reordering, longest-match and discontiguous
contractions (S2.1-S2.3), implicit weights (10.1.3) including unassigned code
points (FBC0), three levels, non-ignorable. It is the reference; the engine's
known departures from it (no normalization, Darwin chain lookup, one weight for
all unassigned) are reported by class, never hidden.

  uca_oracle.py vectors CLDR UCD VECTORS.json RUNNER...
      Grade the hand vectors: every adjacent pair in each ordered list must
      compare as written under the oracle (en_US.UTF-8) or byte order (C), and
      RUNNER (a command speaking src/proto.h on stdin) must give the same sign
      for strcoll and wcscoll, and strxfrm outputs must compare (strcmp) with
      the same sign as strcoll. --expect-fail NAME,... inverts: those named
      vectors must fail (negative control) and all others must pass.
  uca_oracle.py conformance CLDR UCD [--dump FILE] RUNNER...
      Run CollationTest_CLDR_NON_IGNORABLE_SHORT.txt: the oracle must order
      the file exactly; the runner's strcoll on adjacent pairs is graded against
      the oracle and violations are counted per class. Pass requires zero
      violations outside the documented classes.
"""
import json, os, subprocess, sys

HANGUL_S, HANGUL_L, HANGUL_V, HANGUL_T = 0xAC00, 0x1100, 0x1161, 0x11A7
HANGUL_N, HANGUL_TC, HANGUL_COUNT = 588, 28, 11172


class UCA:
    def __init__(self, cldr, ucd):
        self.table = {}
        for line in open(os.path.join(cldr, "allkeys_CLDR.txt"), encoding="utf-8"):
            line = line.split("#", 1)[0].strip()
            if not line or line.startswith("@"):
                continue
            lhs, rhs = line.split(";", 1)
            key = tuple(int(x, 16) for x in lhs.split())
            ces = []
            for part in rhs.strip().strip("[]").split("]["):
                w = part[1:].split(".")
                ces.append((int(w[0], 16), int(w[1], 16), int(w[2], 16)))
            self.table[key] = ces
        self.maxlen = max(len(k) for k in self.table)
        self.ccc, self.decomp, self.assigned = {}, {}, set()
        ranges = []
        first = None
        for line in open(os.path.join(ucd, "UnicodeData.txt"), encoding="utf-8"):
            f = line.split(";")
            cp, name = int(f[0], 16), f[1]
            if name.endswith(", First>"):
                first = (cp, name[1:-8])
                continue
            if name.endswith(", Last>"):
                ranges.append((first[0], cp, first[1]))
                self.assigned.update(range(first[0], cp + 1))
                continue
            self.assigned.add(cp)
            if int(f[3]):
                self.ccc[cp] = int(f[3])
            if f[5] and not f[5].startswith("<"):
                self.decomp[cp] = [int(x, 16) for x in f[5].split()]
            if name.startswith(("TANGUT COMPONENT", "NUSHU CHARACTER",
                                "KHITAN SMALL SCRIPT CHARACTER")):
                ranges.append((cp, cp, name))
        self.unified = set()
        for line in open(os.path.join(ucd, "PropList.txt"), encoding="utf-8"):
            line = line.split("#", 1)[0]
            if "Unified_Ideograph" in line:
                r = line.split(";")[0].strip().split("..")
                self.unified.update(range(int(r[0], 16), int(r[-1], 16) + 1))
        # Siniform scripts with their own implicit base (UCA 16.0 table 16),
        # found by character name in UnicodeData rather than by block.
        self.siniform = {}
        for lo, hi, name in ranges:
            n = name.upper()
            for tag, lead, base in (("TANGUT", 0xFB00, 0x17000), ("NUSHU", 0xFB01, 0x1B170),
                                    ("KHITAN", 0xFB02, 0x18B00)):
                if n.startswith(tag):
                    for c in range(lo, hi + 1):
                        self.siniform[c] = (lead, base)

    def shadowed_in(self, s):
        """True if s holds a contraction that is a proper prefix of a longer one:
        Darwin's chain binary search may pick either (not longest match)."""
        if not hasattr(self, "_shadowed"):
            keys = [k for k in self.table if len(k) > 1]
            self._shadowed = {k[:n] for k in keys for n in range(2, len(k))} & set(keys)
        return any(tuple(s[i:i + n]) in self._shadowed
                   for i in range(len(s)) for n in range(2, self.maxlen))

    # --- NFD
    def _dec(self, cp, out):
        if HANGUL_S <= cp < HANGUL_S + HANGUL_COUNT:
            s = cp - HANGUL_S
            out += [HANGUL_L + s // HANGUL_N, HANGUL_V + (s % HANGUL_N) // HANGUL_TC]
            if s % HANGUL_TC:
                out.append(HANGUL_T + s % HANGUL_TC)
        elif cp in self.decomp:
            for c in self.decomp[cp]:
                self._dec(c, out)
        else:
            out.append(cp)

    def nfd(self, cps):
        out = []
        for c in cps:
            self._dec(c, out)
        i = 1  # canonical ordering: stable bubble of non-starters
        while i < len(out):
            a, b = self.ccc.get(out[i - 1], 0), self.ccc.get(out[i], 0)
            if b and a > b:
                out[i - 1], out[i] = out[i], out[i - 1]
                i = max(1, i - 1)
            else:
                i += 1
        return out

    # --- implicit weights (10.1.3)
    def implicit(self, cp):
        if cp in self.siniform:
            lead, base = self.siniform[cp]
            return [(lead, 0x20, 2), ((cp - base) | 0x8000, 0, 0)]
        if cp in self.unified and (0x4E00 <= cp <= 0x9FFF or 0xF900 <= cp <= 0xFAFF):
            lead = 0xFB40 + (cp >> 15)
        elif cp in self.unified:
            lead = 0xFB80 + (cp >> 15)
        else:
            lead = 0xFBC0 + (cp >> 15)
        return [(lead, 0x20, 2), ((cp & 0x7FFF) | 0x8000, 0, 0)]

    # --- S2: collation element array
    def ces(self, s, normalize=True, discontiguous=True, one_unassigned=False):
        cps = self.nfd(s) if normalize else list(s)
        out, i = [], 0
        while i < len(cps):
            j = min(len(cps), i + self.maxlen)  # S2.1 longest initial match
            while j > i + 1 and tuple(cps[i:j]) not in self.table:
                j -= 1
            key = tuple(cps[i:j])
            if key in self.table:
                # S2.1.1-S2.1.3 discontiguous: unblocked non-starters after the match
                k, last_ccc = j, 0
                while discontiguous and k < len(cps):
                    c = self.ccc.get(cps[k], 0)
                    if c == 0:
                        break
                    if c > last_ccc and key + (cps[k],) in self.table:
                        key = key + (cps[k],)
                        del cps[k]
                        continue
                    last_ccc = c
                    k += 1
                out += self.table[key]
            elif one_unassigned and cps[i] not in self.siniform and cps[i] not in self.unified:
                out.append((0x10000, 0x20, 2))  # above every table primary, as collate_gen does
            else:
                out += self.implicit(cps[i])
            i = j
        return out

    def key(self, s, normalize=True, discontiguous=True, one_unassigned=False):
        ce = self.ces(s, normalize, discontiguous, one_unassigned)
        return tuple(tuple(w[lv] for w in ce if w[lv]) for lv in range(3))

    def cmp(self, a, b, normalize=True, discontiguous=True, one_unassigned=False):
        ka = self.key(a, normalize, discontiguous, one_unassigned)
        kb = self.key(b, normalize, discontiguous, one_unassigned)
        return (ka > kb) - (ka < kb)


def classify(u, a, b):
    """Name the documented class an engine/oracle disagreement falls in."""
    if any(c not in u.assigned or 0xE000 <= c <= 0xF8FF or c >= 0xF0000 for c in a + b):
        return "unassigned-or-private"
    if u.nfd(a) != a or u.nfd(b) != b:
        return "not-nfd"
    if u.cmp(a, b) != u.cmp(a, b, normalize=False):
        return "not-nfd"
    if u.cmp(a, b) != u.cmp(a, b, discontiguous=False):
        return "discontiguous-contraction"
    for s in (a, b):  # a contraction the engine would need to find discontiguously/overlapping
        for i in range(len(s)):
            for j in range(i + 2, len(s) + 1):
                if tuple(s[i:j]) in u.table and any(u.ccc.get(c, 0) for c in s[i:j]):
                    return "contraction-with-nonstarter"
    return "other"


class Runner:
    def __init__(self, argv):
        self.p = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def ask(self, lines):
        out, err = self.p.communicate("".join(l + "\n" for l in lines))
        return [l for l in out.splitlines() if l.split()[:1] in (['c'], ['x'], ['?'])]


def hx(s):
    b = "".join(chr(c) for c in s).encode("utf-8", "surrogatepass")
    return b.hex() or "-"


def sgn(v):
    return (v > 0) - (v < 0)


def grade_vectors(cldr, ucd, path, runner, expect_fail):
    doc = json.load(open(path))
    loc = doc["locale"] if "locale" in doc else None
    u = UCA(cldr, ucd) if doc["order"] == "uca" else None
    pairs, reqs = [], []
    for v in doc["vectors"]:
        seq = v["list"]
        for i in range(1, len(seq)):
            rel = seq[i][0] if isinstance(seq[i], list) else "<"
            a = seq[i - 1][1] if isinstance(seq[i - 1], list) else seq[i - 1]
            b = seq[i][1] if isinstance(seq[i], list) else seq[i]
            pairs.append((v["name"], a, b, {"<": -1, "=": 0}[rel]))
    for _, a, b, _ in pairs:
        ea, eb = a.encode().hex() or "-", b.encode().hex() or "-"
        reqs += [f"c {ea} {eb}", f"x {ea}", f"x {eb}"]
    ans = Runner(runner).ask(reqs)
    if len(ans) != len(reqs):
        print(f"FAIL runner answered {len(ans)} of {len(reqs)}")
        return 1
    bad = {}
    diverge = []
    for n, (name, a, b, want) in enumerate(pairs):
        c, xa, xb = ans[3 * n].split(), ans[3 * n + 1].split(), ans[3 * n + 2].split()
        if u:
            ref = u.cmp([ord(x) for x in a], [ord(x) for x in b])
        else:
            ref = sgn((a.encode() > b.encode()) - (a.encode() < b.encode()))
        ka, kb = bytes.fromhex(xa[1]) if xa[1] != "-" else b"", bytes.fromhex(xb[1]) if xb[1] != "-" else b""
        xs = (ka > kb) - (ka < kb)
        why = []
        if ref != want:
            why.append(f"oracle {ref} != vector {want}")
        if int(c[1]) != want:
            why.append(f"strcoll {c[1]}")
        if c[2] != str(want):
            why.append(f"wcscoll {c[2]}")
        if xs != int(c[1]):
            why.append(f"strxfrm {xs} != strcoll {c[1]}")
        if int(xa[2]) != len(ka) or int(xb[2]) != len(kb):
            why.append("strxfrm return != length")
        if why:
            bad.setdefault(name, []).append(f"{a!r} {b!r}: " + ", ".join(why))
    names = [v["name"] for v in doc["vectors"]]
    rc = 0
    for name in names:
        failed = name in bad
        inverted = name in expect_fail
        status = ("pass" if not failed else "fail") if not inverted else \
                 ("pass (failed as expected)" if failed else "fail (expected to fail)")
        print(f"VECTOR {doc['name']}/{name} {status}")
        for line in bad.get(name, [])[:3]:
            print(f"  {line}")
        if status.startswith("fail"):
            rc = 1
    total = len(pairs)
    print(f"{'PASS' if rc == 0 else 'FAIL'} {doc['name']}: {len(names)} vectors, {total} pairs, "
          f"{sum(len(x) for x in bad.values())} failing pairs")
    return rc


def conformance(cldr, ucd, runner, dump=None, limit_other=0):
    u = UCA(cldr, ucd)
    rows = []
    for line in open(os.path.join(cldr, "CollationTest_CLDR_NON_IGNORABLE_SHORT.txt"), encoding="utf-8"):
        line = line.split("#", 1)[0].strip()
        if line:
            rows.append([int(x, 16) for x in line.split()])
    # 1. the oracle must order the pinned test file
    ooo = [i for i in range(1, len(rows)) if u.cmp(rows[i - 1], rows[i]) > 0]
    print(f"ORACLE rows={len(rows)} out-of-order={len(ooo)}")
    for i in ooo[:5]:
        print(f"  {hx(rows[i-1])} > {hx(rows[i])}")
    # 2. the engine on adjacent pairs with valid UTF-8 (no lone surrogates)
    ok = [i for i in range(1, len(rows))
          if not any(0xD800 <= c <= 0xDFFF or c == 0 for c in rows[i - 1] + rows[i])]
    reqs = []
    for i in ok:
        reqs += [f"c {hx(rows[i-1])} {hx(rows[i])}", f"x {hx(rows[i-1])}", f"x {hx(rows[i])}"]
    out = Runner(runner).ask(reqs)
    if len(out) != len(reqs):
        print(f"FAIL runner answered {len(out)} of {len(reqs)}")
        return 1
    if dump:
        open(dump, "w").write("\n".join(out) + "\n")
    ans = out[0::3]
    # 3. strxfrm keys (strcmp) and wcscoll must order every pair like strcoll
    xbad = []
    for n, i in enumerate(ok):
        c, xa, xb = ans[n].split(), out[3 * n + 1].split(), out[3 * n + 2].split()
        ka = bytes.fromhex(xa[1]) if xa[1] != "-" else b""
        kb = bytes.fromhex(xb[1]) if xb[1] != "-" else b""
        if (ka > kb) - (ka < kb) != int(c[1]) or c[2] != c[1]:
            xbad.append(f"{hx(rows[i-1])} {hx(rows[i])}: strcoll {c[1]} wcscoll {c[2]} "
                        f"strxfrm {(ka > kb) - (ka < kb)}")
    print(f"XFRM pairs={len(ok)} strxfrm-or-wcscoll-disagree-with-strcoll={len(xbad)}")
    for line in xbad[:5]:
        print(f"  {line}")
    classes, samples = {}, {}
    agree = 0
    for i, a in zip(ok, ans):
        got = int(a.split()[1])
        want = u.cmp(rows[i - 1], rows[i])
        if got == want:
            agree += 1
            continue
        k = classify(u, rows[i - 1], rows[i])
        if got != u.cmp(rows[i - 1], rows[i], False, False, True):
            # not explained by normalization, discontiguity or unassigned alone
            k = "overlapping-contraction" if u.shadowed_in(rows[i - 1]) or \
                u.shadowed_in(rows[i]) else "other"
        classes[k] = classes.get(k, 0) + 1
        samples.setdefault(k, []).append(f"{hx(rows[i-1])} {hx(rows[i])} engine {got} oracle {want}")
        if k == "other":
            print(f"  OTHER {' '.join('%04X' % c for c in rows[i-1])} | {' '.join('%04X' % c for c in rows[i])} engine {got} oracle {want}")
    print(f"ENGINE pairs={len(ok)} skipped-surrogate-or-nul={len(rows) - 1 - len(ok)} agree={agree}")
    for k in sorted(classes):
        print(f"  class {k}: {classes[k]}  e.g. {samples[k][0]}")
    rc = 0 if not ooo and not xbad and classes.get("other", 0) <= limit_other else 1
    print(f"{'PASS' if rc == 0 else 'FAIL'} conformance: other={classes.get('other', 0)}")
    return rc


def main(argv):
    if len(argv) < 4:
        print(__doc__)
        return 2
    mode = argv[0]
    if mode == "vectors":
        ef = []
        if "--expect-fail" in argv:
            k = argv.index("--expect-fail")
            ef = argv[k + 1].split(",")
            del argv[k:k + 2]
        return grade_vectors(argv[1], argv[2], argv[3], argv[4:], ef)
    if mode == "conformance":
        dump = None
        if "--dump" in argv:
            k = argv.index("--dump")
            dump = argv[k + 1]
            del argv[k:k + 2]
        return conformance(argv[1], argv[2], argv[3:], dump)
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
