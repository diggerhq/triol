#!/usr/bin/env python3
"""F08 inspector: pin what a thin arm64 Mach-O language binary asks of the guest.

Original, stdlib only. Two sources of facts, kept apart:

* `read_macho` parses the file itself: header, load commands, segments, dyld-info
  rebase/bind opcode streams, symbol table.
* `code_facts` reads `llvm-objdump -d` text (an independent tool) for instruction-level
  evidence: system registers touched at EL0, supervisor calls, the stub each import goes
  through and the functions that call it, and the Go TLS bootstrap.

`report` joins them with the C04 guest libSystem exports and go/routes.json, so every
import is either provided or routed to a named requirement. Nothing is executed.
"""
import hashlib
import json
import re
import struct
import subprocess
import sys

MH_MAGIC_64 = 0xFEEDFACF
CPU_ARM64 = 0x0100000C
LC_REQ_DYLD = 0x80000000
LC = {
    0x02: "LC_SYMTAB", 0x0B: "LC_DYSYMTAB", 0x0C: "LC_LOAD_DYLIB", 0x0E: "LC_LOAD_DYLINKER",
    0x19: "LC_SEGMENT_64", 0x1B: "LC_UUID", 0x1D: "LC_CODE_SIGNATURE",
    0x18 | LC_REQ_DYLD: "LC_LOAD_WEAK_DYLIB", 0x1C | LC_REQ_DYLD: "LC_RPATH",
    0x22: "LC_DYLD_INFO", 0x22 | LC_REQ_DYLD: "LC_DYLD_INFO_ONLY", 0x26: "LC_FUNCTION_STARTS",
    0x28 | LC_REQ_DYLD: "LC_MAIN", 0x29: "LC_DATA_IN_CODE", 0x2A: "LC_SOURCE_VERSION",
    0x32: "LC_BUILD_VERSION", 0x33 | LC_REQ_DYLD: "LC_DYLD_EXPORTS_TRIE",
    0x34 | LC_REQ_DYLD: "LC_DYLD_CHAINED_FIXUPS",
}
MH_FLAGS = [
    (0x1, "NOUNDEFS"), (0x4, "DYLDLINK"), (0x8, "BINDATLOAD"), (0x80, "TWOLEVEL"),
    (0x100, "FORCE_FLAT"), (0x200000, "PIE"), (0x800000, "HAS_TLV_DESCRIPTORS"),
]
PLATFORM = {1: "macos", 2: "ios"}
MAX_CMDS, MAX_BINDS = 256, 100000


class Bad(Exception):
    pass


def _u(fmt, b, off):
    n = struct.calcsize(fmt)
    if off < 0 or off + n > len(b):
        raise Bad(f"read past end at {off:#x}")
    return struct.unpack_from("<" + fmt, b, off)


def _cstr(b, off, end):
    e = b.find(b"\0", off, end)
    if e < 0:
        raise Bad(f"unterminated string at {off:#x}")
    return b[off:e].decode("utf-8", "replace")


def _uleb(b, p, end):
    v = s = 0
    while True:
        if p >= end or s > 63:
            raise Bad("bad uleb")
        c = b[p]
        p += 1
        v |= (c & 0x7F) << s
        s += 7
        if c < 0x80:
            return v, p


def _ver(v):
    return f"{v >> 16}.{(v >> 8) & 0xFF}.{v & 0xFF}"


def _prot(p):
    return "".join(c if p & m else "-" for c, m in (("r", 1), ("w", 2), ("x", 4)))


def read_macho(b):
    magic, cpu, sub, ftype, ncmds, sizeofcmds, flags, _r = _u("8I", b, 0)
    if magic != MH_MAGIC_64 or cpu != CPU_ARM64:
        raise Bad("not a thin little-endian arm64 Mach-O")
    if ncmds > MAX_CMDS or 32 + sizeofcmds > len(b):
        raise Bad("load commands out of bounds")
    out = {
        "cpu_subtype": "arm64e" if sub & 0xFF == 2 else "arm64",
        "filetype": {2: "execute", 6: "dylib"}.get(ftype, ftype),
        "flags": [n for m, n in MH_FLAGS if flags & m],
        "flags_raw": f"{flags:#x}",
        "load_commands": [], "segments": [], "dylibs": [],
    }
    p, end, symtab, dyld_info = 32, 32 + sizeofcmds, None, None
    for _ in range(ncmds):
        cmd, size = _u("2I", b, p)
        if size < 8 or p + size > end:
            raise Bad(f"load command size at {p:#x}")
        name = LC.get(cmd, f"{cmd:#x}")
        out["load_commands"].append(name)
        if cmd == 0x19:
            seg = _u("16s4Q4I", b, p + 8)
            out["segments"].append({
                "name": seg[0].rstrip(b"\0").decode(), "vmaddr": f"{seg[1]:#x}", "vmsize": f"{seg[2]:#x}",
                "fileoff": f"{seg[3]:#x}", "filesize": f"{seg[4]:#x}", "maxprot": _prot(seg[5]),
                "initprot": _prot(seg[6]), "nsects": seg[7],
                "file_only": seg[2] == 0 and seg[4] > 0,
            })
            for s in range(seg[7]):
                q = p + 72 + 80 * s
                sect, segn = _u("16s16s", b, q)
                addr, ssize = _u("2Q", b, q + 32)
                out.setdefault("_sections", {})[sect.rstrip(b"\0").decode()] = (addr, ssize)
        elif cmd in (0x0C, 0x18 | LC_REQ_DYLD):
            (off,) = _u("I", b, p + 8)
            ts, cur, compat = _u("3I", b, p + 12)
            out["dylibs"].append({"name": _cstr(b, p + off, p + size),
                                  "weak": cmd != 0x0C, "current": _ver(cur), "compat": _ver(compat)})
        elif cmd == 0x0E:
            (off,) = _u("I", b, p + 8)
            out["dylinker"] = _cstr(b, p + off, p + size)
        elif cmd == 0x28 | LC_REQ_DYLD:
            eo, ss = _u("2Q", b, p + 8)
            out["main"] = {"entryoff": f"{eo:#x}", "stacksize": f"{ss:#x}"}
        elif cmd == 0x32:
            plat, minos, sdk = _u("3I", b, p + 8)
            out["build"] = {"platform": PLATFORM.get(plat, plat), "minos": _ver(minos), "sdk": _ver(sdk)}
        elif cmd in (0x22, 0x22 | LC_REQ_DYLD):
            dyld_info = _u("10I", b, p + 8)
        elif cmd == 0x02:
            symtab = _u("4I", b, p + 8)
        elif cmd == 0x34 | LC_REQ_DYLD:
            out["chained_fixups"] = True
        p += size
    out["fixups"] = "chained" if out.get("chained_fixups") else ("opcodes" if dyld_info else "none")
    out["binds"], out["rebases"] = [], 0
    if dyld_info:
        r_off, r_size, b_off, b_size, w_off, w_size, l_off, l_size, e_off, e_size = dyld_info
        out["rebases"] = _count_rebases(b, r_off, r_size)
        out["binds"] = _binds(b, b_off, b_size, out["segments"])
        out["weak_bind_size"], out["lazy_bind_size"], out["export_size"] = w_size, l_size, e_size
    out["_symbols"] = _symbols(b, symtab) if symtab else {}
    return out


def _count_rebases(b, off, size):
    p, end, n = off, off + size, 0
    if end > len(b):
        raise Bad("rebase stream out of bounds")
    while p < end:
        c = b[p]
        p += 1
        op, imm = c & 0xF0, c & 0x0F
        if op == 0x00:
            break
        if op in (0x10, 0x30):
            continue
        if op == 0x20:
            _v, p = _uleb(b, p, end)
        elif op == 0x40:
            _v, p = _uleb(b, p, end)
        elif op == 0x50:
            n += imm
        elif op == 0x60:
            v, p = _uleb(b, p, end)
            n += v
        elif op == 0x70:
            _v, p = _uleb(b, p, end)
            n += 1
        elif op == 0x80:
            v, p = _uleb(b, p, end)
            _s, p = _uleb(b, p, end)
            n += v
        else:
            raise Bad(f"rebase opcode {c:#x}")
    return n


def _binds(b, off, size, segs):
    """Non-lazy bind opcodes -> [{symbol, ordinal, segment, offset}]."""
    p, end = off, off + size
    if end > len(b):
        raise Bad("bind stream out of bounds")
    ordv, name, seg, so, out = 0, None, 0, 0, []

    def act():
        if name is None:
            raise Bad("bind before symbol")
        if len(out) >= MAX_BINDS:
            raise Bad("too many binds")
        out.append({"symbol": name, "ordinal": ordv, "segment": segs[seg]["name"], "offset": f"{so:#x}"})

    while p < end:
        c = b[p]
        p += 1
        op, imm = c & 0xF0, c & 0x0F
        if op == 0x00:
            break
        if op == 0x10:
            ordv = imm
        elif op == 0x20:
            ordv, p = _uleb(b, p, end)
        elif op == 0x30:
            ordv = imm - 16 if imm else 0
        elif op == 0x40:
            name = _cstr(b, p, end)
            p += len(name.encode()) + 1
        elif op == 0x50:
            pass
        elif op == 0x60:
            _v, p = _uleb(b, p, end)
        elif op == 0x70:
            seg = imm
            so, p = _uleb(b, p, end)
            if seg >= len(segs):
                raise Bad("bind segment index")
        elif op == 0x80:
            v, p = _uleb(b, p, end)
            so = (so + v) & (2 ** 64 - 1)
        elif op == 0x90:
            act()
            so += 8
        elif op == 0xA0:
            act()
            v, p = _uleb(b, p, end)
            so += 8 + v
        elif op == 0xB0:
            act()
            so += 8 + imm * 8
        elif op == 0xC0:
            cnt, p = _uleb(b, p, end)
            skip, p = _uleb(b, p, end)
            for _ in range(cnt):
                act()
                so += 8 + skip
        else:
            raise Bad(f"bind opcode {c:#x}")
    return out


def _symbols(b, st):
    symoff, nsyms, stroff, strsize = st
    out = {}
    for i in range(nsyms):
        strx, ntype, sect, desc, value = _u("IBBHQ", b, symoff + 16 * i)
        if ntype & 0xE0 or ntype & 0x0E != 0x0E or strx >= strsize:
            continue  # stabs and non-section symbols
        out[value] = _cstr(b, stroff + strx, stroff + strsize)
    return out


# ---------------------------------------------------------------- code facts (llvm-objdump)

FN = re.compile(r"^([0-9a-f]+) <(.+)>:$")
INS = re.compile(r"^\s*([0-9a-f]+):\s+(\S+)\s*(.*)$")


def disassemble(path, objdump="llvm-objdump"):
    return subprocess.run([objdump, "-d", "--no-show-raw-insn", path], check=True,
                          capture_output=True, text=True).stdout


def code_facts(text, got, stub_range):
    """got: {address: symbol} of bind slots; stub_range: (start, end) of __symbol_stub1."""
    fn, page, sysregs, svc = None, {}, {}, 0
    stubs, callers, direct, funcs = {}, {}, {}, {}
    last_adrp = None
    for line in text.splitlines():
        m = FN.match(line)
        if m:
            fn = m.group(2)
            funcs[fn] = []
            continue
        m = INS.match(line)
        if not m or fn is None:
            continue
        addr, mn, ops = int(m.group(1), 16), m.group(2), m.group(3)
        funcs[fn].append((addr, mn, ops))
        if mn in ("mrs", "msr"):
            reg = ops.split(",")[1 if mn == "mrs" else 0].strip()
            sysregs.setdefault(f"{mn} {reg}", set()).add(fn)
        elif mn == "svc":
            svc += 1
        elif mn == "adrp":
            r, tgt = ops.split(",")[0].strip(), int(ops.split("0x")[1].split()[0], 16)
            page[r] = tgt
            last_adrp = addr
        elif mn == "ldr":
            mm = re.match(r"(x\d+), \[(x\d+), #0x([0-9a-f]+)\]", ops)
            if mm and mm.group(2) in page:
                slot = page[mm.group(2)] + int(mm.group(3), 16)
                if slot in got:
                    if stub_range[0] <= addr < stub_range[1]:
                        stubs[last_adrp] = got[slot]
                    else:
                        direct.setdefault(got[slot], set()).add(fn)
        elif mn in ("bl", "b"):
            mm = re.match(r"0x([0-9a-f]+)", ops)
            if mm and stub_range[0] <= int(mm.group(1), 16) < stub_range[1]:
                callers.setdefault(int(mm.group(1), 16), set()).add(fn)
    users = {}
    for a, sym in stubs.items():
        users.setdefault(sym, set()).update(callers.get(a, set()))
    for sym, fns in direct.items():
        users.setdefault(sym, set()).update(fns)
    return {
        "sysregs": {k: sorted(v) for k, v in sorted(sysregs.items())},
        "svc_count": svc,
        "import_users": {k: sorted(v) for k, v in sorted(users.items())},
        "go_tls": go_tls(funcs),
    }


def _imm64(ins, i):
    """Value built by a mov/movk run starting at ins[i] into one register, or None."""
    m = re.match(r"(x\d+), #0x([0-9a-f]+)", ins[i][2])
    if ins[i][1] != "mov" or not m:
        return None, i
    reg, v, j = m.group(1), int(m.group(2), 16), i + 1
    while j < len(ins) and ins[j][1] == "movk":
        mk = re.match(rf"{reg}, #0x([0-9a-f]+), lsl #(\d+)", ins[j][2])
        if not mk:
            break
        v |= int(mk.group(1), 16) << int(mk.group(2))
        j += 1
    return v, j


def go_tls(funcs):
    """Evidence of Go's darwin/arm64 TLS bootstrap, or {'found': False}."""
    rt0 = next((v for k, v in funcs.items() if k.startswith("_runtime.rt0_go")), None)
    tls = funcs.get("_runtime.tlsinit")
    load_g = funcs.get("_runtime.load_g.abi0")
    if not (rt0 and tls and load_g):
        return {"found": False}
    # rt0_go must read TPIDRRO_EL0, mask the low 3 bits, then call tlsinit.
    seq = [(mn, ops) for _a, mn, ops in rt0]
    i = next((k for k, (mn, ops) in enumerate(seq) if mn == "mrs" and "TPIDRRO_EL0" in ops), None)
    rt0_ok = (i is not None and seq[i + 1] == ("and", "x0, x0, #0xfffffffffffffff8")
              and any(mn == "bl" and "tlsinit" in ops for mn, ops in seq[i:i + 8]))
    calls = [ops.split("<")[1].rstrip(">") for _a, mn, ops in tls if mn == "bl" and "<" in ops]
    magics, k = set(), 0
    while k < len(tls):
        v, j = _imm64(tls, k)
        if v is not None and j > k + 1:
            magics.add(v)
        k = max(j, k + 1)
    bound = [int(m.group(1), 16) for _a, mn, ops in tls if mn == "cmp"
             for m in [re.match(r"x\d+, #0x([0-9a-f]+)$", ops)] if m]
    lg = [mn for _a, mn, _o in load_g]
    return {
        "found": True,
        "rt0_reads_tpidrro_masked_then_tlsinit": rt0_ok,
        "tlsinit_calls": calls,
        "magic": [f"{m:#018x}" for m in sorted(magics)],
        "scan_words": bound,
        "load_g": " ".join(f"{mn} {ops}" for _a, mn, ops in load_g if mn != "ret"),
        "load_g_reads_tpidrro": "mrs" in lg and any("TPIDRRO_EL0" in o for _a, _m, o in load_g),
    }


# ---------------------------------------------------------------- join

def c04_exports(path):
    syms = []
    for line in open(path, encoding="utf-8"):
        m = re.match(r"\s*\.globl\s+(\S+)", line)
        if m:
            syms.append(m.group(1))
    return sorted(set(syms))


def report(path, routes, exports, objdump="llvm-objdump"):
    b = open(path, "rb").read()
    mo = read_macho(b)
    seg_of = {s["name"]: s for s in mo["segments"]}
    got = {}
    for bd in mo["binds"]:
        got[int(seg_of[bd["segment"]]["vmaddr"], 16) + int(bd["offset"], 16)] = bd["symbol"]
    st = mo["_sections"].get("__symbol_stub1", (0, 0))
    code = code_facts(disassemble(path, objdump), got, (st[0], st[0] + st[1]))
    twolevel = "TWOLEVEL" in mo["flags"]
    imports = sorted({bd["symbol"] for bd in mo["binds"]})
    used_libs = sorted({bd["ordinal"] for bd in mo["binds"]})
    prov, missing, unrouted = [], {}, []
    route_of = {s: rid for rid, r in routes["requirements"].items() for s in r.get("symbols", [])}
    for s in imports:
        if s in exports:
            prov.append(s)
        elif s in route_of:
            missing.setdefault(route_of[s], []).append(s)
        else:
            unrouted.append(s)
    for k in ("_symbols", "_sections", "chained_fixups"):
        mo.pop(k, None)
    binds = mo.pop("binds")
    return {
        "v": 0,
        "file": {"sha256": hashlib.sha256(b).hexdigest(), "size": len(b)},
        "macho": mo,
        "namespace": "twolevel" if twolevel else "flat",
        "bind_count": len(binds),
        "bind_ordinals_used": used_libs,
        "imports": imports,
        "code": code,
        "guest_libsystem": {"provided": prov, "missing_by_requirement": missing, "unrouted": unrouted},
    }


def main(argv):
    import argparse
    ap = argparse.ArgumentParser()
    ap.add_argument("binary")
    ap.add_argument("--routes", required=True)
    ap.add_argument("--c04", required=True, help="runtime/libsystem/src/libsystem.S")
    ap.add_argument("--objdump", default="llvm-objdump")
    a = ap.parse_args(argv[1:])
    try:
        r = report(a.binary, json.load(open(a.routes)), c04_exports(a.c04), a.objdump)
    except Bad as e:
        print(json.dumps({"v": 0, "status": "malformed", "detail": str(e)}))
        return 1
    json.dump(r, sys.stdout, indent=1, sort_keys=True)
    print()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
