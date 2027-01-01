"""Additional arm64 symbol-name evidence, layered on U10-4-2."""
import argparse
import csv
import hashlib
import json
import os
import re
import struct
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE = Path(os.environ.get("SYMBOL_DEMAND", HERE.parent))
sys.path[:0] = [str(BASE / "tools"), str(HERE.parents[1] / "v2-targets/tools")]
import acquire
import calls
import inventory
import macho


def section_addresses(img, name, stride):
    start, size, off = img.sect(name)
    if off and size <= len(img.d) - off:
        return range(start, start + size - stride + 1, stride)
    return ()


def methods(img, refs):
    """Map compact relative method entries to selectors, rejecting collisions."""
    start, size, off = img.sect("__objc_methlist")
    by_sel = defaultdict(set)
    end = start + size
    while off and start + 8 <= end:
        flags, n = struct.unpack("<II", img.raw(start, 8))
        if not flags and not n:
            start += 4
            continue
        if flags != 0x8000000c or n > (end - start - 8) // 12:
            break
        start += 8
        for _ in range(n):
            name, _, imp = struct.unpack("<iii", img.raw(start, 12))
            sel = refs.get(start + name)
            if sel:
                by_sel[sel].add(start + 8 + imp)
            start += 12
        start = (start + 7) & ~7
    return {sel: next(iter(imps)) for sel, imps in by_sel.items() if len(imps) == 1}


def stub_slot(img, pc, reg):
    regs = {}
    for j, word in enumerate(struct.unpack("<II", img.raw(pc, 8))):
        calls.step(word, pc + j * 4, regs)
    value = regs.get(reg)
    return value[1] if isinstance(value, tuple) and value[0] == "ld" else None


def add_const_sections(img):
    # Image keeps only the first __const, usually __TEXT. The picker lives
    # in __DATA_CONST. Give that section a separate lookup key in this image.
    p = 32
    for _ in range(struct.unpack_from("<I", img.d, 16)[0]):
        cmd, size = struct.unpack_from("<II", img.d, p)
        if size < 8 or p + size > len(img.d):
            raise ValueError("invalid load command")
        if cmd == calls.LC_SEGMENT_64:
            n = struct.unpack_from("<I", img.d, p + 64)[0]
            if 72 + n * 80 > size:
                raise ValueError("invalid section count")
            for q in range(p + 72, p + 72 + 80 * n, 80):
                sn, seg, va, length, off = struct.unpack_from("<16s16sQQI", img.d, q)
                if (sn.rstrip(b'\0'), seg.rstrip(b'\0')) == (b'__const', b'__DATA_CONST'):
                    if off and off + length <= len(img.d):
                        img.sects["picker_const"] = va, length, off
        p += size


def picker(img, target):
    """Recognize the bounded iTerm lookup function, including its nil exit."""
    if not img.within("__text", target + 35):
        return None
    w = struct.unpack("<9I", img.raw(target, 36))
    # lsr x8,x0,#5 ; cmp x8,#max ; b.hi nil ; adrp/add x8 ;
    # ldr x0,[x8,x0,lsl #3] ; ret ; nil: mov x0,#0 ; ret
    if (w[0] != 0xd345fc08 or w[1] & ~0x3ffc00 != 0xf100011f or
            w[2] != 0x540000a8 or w[3] & 0x9f00001f != 0x90000008 or
            w[4] & ~0x3ffc00 != 0x91000108 or
            w[5:] != (0xf8607900, 0xd65f03c0, 0xd2800000, 0xd65f03c0)):
        return None
    regs = {}
    for j in (3, 4):
        calls.step(w[j], target + 4*j, regs)
    base = regs[8]
    count = (((w[1] >> 10) & 4095) + 1) * 32
    if all(img.within("picker_const", p) for p in (base, base + count * 8 - 1)):
        return base, count


def choice(word, regs):
    a, b = regs.get((word >> 5) & 31), regs.get((word >> 16) & 31)
    if not isinstance(a, int) or not isinstance(b, int):
        return ("unknown-choice",)
    if word & 0x400:  # csinc (including cinc)
        b += 1
    mask = calls.MASK64 if word >> 31 else 0xffffffff
    return ("choice", a & mask, b & mask)


def alternatives(value):
    return value[1:] if isinstance(value, tuple) and value[0] == "choice" else (value,)


class Scan:
    def __init__(self, img):
        self.img = img
        add_const_sections(img)
        self.targets, _, self.slots = calls.watched(img)
        self.refs = {p: img.cstr(img.rebase(p) or 0) for p in
                     section_addresses(img, "__objc_selrefs", 8)}
        self.methods = methods(img, self.refs)
        self.entries = set(self.methods.values())
        self.callers = defaultdict(list)
        self.pickers = {}
        self.retain = set()
        for pc in section_addresses(img, "__stubs", 4):
            if not img.within("__stubs", pc + 7):
                break
            slot = stub_slot(img, pc, 16)
            if slot and img.bound(slot) in ("_objc_claimAutoreleasedReturnValue",
                                           "_objc_retainAutoreleasedReturnValue", "_objc_retain"):
                self.retain.add(pc)
        self.start, size, off = img.sect("__text")
        self.words = struct.unpack_from(f"<{size // 4}I", img.d, off)

    def index(self):
        indirect = []
        for k, w in enumerate(self.words):
            if w & 0xfc000000 == 0x94000000:
                pc = self.start + 4*k
                dest = pc + 4*calls.sx(w & 0x3ffffff, 26)
                self.callers[dest].append(pc)
                if self.img.within("__text", dest):
                    self.entries.add(dest)
            elif w & 0xfffffc1f == 0xd63f0000:
                indirect.append((self.start + 4*k, (w >> 5) & 31))
        for dest in list(self.callers):
            if self.img.within("__objc_stubs", dest):
                self.dispatch(self.refs.get(stub_slot(self.img, dest, 1)), self.callers[dest])
            elif self.targets.get(dest, (None,))[0] == "msgsend":
                for pc in self.callers[dest]:
                    self.message(pc, self.replay(pc)[1])
        for pc, rn in indirect:
            regs = self.replay(pc)[1]
            slot = regs.get(rn)
            if isinstance(slot, tuple) and slot[0] == "ld":
                kind = self.slots.get(slot[1], (None,))[0]
                if kind == "msgsend":
                    self.message(pc, regs)
                elif kind == "swift":
                    self.callers["swift"].append(pc)
        for dest, (kind, _) in self.targets.items():
            if kind == "swift":
                self.callers["swift"].extend(self.callers.get(dest, ()))

    def message(self, pc, regs):
        v = regs.get(1)
        if isinstance(v, tuple) and v[0] == "ld":
            self.dispatch(self.refs.get(v[1]), [pc])

    def dispatch(self, sel, sites):
        if sel in calls.OBJC_SELECTORS:
            self.callers["objc"].extend(sites)
        elif sel in self.methods:
            self.callers[self.methods[sel]].extend(sites)

    def result(self, dest, regs, pc):
        if dest in self.retain:
            return regs.get(0)
        if dest is None or not self.img.within("__text", dest):
            return None
        if dest not in self.pickers:
            self.pickers[dest] = picker(self.img, dest)
        table = self.pickers[dest]
        if table:
            base, count = table
            indices = alternatives(regs.get(0))
            if all(isinstance(i, int) and 0 <= i < count for i in indices):
                return ("table", pc, tuple(base + 8*i for i in indices))
            return ("unknown-index", pc)

    def replay(self, pc):
        """Replay at most 128 instructions up to (excluding) this call."""
        k = (pc - self.start) // 4
        lo = k
        while lo > max(0, k - 128) and self.start + 4*lo not in self.entries:
            lo -= 1
        entry = self.start + 4*lo
        if entry not in self.entries:
            entry = None
        regs = {r: ("arg", r) for r in range(8)} if entry else {}
        for j in range(lo, k):
            w, addr = self.words[j], self.start + 4*j
            if w & 0x7fe00800 == 0x1a800000 and (w >> 12) & 15 < 14:
                regs[w & 31] = choice(w, regs)
                continue
            action = calls.step(w, addr, regs)
            if w & 0xffe0ffe0 == 0xaa0003e0 and regs.get(w & 31) is None:
                regs[w & 31] = ("untracked", (w >> 16) & 31, addr)
            regs.pop(31, None)
            if action in (calls.BRANCH, calls.RET):
                regs, entry = {}, None
            elif action:
                result = self.result(action[1] if action[0] == "bl" else None, regs, addr)
                regs = {r: v for r, v in regs.items() if 19 <= r <= 28}
                regs[0] = result if result is not None else ("return", addr)
        return entry, regs

    def follow(self, pc, reg, limit, path=(), swift=False):
        entry, regs = self.replay(pc)
        value = regs.get(reg)
        path = path + (pc,)
        tag = value[0] if isinstance(value, tuple) else None
        if tag == "arg" and (not swift or regs.get(reg+1) == ("arg", value[1]+1)):
            parents = self.callers.get(entry, ())
            if len(path) > limit:
                yield path, "depth-limit", None
            elif not parents:
                yield path, "no-unique-caller", None
            else:
                for parent in parents:
                    if parent in path:
                        yield path, "cycle", None
                    else:
                        yield from self.follow(parent, value[1], limit, path, swift)
            return
        if swift:
            lo, hi = alternatives(value), alternatives(regs.get(reg+1))
            if len(lo) == len(hi) == 2:
                yield path, "uncorrelated-choices", None
                return
            names = [calls.swift_string(self.img, x, y) for x in lo for y in hi]
            kind = "swift-csel" if len(names) > 1 else "swift"
        elif tag == "table":
            names = [calls.objc_string(self.img, self.img.rebase(p)) for p in value[2]]
            kind = "picker"
        else:
            names = [calls.objc_string(self.img, v) for v in alternatives(value)]
            kind = "csel" if tag == "choice" else "literal"
        if not all(n and re.fullmatch(rb'[a-zA-Z0-9_.-]+', n) for n in names):
            reason = {"unknown-index": "nonconstant-or-out-of-range-index",
                      "table": "invalid-table-slot", "ld": "indirect-load"}.get(tag)
            if tag == "return":
                reason = f"opaque-call-result@{value[1]:#x}"
            elif tag == "untracked":
                reason = f"untracked-x{value[1]}@{value[2]:#x}"
            elif tag == "unknown-choice":
                reason = "nonconstant-choice"
            yield path, reason or (f"unknown-swift-x{reg}:x{reg+1}" if swift
                                   else f"nonliteral-x{reg}"), None
            return
        for i, name in enumerate(names):
            detail = kind
            if tag == "table" and not swift:
                detail += f"@{value[1]:#x}/slot@{value[2][i]:#x}"
            if len(path) > 1:
                detail = "wrapper+" + detail
            yield path, detail, name.decode()

    def evidence(self, depth=4):
        self.index()
        for api, reg in (("objc", 2), ("swift", 0)):
            for pc in self.callers[api]:
                yield from self.follow(pc, reg, depth, swift=api == "swift")


def scan_app(entry, cache, known, reports):
    archive = acquire.fetch(entry, cache)
    with tempfile.TemporaryDirectory() as tmp:
        inventory.extract(archive, tmp)
        for path in inventory.walk_files(tmp):
            with open(path, "rb") as f:
                head = f.read(8)
                if not macho.is_macho(head):
                    continue
                data = head + f.read()
            if not any(m in data for m in (b"imageWithSystemSymbolName", b"systemName")):
                continue
            try:
                img = calls.Image(data, macho)
            except macho.Reject:
                continue
            scan = Scan(img)
            if not scan.slots and not scan.targets:
                continue
            app = entry["id"]
            digest = hashlib.sha256(data).hexdigest()
            for chain, source, name in scan.evidence():
                if name and source not in ("literal", "swift") and (app, name) not in known:
                    yield (name, app, digest, ">".join(map(hex, chain)), source)
            if app == "iterm2" and Path(path).name == "iTerm2":
                reports.extend(report(scan, digest))


def report(scan, digest):
    rows = []
    with (HERE / "dynamic.tsv").open() as f:
        for item in csv.DictReader(f, delimiter="\t"):
            pc = int(item["pc"], 16)
            if item["sha256"] != digest:
                raise ValueError("different iTerm2 image")
            swift = item["argument"].startswith("swift")
            reg = int(item["argument"][-1])
            if swift and pc not in scan.callers[int(item["target"], 16)]:
                raise ValueError(f"missing Swift wrapper call at {pc:#x}")
            if not swift and pc not in scan.callers["objc"]:
                raise ValueError(f"missing objc call at {pc:#x}")
            results = list(scan.follow(pc, reg, 4, swift=swift))
            names = sorted({n for _, _, n in results if n})
            reasons = sorted({kind for _, kind, _ in results})
            rows.append((hex(pc), ",".join(names) or "-", ",".join(reasons)))
    with (BASE / "apps.tsv").open() as f:
        expected = next(r["dynamic_sites"] for r in csv.DictReader(f, delimiter="\t")
                        if r["app"] == "iterm2")
    if expected != f"objc-call:{len(rows)}" or len({r[0] for r in rows}) != len(rows):
        raise ValueError("dynamic call count drift")
    return rows


def write(filename, header, rows, check):
    path = HERE / filename
    data = "".join("\t".join(row) + "\n" for row in [header, *sorted(set(rows))]).encode()
    if check:
        if path.read_bytes() != data:
            raise SystemExit(f"DRIFT {filename}")
    else:
        path.write_bytes(data)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    cache = acquire.default_cache()
    acquire.check_cache(cache)
    with (BASE / "names.tsv").open() as f:
        known = {(source.split(":")[0], r["name"]) for r in csv.DictReader(f, delimiter="\t")
                 for source in r["app_sources"].split(";")}
    with open(acquire.CORPUS) as f:
        entries = json.load(f)["apps"]
    rows, reports = [], []
    for e in entries:
        print(e["id"], flush=True)
        rows.extend(scan_app(e, cache, known, reports))
    if not reports:
        raise SystemExit("missing iTerm2 report")
    write("iterm2.tsv", ("pc", "names", "evidence_or_reason"), reports, args.check)
    write("names-wrappers.tsv", ("name", "app", "image_sha256", "api_to_caller", "source"), rows, args.check)


if __name__ == "__main__":
    main()
