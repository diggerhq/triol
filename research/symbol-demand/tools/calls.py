"""arm64 call-site literals: the symbol name a Mach-O image passes to a
system-symbol API.

Original code (stdlib only), written from public facts: the AArch64
instruction encodings (Arm ARM), the Mach-O load commands and chained-fixup
pointer formats (<mach-o/loader.h>, <mach-o/fixup-chains.h> as documented
publicly), the Objective-C selector-reference and CFString layouts, and the
Swift String ABI (small strings: up to 15 UTF-8 bytes inline, discriminator
0xE0|n in the top byte of the second word; large literals: count|0xD000.. in
the first word, (address - 32)|0x8000.. in the second).

Two kinds of call site are watched:

- objc-call: a call through the `__objc_stubs` entry of a watched selector,
  or a call to `_objc_msgSend` with x1 loaded from that selector's reference.
  The name is the first argument, x2: an NSString literal (CFString) or a C
  string. Swift callers bridge a String first (`_bridgeToObjectiveC`): the
  result register of any unwatched call that was passed a Swift literal is
  tagged with that literal, and the tag follows `mov` into x2.
- swiftui-call: a call to SwiftUI `Image(systemName:)` (through `__stubs`, or
  `blr` of a register loaded from its GOT slot). The name is the String in
  (x0, x1).

Wrappers: a function whose own parameter reaches the name argument (a Swift
thunk that bridges a String parameter, or a C/ObjC helper that passes an
NSString parameter straight through) is found on a first sweep; on the second
sweep every direct `bl` to it is a site, read like the calls above. Only one
level is followed, and only direct calls: a wrapper that is an Objective-C
method (reached through objc_msgSend with its own selector) is not.

A site where no literal is recovered is counted as dynamic: the name comes
from a variable, a table, string interpolation or another function.

Each sweep is a linear pass over `__text` with a small constant propagator
(adrp, adr, add/sub imm, orr imm, movz/movk/movn, mov, ldr imm). Register
state resets at ret, br and unconditional b, and x0-x18 are clobbered by
every call; a parameter held in x19-x28 survives a local b (the `cbz`/`b`
diamond around an optional argument). It is a heuristic, not a decompiler:
a reported name was a constant in the argument register at the call, so it
can miss names but should not invent them.
"""
import struct

OBJC_SELECTORS = (
    b"imageWithSystemSymbolName:accessibilityDescription:",
    b"imageWithSystemSymbolName:variableValue:accessibilityDescription:",
)
SWIFT_IMPORTS = {
    "_$s7SwiftUI5ImageV10systemNameACSS_tcfC": "swiftui-call",
}
MASK64 = (1 << 64) - 1
LC_SEGMENT_64 = 0x19
LC_DYLD_CHAINED_FIXUPS = 0x80000034
LC_DYLD_INFO = (0x22, 0x80000022)


class Image:
    """Sections, selector references, CFStrings and GOT binds of one arm64 image."""

    def __init__(self, data, macho):
        (_ct, _cs, off, size), _ = macho.pick_arm64(data)
        self.d = data[off:off + size]
        self.macho = macho
        magic, _ct, _cs, _ft, ncmds, _sz, _fl, _r = struct.unpack_from("<IiiIIIII", self.d, 0)
        if magic != 0xFEEDFACF:
            raise ValueError("not a 64-bit Mach-O")
        self.sects, self.base, self.imports, p = {}, None, [], 32
        chained, dyld_info, segs = None, None, []
        for _ in range(ncmds):
            cmd, csz = struct.unpack_from("<II", self.d, p)
            if cmd == LC_SEGMENT_64:
                seg = self.d[p + 8:p + 24].rstrip(b"\0").decode("latin-1")
                vmaddr, _vs, fileoff = struct.unpack_from("<QQQ", self.d, p + 24)
                segs.append(vmaddr)
                if seg == "__TEXT":
                    self.base = vmaddr - fileoff
                nsect = struct.unpack_from("<I", self.d, p + 64)[0]
                q = p + 72
                for _ in range(nsect):
                    sn = self.d[q:q + 16].rstrip(b"\0").decode("latin-1")
                    addr, sz, fo = struct.unpack_from("<QQI", self.d, q + 32)
                    flags = struct.unpack_from("<I", self.d, q + 64)[0]
                    zerofill = (flags & 0xFF) in (1, 0xC, 0x12)
                    self.sects.setdefault(sn, (addr, sz, 0 if zerofill else fo))
                    q += 80
            elif cmd == LC_DYLD_CHAINED_FIXUPS:
                chained = struct.unpack_from("<II", self.d, p + 8)
            elif cmd in LC_DYLD_INFO:
                _ro, _rs, bo, bs, _wo, _ws, lo, ls = struct.unpack_from("<8I", self.d, p + 8)
                dyld_info = ((bo, bs, False), (lo, ls, True))
            p += csz
        if self.base is None:
            raise ValueError("no __TEXT segment")
        if chained:
            self.imports = [n for n, _lib, _w in macho.chained_imports(macho.Buf(self.d), *chained)]
        self.fixups = "chained" if chained else "opcodes"
        self.binds = {}
        for off, size, lazy in dyld_info or ():
            self.binds.update(bind_addresses(self.d[off:off + size], segs, lazy))

    def sect(self, name):
        return self.sects.get(name, (0, 0, 0))

    def within(self, name, a):
        addr, sz, _ = self.sect(name)
        return addr <= a < addr + sz

    def off(self, a):
        for addr, sz, fo in self.sects.values():
            if fo and addr <= a < addr + sz:
                return fo + (a - addr)
        return None

    def u64(self, a):
        o = self.off(a)
        if o is None or o + 8 > len(self.d):
            return None
        return struct.unpack_from("<Q", self.d, o)[0]

    def rebase(self, a):
        """Target vmaddr of a rebased pointer at a, else None."""
        raw = self.u64(a)
        if raw is None:
            return None
        t, bind = self.macho.chained_target(raw, self.base)
        if bind or t is None:
            return None
        return t + self.base if t < self.base else t

    def bound(self, a):
        """Imported name bound at pointer slot a (dyld-info bind, or a plain
        arm64 chained bind), else None."""
        if a in self.binds:
            return self.binds[a]
        raw = self.u64(a)
        if raw is None or not raw >> 63:
            return None
        ordinal = raw & 0xFFFFFF
        return self.imports[ordinal] if ordinal < len(self.imports) else None

    def cstr(self, a, limit=256):
        o = self.off(a)
        if o is None:
            return None
        e = self.d.find(b"\0", o, o + limit)
        return None if e < 0 else self.d[o:e]

    def raw(self, a, n):
        o = self.off(a)
        return None if o is None or o + n > len(self.d) else self.d[o:o + n]


def _uleb(b, p):
    v = sh = 0
    while True:
        if p >= len(b) or sh > 63:
            raise ValueError("bad uleb128")
        c = b[p]
        p += 1
        v |= (c & 0x7F) << sh
        sh += 7
        if not c & 0x80:
            return v, p


def bind_addresses(b, segs, lazy):
    """{vmaddr: symbol} from a dyld-info bind or lazy-bind opcode stream
    (BIND_OPCODE_* from <mach-o/loader.h>)."""
    out, p, name, addr = {}, 0, None, 0
    while p < len(b):
        c = b[p]
        p += 1
        op, imm = c & 0xF0, c & 0x0F
        if op == 0x00:
            if not lazy:
                break
        elif op in (0x10, 0x30, 0x50):
            pass
        elif op == 0x20:
            _v, p = _uleb(b, p)
        elif op == 0x40:
            e = b.find(b"\0", p)
            if e < 0:
                raise ValueError("unterminated bind symbol")
            name = b[p:e].decode("utf-8", "replace")
            p = e + 1
        elif op == 0x60:
            _v, p = _uleb(b, p)  # sleb skips the same way
        elif op == 0x70:
            off, p = _uleb(b, p)
            addr = (segs[imm] if imm < len(segs) else 0) + off
        elif op == 0x80:
            v, p = _uleb(b, p)
            addr = (addr + v) & MASK64
        elif op == 0x90:
            out[addr] = name
            addr += 8
        elif op == 0xA0:
            v, p = _uleb(b, p)
            out[addr] = name
            addr = (addr + 8 + v) & MASK64
        elif op == 0xB0:
            out[addr] = name
            addr += 8 + imm * 8
        elif op == 0xC0:
            count, p = _uleb(b, p)
            skip, p = _uleb(b, p)
            for _ in range(min(count, 1 << 20)):
                out[addr] = name
                addr += 8 + skip
        else:
            break  # threaded binds (arm64e) and unknown opcodes: stop
    return out


def sx(v, bits):
    return v - (1 << bits) if v & (1 << (bits - 1)) else v


def bitmask(n, immr, imms):
    """DecodeBitMasks for 64-bit logical immediates (Arm ARM)."""
    length = (n << 6 | (~imms & 0x3F)).bit_length() - 1
    if length < 1:
        return None
    size = 1 << length
    levels = size - 1
    s, r = imms & levels, immr & levels
    if s == levels:
        return None
    welem = (1 << (s + 1)) - 1
    elem = ((welem >> r) | (welem << (size - r))) & ((1 << size) - 1)
    mask = 0
    for k in range(0, 64, size):
        mask |= elem << k
    return mask


RET, BRANCH = "ret", "branch"


def _writes_rd(i):
    """Conservative: data-processing instructions and loads may write rd;
    stores, branches and system instructions do not."""
    op0 = (i >> 25) & 0xF
    if op0 in (0x8, 0x9, 0x5, 0xD):
        return True
    if op0 in (0x4, 0x6, 0xC, 0xE):
        return bool(i & (1 << 22)) or (i >> 24) & 0x3F in (0x18, 0x1C, 0x58)
    return False


def step(i, pc, regs):
    """Apply one instruction to regs. Returns ('bl', target) or ('blr', reg)
    for calls, RET/BRANCH for control flow that ends the run, else None."""
    rd, rn = i & 31, (i >> 5) & 31
    if i & 0x9F000000 == 0x90000000:  # adrp
        regs[rd] = ((pc & ~0xFFF) + (sx(((i >> 5) & 0x7FFFF) << 2 | (i >> 29) & 3, 21) << 12)) & MASK64
    elif i & 0x9F000000 == 0x10000000:  # adr
        regs[rd] = (pc + sx(((i >> 5) & 0x7FFFF) << 2 | (i >> 29) & 3, 21)) & MASK64
    elif i & 0x7F800000 in (0x11000000, 0x51000000):  # add/sub imm (64/32), not adds/subs
        imm = ((i >> 10) & 0xFFF) << (12 if (i >> 22) & 1 else 0)
        v = regs.get(rn) if rn != 31 else None
        if isinstance(v, int):
            v = (v - imm if i & 0x40000000 else v + imm) & (MASK64 if i >> 31 else 0xFFFFFFFF)
        else:
            v = None
        if rd != 31:
            regs[rd] = v
    elif i & 0xFF800000 == 0xB2000000:  # orr imm 64
        m = bitmask((i >> 22) & 1, (i >> 16) & 0x3F, (i >> 10) & 0x3F)
        v = 0 if rn == 31 else regs.get(rn)
        if rd != 31:
            regs[rd] = (v | m) & MASK64 if isinstance(v, int) and m is not None else None
    elif i & 0xFFC00000 == 0xF9400000:  # ldr x, [xn, #imm]
        v = regs.get(rn)
        regs[rd] = ("ld", (v + ((i >> 10) & 0xFFF) * 8) & MASK64) if isinstance(v, int) else None
    elif i & 0x7F800000 == 0x52800000:  # movz
        v = ((i >> 5) & 0xFFFF) << (16 * ((i >> 21) & 3))
        regs[rd] = v if i >> 31 else v & 0xFFFFFFFF
    elif i & 0x7F800000 == 0x72800000:  # movk
        sh = 16 * ((i >> 21) & 3)
        old = regs.get(rd)
        regs[rd] = (old & ~(0xFFFF << sh)) | (((i >> 5) & 0xFFFF) << sh) if isinstance(old, int) else None
    elif i & 0x7F800000 == 0x12800000:  # movn
        v = ~(((i >> 5) & 0xFFFF) << (16 * ((i >> 21) & 3)))
        regs[rd] = v & (MASK64 if i >> 31 else 0xFFFFFFFF)
    elif i & 0xFFE0FFE0 == 0xAA0003E0:  # mov xd, xm
        regs[rd] = regs.get((i >> 16) & 31)
    elif i & 0xFC000000 == 0x94000000:  # bl
        return ("bl", (pc + sx(i & 0x3FFFFFF, 26) * 4) & MASK64)
    elif i & 0xFFFFFC1F == 0xD63F0000:  # blr
        return ("blr", rn)
    elif i & 0xFFFFFC1F == 0xD65F0000:  # ret
        return RET
    elif i & 0xFFFFFC1F == 0xD61F0000 or i & 0xFC000000 == 0x14000000:  # br, b
        return BRANCH
    elif _writes_rd(i):
        regs.pop(rd, None)
        if (i >> 27) & 7 == 5 and i & (1 << 22):  # load pair also writes Rt2
            regs.pop((i >> 10) & 31, None)
    return None


def swift_string(img, w0, w1):
    """Decode a Swift String literal passed in two registers."""
    if not (isinstance(w0, int) and isinstance(w1, int)):
        return None
    if w1 >> 60 == 0xE:  # small string
        n = (w1 >> 56) & 0xF
        raw = struct.pack("<QQ", w0, w1 & ((1 << 56) - 1))
        if n == 0 or raw[n:15].strip(b"\0"):
            return None
        return raw[:n]
    if w1 >> 63 and w0 >> 60 == 0xD:  # large literal
        n = w0 & 0xFFFFFFFFFFFF
        addr = (w1 & ((1 << 60) - 1)) + 32
        return img.raw(addr, n) if 0 < n <= 256 else None
    return None


def objc_string(img, v):
    """NSString literal or C string at address v, or a bridged Swift literal."""
    if isinstance(v, tuple) and v[0] == "str":
        return v[1]
    if not isinstance(v, int):
        return None
    if img.within("__cfstring", v):
        p = img.rebase(v + 16)
        n = img.u64(v + 24)
        s = img.cstr(p) if p else None
        return s if s is not None and n == len(s) else None
    if img.within("__cstring", v):
        return img.cstr(v)
    return None


def watched(img):
    """Call targets {addr: (kind, detail)}, selector refs, and GOT slots."""
    selrefs = set()
    addr, sz, _ = img.sect("__objc_selrefs")
    for a in range(addr, addr + sz, 8):
        t = img.rebase(a)
        if t and img.cstr(t, 96) in OBJC_SELECTORS:
            selrefs.add(a)
    targets = {}
    addr, sz, fo = img.sect("__objc_stubs")
    if selrefs and fo:
        for a in range(addr, addr + sz - 4, 4):  # a stub starts: adrp x1 ; ldr x1, [x1, #off]
            regs = {}
            for k in range(2):
                step(struct.unpack_from("<I", img.d, fo + (a - addr) + 4 * k)[0], a + 4 * k, regs)
            v = regs.get(1)
            if isinstance(v, tuple) and v[1] in selrefs:
                targets[a] = ("objc", None)
    slots = {}
    for name in ("__got", "__auth_got", "__la_symbol_ptr"):
        gaddr, gsz, _ = img.sect(name)
        for a in range(gaddr, gaddr + gsz, 8):
            n = img.bound(a)
            if n in SWIFT_IMPORTS:
                slots[a] = ("swift", SWIFT_IMPORTS[n])
            elif n == "_objc_msgSend":
                slots[a] = ("msgsend", None)
    addr, sz, fo = img.sect("__stubs")
    if fo:
        for a in range(addr, addr + sz - 4, 4):  # adrp x16 ; ldr x16, [x16, #off] ; br x16
            regs = {}
            for k in range(2):
                step(struct.unpack_from("<I", img.d, fo + (a - addr) + 4 * k)[0], a + 4 * k, regs)
            v = regs.get(16)
            if isinstance(v, tuple) and v[1] in slots:
                targets[a] = slots[v[1]]
    return targets, selrefs, slots


def _entries(words, taddr):
    """Addresses that some `bl` in __text calls: known function starts."""
    out = set()
    for k, i in enumerate(words):
        if i & 0xFC000000 == 0x94000000:
            out.add((taddr + 4 * k + sx(i & 0x3FFFFFF, 26) * 4) & MASK64)
    return out


def _sweep(img, words, taddr, targets, selrefs, slots, entries, thunks):
    """One linear sweep. Returns sites and fills `thunks` with functions that
    bridge their own String parameter (x<i>, x<i+1>) into the watched
    selector's name argument: {entry: ("swift", i)}, or pass their own
    NSString parameter x<i> straight through: {entry: ("objc", i)}."""
    regs, out, entry = {}, [], None
    for k in range(len(words)):
        pc = taddr + 4 * k
        if pc in entries:
            entry, regs = pc, {x: ("arg", x) for x in range(8)}
        r = step(words[k], pc, regs)
        if r is None:
            continue
        if r in (RET, BRANCH):
            # A parameter bridged into a callee-saved register survives a
            # local branch (the `cbz`/`b` diamond around an optional).
            keep = {} if r == RET else {x: v for x, v in regs.items()
                                        if 19 <= x <= 28 and isinstance(v, tuple) and v[0] in ("arg", "argstr")}
            regs = keep
            continue
        if r[0] == "bl":
            tgt = targets.get(r[1]) or (("thunk", thunks[r[1]]) if r[1] in thunks else None)
        else:
            v = regs.get(r[1])
            tgt = slots.get(v[1]) if isinstance(v, tuple) and v[0] == "ld" else None
        site, name = None, None
        if tgt and tgt[0] in ("objc", "msgsend"):
            v = regs.get(1)
            if tgt[0] == "objc" or (isinstance(v, tuple) and v[0] == "ld" and v[1] in selrefs):
                x2 = regs.get(2)
                if isinstance(x2, tuple) and x2[0] in ("arg", "argstr") and entry is not None:
                    thunks[entry] = ("swift" if x2[0] == "argstr" else "objc", x2[1])
                else:
                    site, name = "objc-call", objc_string(img, x2)
        elif tgt and tgt[0] == "swift":
            site, name = tgt[1], swift_string(img, regs.get(0), regs.get(1))
        elif tgt and tgt[0] == "thunk":
            lang, x = tgt[1]
            site = "objc-call"
            name = (swift_string(img, regs.get(x), regs.get(x + 1)) if lang == "swift"
                    else objc_string(img, regs.get(x)))
        if site:
            out.append((site, name.decode("utf-8", "replace") if name else None))
        # An unwatched call passed a Swift literal is taken to bridge it: its
        # result in x0 carries the literal for a later `mov x2, x0`. Passed
        # the function's own String parameter, it carries that parameter.
        s = None if site else swift_string(img, regs.get(0), regs.get(1))
        a0, a1 = regs.get(0), regs.get(1)
        arg = (not site and isinstance(a0, tuple) and a0[0] == "arg"
               and a1 == ("arg", a0[1] + 1))
        for x in range(19):
            regs.pop(x, None)
        if s:
            regs[0] = ("str", s)
        elif arg:
            regs[0] = ("argstr", a0[1])
    return out


def scan_image(img):
    """[(kind, name or None)] for every watched call site in the image,
    following one level of wrapper function (a Swift thunk or C helper that
    takes the name as a parameter): calls to the wrapper become the sites."""
    targets, selrefs, slots = watched(img)
    if not selrefs and not any(k == "swift" for k, _ in slots.values()):
        return []
    taddr, tsz, tfo = img.sect("__text")
    words = struct.unpack_from(f"<{tsz // 4}I", img.d, tfo)
    entries, thunks = _entries(words, taddr), {}
    first = _sweep(img, words, taddr, targets, selrefs, slots, entries, thunks)
    if not thunks:
        return first
    return _sweep(img, words, taddr, targets, selrefs, slots, entries, dict(thunks))
