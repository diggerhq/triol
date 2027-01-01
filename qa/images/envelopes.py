"""B04 envelope catalogue: valid and invalid v0 images built from explicit field values.

Every case states by hand:
  verdict   "ok" or the single B04 category that must reject it (model.CATEGORY_TO_A05)
  llvm      "ok" if the envelope is well-formed Mach-O for an external reader, "malformed" if not
  mapping   result of the mapping policy on the rounded declared segments alone
            ("ok", "OVERLAP", "VA_RANGE", "WX", "LIMIT_BYTES"), or None when there is no
            segment table to round (declaration already broken)
  plan      for valid cases, the complete expected segment map (pc + every segment)

Nothing here imports kernel/image or fixtures/static.
"""

import json
import struct

from . import model

BASE = 0x1_0000_0000
P = model.PAGE
NOP = struct.pack("<I", 0xD503201F)
RET = struct.pack("<I", 0xD65F03C0)
RX, RW, R_, X_, NONE = 5, 3, 1, 4, 0


def seg(va, mem, off, fsize, maxp, initp, name=b"__SEG", cmdsize=72, nsects=0, flags=0, extra=b""):
    body = struct.pack("<II16sQQQQIIII", model.LC_SEGMENT_64, cmdsize, name, va, mem, off, fsize, maxp, initp, nsects, flags)
    return body + extra


def thread(pc, flavor=6, count=68, cmdsize=288, sp=0):
    state = bytearray(4 * 68)
    struct.pack_into("<Q", state, 31 * 8, sp)
    struct.pack_into("<Q", state, 32 * 8, pc)
    return struct.pack("<IIII", model.LC_UNIXTHREAD, cmdsize, flavor, count) + bytes(state)[: max(0, cmdsize - 16)]


def raw(cmd, size, payload=b""):
    body = struct.pack("<II", cmd, size) + payload
    return body + bytes(max(0, size - len(body)))


def image(cmds, length=None, code_at=None, ncmds=None, sizeofcmds=None, magic=model.MAGIC64,
          cpu=model.CPU_ARM64, sub=0, ftype=model.MH_EXECUTE, flags=model.MH_NOUNDEFS, reserved=0):
    blob = b"".join(cmds)
    hdr = struct.pack("<8I", magic, cpu, sub, ftype, len(cmds) if ncmds is None else ncmds,
                      len(blob) if sizeofcmds is None else sizeofcmds, flags, reserved)
    b = bytearray(hdr + blob)
    if length is not None:
        b = b[:length] + bytes(max(0, length - len(b)))
    if code_at is not None:
        b[code_at : code_at + 8] = NOP + RET
    return bytes(b)


def S(off, fsize, va, mem, initp, maxp):
    """Expected segment in plan order, as hex strings like the A05 adapter."""
    return dict(file_offset=f"{off:x}", file_size=f"{fsize:x}", va=f"{va:x}", memory_size=f"{mem:x}",
                initial=initp, maximum=maxp)


def plan(pc, *segs):
    return dict(cpu="0100000c", image_kind=2, entry_kind=5, pc=f"{pc:x}", segments=list(segs))


# Standard shape: header, TEXT (+ extras), thread; code at 0x600 (after up to 10 commands); file 0x608 bytes.
CODE = 0x600
LEN = 0x608
PC = BASE + CODE


def text(fsize=LEN, **kw):
    return seg(BASE, P, 0, fsize, RX, RX, name=b"__TEXT", **kw)


def std(*extra, pc=PC, length=LEN, **kw):
    return image([text(fsize=length if length <= P else P), *extra, thread(pc)], length=length, code_at=CODE, **kw)


def cases():
    c = []

    def ok(name, b, p, why):
        c.append(dict(name=name, bytes=b, verdict="ok", llvm="ok", mapping="ok", plan=p, why=why))

    def bad(name, b, verdict, why, llvm="ok", mapping="ok"):
        c.append(dict(name=name, bytes=b, verdict=verdict, llvm=llvm, mapping=mapping, plan=None, why=why))

    T = S(0, LEN, BASE, P, RX, RX)

    # ---------------- valid envelopes, complete expected segment maps ----------------
    ok("min-text", std(), plan(PC, T), "A04 shape: one r-x segment from file offset 0, one thread")
    ok("flags-zero", std(flags=0), plan(PC, T), "MH_NOUNDEFS is optional")
    ok("text+bss", std(seg(BASE + P, P, 0, 0, RW, RW, b"__DATA")),
       plan(PC, T, S(0, 0, BASE + P, P, RW, RW)), "adjacent zero-fill rw segment, file size 0")
    data = bytearray(std(seg(BASE + 2 * P, 2 * P, P, 0x123, RW, RW, b"__DATA"), length=P + 0x123))
    ok("partial-file-data", bytes(data),
       plan(PC, S(0, P, BASE, P, RX, RX), S(P, 0x123, BASE + 2 * P, 2 * P, RW, RW)),
       "file bytes shorter than memory and not page sized; gap page between segments")
    eight = [seg(BASE + (i + 1) * P, P, 0, 0, R_, R_, b"__S%d" % i) for i in range(6)]
    ok("eight-segments", std(seg(0x4000, P, 0, 0, NONE, NONE, b"__GUARD"), *eight),
       plan(PC, T, S(0, 0, 0x4000, P, 0, 0), *[S(0, 0, BASE + (i + 1) * P, P, 1, 1) for i in range(6)]),
       "exactly eight segments, including a no-access one at the lowest legal VA")
    big = model.MAX_MAPPED - P
    ok("64MiB-total", std(seg(BASE + P, big, 0, 0, RW, RW, b"__BIG")),
       plan(PC, T, S(0, 0, BASE + P, big, RW, RW)), "aggregate exactly 64 MiB")
    top = model.VA_LIMIT - P
    ok("ends-at-2^47", std(seg(top, P, 0, 0, RW, RW, b"__TOP")),
       plan(PC, T, S(0, 0, top, P, RW, RW)), "exclusive end exactly 2^47")
    ok("entry-last-word", image([text(), thread(BASE + LEN - 4)], length=LEN, code_at=CODE),
       plan(BASE + LEN - 4, T), "entry is the last four initialized bytes")
    ok("thread-first", image([thread(PC), text()], length=LEN, code_at=CODE), plan(PC, T),
       "command order is free")
    ok("exec-only", image([seg(BASE, P, 0, LEN, X_, X_, b"__TEXT"), thread(PC)], length=LEN, code_at=CODE),
       plan(PC, S(0, LEN, BASE, P, X_, X_)), "execute-only text is not W+X")
    ok("file-alias", std(seg(BASE + P, P, 0, LEN, R_, R_, b"__RO")),
       plan(PC, T, S(0, LEN, BASE + P, P, R_, R_)), "two segments copy the same file bytes privately")
    ok("initial-below-max", std(seg(BASE + P, P, 0, 0, RW, R_, b"__DATA")),
       plan(PC, T, S(0, 0, BASE + P, P, R_, RW)), "initial r is a strict subset of max rw")
    ok("descending-va", image([seg(BASE + P, P, 0, 0, RW, RW, b"__DATA"), text(), thread(PC)], length=LEN, code_at=CODE),
       plan(PC, S(0, 0, BASE + P, P, RW, RW), T), "segments are planned in file order")
    ok("sp-ignored", image([text(), thread(PC, sp=0xdead)], length=LEN, code_at=CODE), plan(PC, T),
       "file SP and other thread registers are not consumed")

    # ---------------- header ----------------
    bad("empty", b"", "HEADER_TRUNCATED", "zero bytes", llvm="malformed", mapping=None)
    bad("header-31", std()[:31], "HEADER_TRUNCATED", "one byte short of a header", llvm="malformed", mapping=None)
    bad("magic-32bit", std(magic=0xFEEDFACE), "MAGIC", "32-bit Mach-O magic", llvm="malformed", mapping=None)
    bad("magic-swapped", std(magic=0xCFFAEDFE), "MAGIC", "big-endian 64-bit magic", llvm="malformed", mapping=None)
    bad("magic-fat", struct.pack(">II", 0xCAFEBABE, 1) + bytes(24), "MAGIC", "fat wrapper", llvm="malformed", mapping=None)
    bad("cpu-x86_64", std(cpu=0x01000007), "CPU", "x86_64 (LLVM then reads the thread as x86 state)", llvm="malformed")
    bad("cpu-arm64e", std(sub=2), "CPU", "arm64e subtype")
    bad("cpu-arm64-caps", std(sub=0x80000000), "CPU", "subtype capability bits set")
    bad("filetype-dylib", std(ftype=6), "FILETYPE", "MH_DYLIB (LLVM wants LC_ID_DYLIB)", llvm="malformed")
    bad("filetype-object", std(ftype=1), "FILETYPE", "MH_OBJECT")
    bad("flags-pie", std(flags=0x200001), "FLAGS", "MH_PIE")
    bad("flags-dyldlink", std(flags=0x5), "FLAGS", "MH_DYLDLINK")
    bad("flags-twolevel", std(flags=0x81), "FLAGS", "MH_TWOLEVEL")
    bad("reserved", std(reserved=1), "RESERVED", "reserved header word")

    # ---------------- command counts, sizes, truncation ----------------
    bad("ncmds-1", image([text()], length=LEN, code_at=CODE), "NCMDS", "segment without thread, ncmds 1")
    ten = [seg(BASE + (i + 1) * P, P, 0, 0, R_, R_, b"__S%d" % i) for i in range(8)]
    bad("ncmds-10", std(*ten), "NCMDS", "nine segments and a thread is ten commands", mapping=None)
    bad("sizeofcmds-past-eof", std(sizeofcmds=LEN), "CMDS_PAST_EOF", "sizeofcmds runs beyond the file",
        llvm="malformed", mapping=None)
    bad("sizeofcmds-huge", std(sizeofcmds=0xFFFFFFFF), "CMDS_PAST_EOF", "sizeofcmds = u32 max",
        llvm="malformed", mapping=None)
    short = 72 + 288
    bad("ncmds-more-than-fit", std(ncmds=3), "CMD_TRUNCATED",
        "third command header would start exactly at the end of sizeofcmds", llvm="malformed", mapping=None)
    bad("cmd-header-split", image([text(), thread(PC)], length=LEN, code_at=CODE, ncmds=2, sizeofcmds=72 + 4),
        "CMD_TRUNCATED", "sizeofcmds ends four bytes into the thread command header", llvm="malformed", mapping=None)
    bad("thread-body-truncated", image([text(), thread(PC)], length=LEN, code_at=CODE, sizeofcmds=short - 8),
        "CMD_SIZE", "thread cmdsize 288 runs past sizeofcmds but not past the file; LLVM 19 does not check "
        "commands against sizeofcmds", llvm="ok", mapping=None)
    bad("file-ends-in-commands", std()[: 32 + 72 + 100], "CMDS_PAST_EOF",
        "file truncated inside the thread command", llvm="malformed", mapping=None)
    bad("cmdsize-0", image([text(), raw(model.LC_UNIXTHREAD, 0) + thread(PC)[8:]], length=LEN, code_at=CODE,
                          sizeofcmds=short), "CMD_SIZE", "cmdsize 0 (loops forever in a naive reader)",
        llvm="malformed", mapping=None)
    bad("cmdsize-4", image([text(), struct.pack("<II", 5, 4) + thread(PC)[8:]], length=LEN, code_at=CODE),
        "CMD_SIZE", "cmdsize smaller than the command header", llvm="malformed", mapping=None)
    bad("cmdsize-unaligned", image([text(), thread(PC, cmdsize=292) + bytes(4)], length=LEN, code_at=CODE),
        "CMD_ALIGN", "cmdsize 292 is not a multiple of 8", llvm="malformed", mapping=None)
    bad("trailing-command-bytes", image([text(), thread(PC) + bytes(8)], length=LEN, code_at=CODE, ncmds=2,
                                        sizeofcmds=short + 8),
        "CMDS_TRAILING", "sizeofcmds covers 8 bytes past the last command", llvm="ok", mapping=None)

    # ---------------- unsupported commands: real dynamic-image markers ----------------
    for nm, cmd, size in [("LC_MAIN", 0x80000028, 24), ("LC_LOAD_DYLINKER", 0xE, 32), ("LC_LOAD_DYLIB", 0xC, 56),
                          ("LC_UUID", 0x1B, 24), ("LC_SEGMENT", 0x1, 56), ("LC_THREAD", 0x4, 288),
                          ("LC_CODE_SIGNATURE", 0x1D, 16), ("LC_DYLD_CHAINED_FIXUPS", 0x80000034, 16)]:
        payload = b""
        if cmd == 0xE:
            payload = struct.pack("<I", 12) + b"/usr/lib/dyld\0"
        if cmd == 0xC:
            payload = struct.pack("<IIII", 24, 2, 0x10000, 0x10000) + b"/usr/lib/libSystem.B.dylib\0"
        if cmd == 0x1:
            payload = bytes(48)
        if cmd in (0x1D, 0x80000034):
            payload = struct.pack("<II", 0x200, 0)
        llvm = "malformed" if cmd == 0x4 else "ok"
        bad("cmd-" + nm, std(raw(cmd, size, payload)), "UNSUPPORTED_CMD", nm + " is outside the static profile",
            llvm=llvm)

    # ---------------- segment shape and declared file range ----------------
    bad("seg-nsects-1", std(seg(BASE + P, P, 0, 0, RW, RW, b"__DATA", cmdsize=152, nsects=1,
                                extra=struct.pack("<16s16sQQIIIIIIII", b"__data", b"__DATA", BASE + P, 0, 0,
                                                  0, 0, 0, 1, 0, 0, 0))),
        "SEG_SHAPE", "one zerofill section header")
    bad("seg-nsects-no-room", std(seg(BASE + P, P, 0, 0, RW, RW, b"__DATA", nsects=1)), "SEG_SHAPE",
        "nsects 1 in a 72-byte command", llvm="malformed")
    bad("seg-flags", std(seg(BASE + P, P, 0, 0, RW, RW, b"__DATA", flags=4)), "SEG_SHAPE", "SG_NORELOC set")
    bad("seg-cmdsize-80", std(seg(BASE + P, P, 0, 0, RW, RW, b"__DATA", cmdsize=80, extra=bytes(8))),
        "SEG_SHAPE", "72-byte segment padded to 80")
    bad("seg-file-past-eof", std(seg(BASE + P, P, 0, LEN + 1, RW, RW, b"__DATA")), "SEG_FILE_PAST_EOF",
        "file bytes end one past the file", llvm="malformed", mapping=None)
    bad("seg-fileoff-past-eof", std(seg(BASE + P, P, 2 * P, 0, RW, RW, b"__DATA")), "SEG_FILE_PAST_EOF",
        "zero-length file range placed past the end of the file", llvm="malformed", mapping=None)
    bad("seg-file-wrap", std(seg(BASE + P, P, 0xFFFFFFFFFFFFC000, 0x8000, RW, RW, b"__DATA")),
        "SEG_FILE_PAST_EOF", "fileoff + filesize wraps u64", llvm="malformed", mapping=None)

    # ---------------- alignment and rounding: declaration vs mapping ----------------
    bad("align-va", std(seg(BASE + P + 0x1000, P, 0, 0, RW, RW, b"__DATA")), "SEG_ALIGN",
        "VA on a 4 KiB boundary only; the rounded map would not overlap")
    bad("align-mem", std(seg(BASE + P, 0x1000, 0, 0, RW, RW, b"__DATA")), "SEG_ALIGN",
        "memory size 4 KiB; rounding up would be harmless")
    bad("align-fileoff", image([text(), seg(BASE + P, P, 0x1000, 0x8, RW, RW, b"__DATA"), thread(PC)],
                               length=0x2000, code_at=CODE), "SEG_ALIGN", "file offset on a 4 KiB boundary")
    bad("round-overlap-text-tail", std(seg(BASE + 0x3000, 0x1000, 0, 0, RW, RW, b"__DATA")), "SEG_ALIGN",
        "declared [base+0x3000,+0x1000) lies inside TEXT's 16 KiB page; disjoint from TEXT's file bytes, "
        "overlaps after rounding", mapping="OVERLAP")
    bad("round-overlap-pair",
        std(seg(BASE + P, 0x2000, 0, 0, RW, RW, b"__A"), seg(BASE + P + 0x2000, 0x2000, 0, 0, R_, R_, b"__B")),
        "SEG_ALIGN", "two 8 KiB halves of one 16 KiB page with different permissions", mapping="OVERLAP")
    bad("round-wx", std(seg(BASE + P, 0x1000, 0, 0, RW, RW, b"__A"), seg(BASE + P + 0x1000, 0x1000, 0, 0, X_, X_, b"__B")),
        "SEG_ALIGN", "rw and x 4 KiB neighbours would share one W+X granule", mapping="OVERLAP")
    bad("round-past-2^47", std(seg(model.VA_LIMIT - 0x1000, 0x800, 0, 0, RW, RW, b"__T")), "SEG_ALIGN",
        "unaligned VA just below 2^47; rounding stays inside, so only the declaration rule rejects it", mapping="ok")

    # ---------------- ranges ----------------
    bad("va-zero", std(seg(0, P, 0, 0, NONE, NONE, b"__PAGEZERO")), "SEG_VA_RANGE", "first page is never mapped",
        mapping="VA_RANGE")
    bad("va-past-2^47", std(seg(model.VA_LIMIT, P, 0, 0, RW, RW, b"__T")), "SEG_VA_RANGE", "starts at 2^47",
        mapping="VA_RANGE")
    bad("end-past-2^47", std(seg(model.VA_LIMIT - P, 2 * P, 0, 0, RW, RW, b"__T")), "SEG_VA_RANGE",
        "straddles 2^47", mapping="VA_RANGE")
    bad("va-wrap", std(seg(0xFFFFFFFFFFFFC000, 2 * P, 0, 0, RW, RW, b"__T")), "SEG_VA_RANGE", "va + mem wraps u64",
        mapping="VA_RANGE")
    bad("mem-zero", std(seg(BASE + P, 0, 0, 0, RW, RW, b"__T")), "SEG_EMPTY", "zero memory size")
    bad("file-gt-mem", image([seg(BASE, P, 0, P + 8, RX, RX, b"__TEXT"), thread(PC)], length=P + 8, code_at=CODE),
        "SEG_FILE_GT_MEM", "file bytes longer than the memory they go to", llvm="malformed")

    # ---------------- permissions ----------------
    bad("perm-bit8", std(seg(BASE + P, P, 0, 0, 8, 0, b"__D")), "PERM_BITS", "unknown max protection bit")
    bad("perm-init-not-subset", std(seg(BASE + P, P, 0, 0, R_, RW, b"__D")), "PERM_SUBSET", "initial rw, max r")
    bad("perm-max-wx", std(seg(BASE + P, P, 0, 0, 7, R_, b"__D")), "PERM_WX", "max rwx, initial r", mapping="WX")
    bad("perm-text-wx", image([seg(BASE, P, 0, LEN, 7, 7, b"__TEXT"), thread(PC)], length=LEN, code_at=CODE),
        "PERM_WX", "writable text", mapping="WX")

    # ---------------- overlap (aligned) and limits ----------------
    bad("overlap-same", std(seg(BASE, P, 0, 0, RW, RW, b"__D")), "OVERLAP", "identical VA range", mapping="OVERLAP")
    bad("overlap-one-page", std(seg(BASE + P, 2 * P, 0, 0, RW, RW, b"__A"), seg(BASE + 2 * P, 2 * P, 0, 0, R_, R_, b"__B")),
        "OVERLAP", "second and third pages shared by one page", mapping="OVERLAP")
    bad("overlap-contained", std(seg(BASE - P, 4 * P, 0, 0, R_, R_, b"__BIG")), "OVERLAP", "contains TEXT",
        mapping="OVERLAP")
    nine = [seg(BASE + (i + 1) * P, P, 0, 0, R_, R_, b"__S%d" % i) for i in range(7)]
    bad("nine-segments", image([text(), *nine, seg(BASE + 8 * P, P, 0, 0, R_, R_)], length=LEN), "LIMIT_SEGMENTS",
        "nine segments fill ncmds 9, the maximum, leaving no thread", mapping=None)
    bad("64MiB-plus-page", std(seg(BASE + P, model.MAX_MAPPED, 0, 0, RW, RW, b"__BIG")), "LIMIT_BYTES",
        "aggregate 64 MiB + 16 KiB", mapping="LIMIT_BYTES")
    bad("limit-huge", std(seg(BASE + P, 0x7F0000000000 - BASE - P, 0, 0, RW, RW, b"__A")), "LIMIT_BYTES",
        "one huge segment below 2^47", mapping="LIMIT_BYTES")

    # ---------------- thread / entry ----------------
    bad("thread-missing", image([text(), seg(BASE + P, P, 0, 0, RW, RW)], length=LEN, code_at=CODE),
        "THREAD_MISSING", "two segments, no entry")
    bad("thread-dup", std(thread(PC)), "THREAD_DUP", "two LC_UNIXTHREAD", llvm="malformed")
    bad("thread-flavor-1", image([text(), thread(PC, flavor=1)], length=LEN, code_at=CODE), "THREAD_SHAPE",
        "ARM_THREAD_STATE (32-bit) flavor", llvm="malformed")
    bad("thread-count-67", image([text(), thread(PC, count=67, cmdsize=288)], length=LEN, code_at=CODE),
        "THREAD_SHAPE", "count 67 in a 288-byte command", llvm="malformed")
    bad("thread-two-flavors", image([text(), thread(PC, cmdsize=296)[:288] + struct.pack("<II", 6, 0)],
                                    length=LEN, code_at=CODE), "THREAD_SHAPE", "a second (empty) flavor follows",
        llvm="malformed")
    bad("entry-unaligned", image([text(), thread(PC + 2)], length=LEN, code_at=CODE), "ENTRY", "pc % 4 == 2")
    bad("entry-in-header", image([text(), thread(BASE + 0x20)], length=LEN, code_at=CODE), "ENTRY",
        "pc points into the load commands")
    bad("entry-last-plus-4", image([text(), thread(BASE + LEN)], length=LEN, code_at=CODE), "ENTRY",
        "pc at the first zero-fill byte")
    bad("entry-zero-fill", image([text(), thread(BASE + 0x1000)], length=LEN, code_at=CODE), "ENTRY",
        "pc inside the segment's memory but in zero fill, well past the file bytes")
    bad("entry-straddles", image([text(fsize=LEN - 2), thread(BASE + LEN - 4)], length=LEN, code_at=CODE), "ENTRY",
        "only two initialized bytes at pc")
    bad("entry-in-rw", std(seg(BASE + P, P, 0, LEN, RW, RW, b"__D"), pc=BASE + P + CODE), "ENTRY",
        "pc in initialized but non-executable bytes")
    bad("entry-max-x-only", image([seg(BASE, P, 0, LEN, RX, R_, b"__TEXT"), thread(PC)], length=LEN, code_at=CODE),
        "ENTRY", "segment may become executable but is not initially")
    bad("entry-unmapped", image([text(), thread(BASE - 4)], length=LEN, code_at=CODE), "ENTRY",
        "pc below every segment")
    return c


def check_cases():
    """The hand-stated expectations must be self-consistent with the model (catches typos in
    either). Returns a list of discrepancies."""
    out = []
    for k in cases():
        j = model.judge(k["bytes"])
        v = model.verdict(j)
        if v != k["verdict"]:
            out.append(f"{k['name']}: model {v} ({j['detail']}), stated {k['verdict']}")
        if k["plan"] is not None and (j["plan"] is None or model.plan_json(j["plan"]) != k["plan"]):
            out.append(f"{k['name']}: model plan differs from stated plan")
        m = mapping_only(k["bytes"])
        if m != k["mapping"]:
            out.append(f"{k['name']}: mapping {m}, stated {k['mapping']}")
    return out


def mapping_only(b):
    """Mapping policy on rounded declared segments, ignoring every declaration rule except
    being able to find the segment commands."""
    try:
        _, cmds, _ = model.declaration(b)
    except model.Reject:
        return None
    segs = []
    for cmd, body in cmds:
        if cmd == model.LC_SEGMENT_64 and len(body) >= 72:
            va, mem = struct.unpack_from("<QQ", body, 24)
            maxp, initp = struct.unpack_from("<II", body, 56)
            segs.append(dict(va=va, memory_size=mem, file_offset=0, file_size=0, maximum=maxp, initial=initp))
    if len(segs) > model.MAX_SEGMENTS:
        return None
    for s in segs:
        lo = s["va"] // P * P
        hi = -(-(s["va"] + s["memory_size"]) // P) * P
        if lo < P or hi > model.VA_LIMIT:
            return "VA_RANGE"
        if s["maximum"] & 6 == 6:
            return "WX"
    if sum(-(-(s["va"] + s["memory_size"]) // P) * P - s["va"] // P * P for s in segs) > model.MAX_MAPPED:
        return "LIMIT_BYTES"
    try:
        model.page_map(segs)
    except model.Reject:
        return "OVERLAP"
    return "ok"


VECTORS = __file__.rsplit("/", 1)[0] + "/vectors.json"


def vectors_json():
    out = dict(v=0, page=P, note="Generated by `python3 -m images.envelopes` from envelopes.py. "
               "verdict: B04 category or ok; a05_allowed: A05 error names a correct parser may return; "
               "llvm: observed LLVM 19 declaration verdict; mapping: mapping policy on rounded declared segments.",
               cases=[])
    for c in cases():
        out["cases"].append(dict(name=c["name"], why=c["why"], size=len(c["bytes"]),
                                 sha256=__import__("hashlib").sha256(c["bytes"]).hexdigest(), hex=c["bytes"].hex(),
                                 verdict=c["verdict"],
                                 a05_allowed=sorted(model.CATEGORY_TO_A05.get(c["verdict"], [])),
                                 llvm=c["llvm"], mapping=c["mapping"], plan=c["plan"]))
    return json.dumps(out, indent=1, sort_keys=True) + "\n"


if __name__ == "__main__":
    import sys

    text_ = vectors_json()
    if "--check" in sys.argv:
        with open(VECTORS) as f:
            sys.exit(0 if f.read() == text_ else "vectors.json is stale: run python3 -m images.envelopes")
    with open(VECTORS, "w") as f:
        f.write(text_)
