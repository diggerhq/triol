#!/usr/bin/env python3
"""Derive the system symbol names the E01/E04 corpus passes to
+[NSImage imageWithSystemSymbolName:accessibilityDescription:].

Original code (stdlib only). Reads the arm64 slice of every Mach-O image in
an extracted app, finds call sites of the selector (a load of its selector
reference, or a call to its __objc_stubs entry) and collects the string
constants materialised in a short window around each site: C strings and
CFStrings (Objective-C @"..."), Swift large literals (address - 32 with the
top bit set) and Swift small strings (two 64-bit immediates built with
movz/movk, count in the top byte 0xE0|n). Only names that look like symbol
names (lower-case dotted words) are kept. No app bytes are written out; only
names and app ids.

Usage:
  names.py scan EXTRACTED_APP_DIR         -> JSON {name: sites} on stdout
  names.py corpus --e01 DIR --cache DIR   -> names.tsv on stdout
  names.py check  --e01 DIR --cache DIR   -> exit 1 with DRIFT if names.tsv differs
  names.py lint                           -> offline: names.tsv is well formed, sorted,
                                             and its statuses match EXCLUDED
"""
import json
import os
import re
import shutil
import struct
import sys
import tempfile

SEL = b"imageWithSystemSymbolName:accessibilityDescription:"
NAME = re.compile(r"^[a-z0-9]+(\.[a-z0-9]+)*$")
BEFORE, AFTER = 24, 6  # instruction window around a call site

# Strings the window picks up that are not symbol names. Reviewed by hand;
# each keeps its reason in names.tsv so the list stays auditable.
EXCLUDED = {
    "3.decrease.circle": "fragment",       # tail of line.horizontal.3.decrease.circle
    "3.decrease.circle.fill": "fragment",
    "alf.inset.filled": "fragment",        # tail of rectangle.*half.inset.filled
    "ble": "fragment",
    "ent": "fragment",
    "eria": "fragment",
    "parent": "other-string",
    "revised": "other-string",
    "symbol": "other-string",
    "tip": "other-string",
    "hideconsole": "other-string",         # app image name, not a system symbol
    "showconsole": "other-string",
    "desktopcicon": "unknown-name",        # passed by the app; no such symbol, nil
}
HEADER = "# v=0 U10-4 symbol names from E04 demand (imageWithSystemSymbolName:accessibilityDescription:)\n" \
         "# status: symbol = must resolve; excluded:<why> = must return nil\n" \
         "name\tapps\tstatus\tapp_ids\n"

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)


def e01_tools(e01):
    sys.path.insert(0, os.path.join(e01, "tools"))
    import macho  # noqa: F401  E01's reader: fat slices, chained pointers
    import acquire
    import inventory
    return macho, acquire, inventory


class Image:
    def __init__(self, data, macho):
        (_ct, _cs, off, size), _ = macho.pick_arm64(data)
        self.d = data[off:off + size]
        self.macho = macho
        magic, _ct, _cs, _ft, ncmds, _sz, _fl, _r = struct.unpack_from("<IiiIIIII", self.d, 0)
        if magic != 0xFEEDFACF:
            raise ValueError("not a 64-bit Mach-O")
        self.sects, self.base, p = {}, None, 32
        for _ in range(ncmds):
            cmd, csz = struct.unpack_from("<II", self.d, p)
            if cmd == 0x19:
                seg = self.d[p + 8:p + 24].rstrip(b"\0")
                vmaddr, _vs, fileoff = struct.unpack_from("<QQQ", self.d, p + 24)
                if seg == b"__TEXT":
                    self.base = vmaddr - fileoff
                nsect = struct.unpack_from("<I", self.d, p + 64)[0]
                q = p + 72
                for _ in range(nsect):
                    sn = self.d[q:q + 16].rstrip(b"\0").decode("latin-1")
                    addr, sz, fo = struct.unpack_from("<QQI", self.d, q + 32)
                    self.sects[sn] = (addr, sz, fo)
                    q += 80
            p += csz
        if self.base is None:
            raise ValueError("no __TEXT")

    def sect(self, name):
        return self.sects.get(name, (0, 0, 0))

    def within(self, name, a):
        addr, sz, _ = self.sect(name)
        return addr <= a < addr + sz

    def off(self, a):
        for addr, sz, fo in self.sects.values():
            if addr <= a < addr + sz and fo:
                return fo + (a - addr)
        return None

    def u64(self, a):
        o = self.off(a)
        return None if o is None or o + 8 > len(self.d) else struct.unpack_from("<Q", self.d, o)[0]

    def ptr(self, a):
        raw = self.u64(a)
        if raw is None:
            return None
        t, bind = self.macho.chained_target(raw, self.base)
        if bind or t is None:
            return None
        return t + self.base if t < self.base else t

    def cstr(self, a, limit=128):
        # The linker tail-merges C strings, so a literal may start inside
        # another ("folder.badge.plus" in "square.grid.3x1.folder.badge.plus").
        o = self.off(a)
        if o is None:
            return None
        e = self.d.find(b"\0", o, o + limit)
        return None if e < 0 else self.d[o:e]


def sx(v, bits):
    return v - (1 << bits) if v & (1 << (bits - 1)) else v


def decode(i, pc, regs):
    """Update regs for the few instruction forms that build constants.
    Returns the bl target for BL, else None."""
    rd, rn = i & 31, (i >> 5) & 31
    if i & 0x9F000000 == 0x90000000:  # adrp
        regs[rd] = (pc & ~0xFFF) + (sx(((i >> 5) & 0x7FFFF) << 2 | (i >> 29) & 3, 21) << 12)
    elif i & 0x9F000000 == 0x10000000:  # adr
        regs[rd] = pc + sx(((i >> 5) & 0x7FFFF) << 2 | (i >> 29) & 3, 21)
    elif i & 0xFF800000 in (0x91000000, 0xD1000000):  # add/sub imm 64
        imm = ((i >> 10) & 0xFFF) << (12 if (i >> 22) & 1 else 0)
        if isinstance(regs.get(rn), int):
            regs[rd] = (regs[rn] + (imm if i & 0x40000000 == 0 else -imm)) & (2**64 - 1)
        else:
            regs.pop(rd, None)
    elif i & 0xFFC00000 == 0xF9400000:  # ldr x, [xn, #imm]
        regs[rd] = ("ld", regs[rn] + ((i >> 10) & 0xFFF) * 8) if isinstance(regs.get(rn), int) else None
    elif i & 0x7F800000 == 0x52800000:  # movz (32/64)
        regs[rd] = ((i >> 5) & 0xFFFF) << (16 * ((i >> 21) & 3))
    elif i & 0x7F800000 == 0x72800000:  # movk (32/64)
        sh = 16 * ((i >> 21) & 3)
        old = regs.get(rd) if isinstance(regs.get(rd), int) else 0
        regs[rd] = (old & ~(0xFFFF << sh)) | (((i >> 5) & 0xFFFF) << sh)
    elif i & 0xFF800000 == 0x92800000:  # movn 64
        regs[rd] = ~(((i >> 5) & 0xFFFF) << (16 * ((i >> 21) & 3))) & (2**64 - 1)
    elif i & 0xFFE0FFE0 == 0xAA0003E0:  # mov xd, xm
        m = (i >> 16) & 31
        regs[rd] = regs.get(m)
    elif i & 0xFC000000 == 0x94000000:  # bl
        return pc + sx(i & 0x3FFFFFF, 26) * 4
    return None


def small_string(w0, w1):
    if not (isinstance(w0, int) and isinstance(w1, int)) or w1 >> 60 != 0xE:
        return None
    n = (w1 >> 56) & 0xF
    raw = struct.pack("<QQ", w0, w1)[:n]
    if n == 0 or struct.pack("<QQ", w0, w1)[n:15].strip(b"\0"):
        return None
    return raw


def strings_in(img, regs):
    out = []
    for r, v in regs.items():
        if not isinstance(v, int):
            continue
        s = None
        if img.within("__cstring", v):
            s = img.cstr(v)
        elif img.within("__cfstring", v):
            p = img.ptr(v + 16)
            s = img.cstr(p) if p else None
        else:
            lit = (v & ((1 << 60) - 1)) + 32
            if v >> 63 and img.within("__cstring", lit):
                s = img.cstr(lit)
            elif r < 30:
                s = small_string(v, regs.get(r + 1))
        if s:
            out.append(s)
    return out


def scan_image(img):
    msel = set()
    for sec in ("__objc_selrefs",):
        addr, sz, _ = img.sect(sec)
        for a in range(addr, addr + sz, 8):
            t = img.ptr(a)
            if t and img.cstr(t, 80) == SEL:
                msel.add(a)
    if not msel:
        return []
    stubs = set()
    addr, sz, fo = img.sect("__objc_stubs")
    for a in range(addr, addr + sz, 4):  # a stub starts with adrp x1 ; ldr x1
        regs = {}
        for k in range(2):
            i = struct.unpack_from("<I", img.d, fo + (a - addr) + 4 * k)[0] if a + 4 * k < addr + sz else 0
            decode(i, a + 4 * k, regs)
        v = regs.get(1)
        if isinstance(v, tuple) and v[1] in msel:
            stubs.add(a)
    taddr, tsz, tfo = img.sect("__text")
    code = img.d[tfo:tfo + tsz]
    n = len(code) // 4
    words = struct.unpack_from(f"<{n}I", code, 0)
    sites = []
    regs = {}
    for k in range(n):
        pc = taddr + 4 * k
        tgt = decode(words[k], pc, regs)
        v = regs.get(words[k] & 31)
        if (tgt is not None and tgt in stubs) or (
                words[k] & 0xFFC00000 == 0xF9400000 and isinstance(v, tuple) and v[1] in msel):
            sites.append(k)
    found = []
    for k in sites:
        regs, names = {}, []
        for j in range(max(0, k - BEFORE), min(n, k + AFTER + 1)):
            if words[j] == 0xD65F03C0 and j < k:  # ret: previous function
                regs = {}
                continue
            decode(words[j], taddr + 4 * j, regs)
            for s in strings_in(img, regs):
                if s not in names:
                    names.append(s)
        found.append([s.decode("latin-1") for s in names])
    return found


def scan_tree(root, macho):
    names = {}
    for dp, _dn, fn in os.walk(root):
        for f in fn:
            path = os.path.join(dp, f)
            if os.path.islink(path) or not os.path.isfile(path):
                continue
            with open(path, "rb") as fh:
                head = fh.read(8)
                if not macho.is_macho(head):
                    continue
                fh.seek(0)
                data = fh.read()
            if SEL not in data:
                continue
            try:
                img = Image(data, macho)
            except Exception:
                continue
            for site in scan_image(img):
                for s in site:
                    if NAME.match(s) and re.search("[a-z]", s) and len(s) >= 2:
                        names[s] = names.get(s, 0) + 1
    return names


def corpus(e01, cache):
    macho, acquire, inventory = e01_tools(e01)
    with open(os.path.join(e01, "corpus.json")) as f:
        apps = json.load(f)["apps"]
    per = {}
    for e in apps:
        arch = acquire.archive_path(cache, e)
        acquire.verify(e, arch)
        tmp = tempfile.mkdtemp(prefix=f"u10-4-{e['id']}-")
        try:
            inventory.extract(arch, tmp)
            for name in scan_tree(tmp, macho):
                per.setdefault(name, set()).add(e["id"])
        finally:
            shutil.rmtree(tmp, ignore_errors=True)
    return per


def render_tsv(per):
    rows = sorted(per.items(), key=lambda kv: (-len(kv[1]), kv[0]))
    out = [HEADER]
    for name, apps in rows:
        st = "excluded:" + EXCLUDED[name] if name in EXCLUDED else "symbol"
        out.append(f"{name}\t{len(apps)}\t{st}\t{','.join(sorted(apps))}\n")
    return "".join(out)


def opt(argv, flag, default):
    return argv[argv.index(flag) + 1] if flag in argv else default


def main(argv):
    e01 = os.path.realpath(os.path.join(ROOT, "..", "..", "..", "research", "v2-targets"))
    if len(argv) >= 3 and argv[1] == "scan":
        macho, _a, _i = e01_tools(e01)
        json.dump(scan_tree(argv[2], macho), sys.stdout, indent=1, sort_keys=True)
        return 0
    if len(argv) >= 2 and argv[1] == "lint":
        per = {}
        with open(os.path.join(ROOT, "names.tsv")) as f:
            text = f.read()
        for line in text.splitlines():
            if line.startswith("#") or line.startswith("name\t"):
                continue
            name, count, _st, apps = line.split("\t")
            per[name] = set(apps.split(","))
            if int(count) != len(per[name]) or not NAME.match(name):
                print(f"LINT: bad row {name}", file=sys.stderr)
                return 1
        if render_tsv(per) != text:
            print("LINT: names.tsv order, header or statuses do not match names.py", file=sys.stderr)
            return 1
        print(f"names.tsv well formed ({len(per)} names)")
        return 0
    if len(argv) >= 2 and argv[1] in ("corpus", "check"):
        e01 = opt(argv, "--e01", e01)
        _m, acquire, _i = e01_tools(e01)
        text = render_tsv(corpus(e01, opt(argv, "--cache", acquire.default_cache())))
        if argv[1] == "corpus":
            sys.stdout.write(text)
            return 0
        with open(os.path.join(ROOT, "names.tsv")) as f:
            if f.read() != text:
                print("DRIFT: names.tsv differs from the corpus scan", file=sys.stderr)
                return 1
        print("names.tsv matches the corpus scan")
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
