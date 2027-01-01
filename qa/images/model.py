"""B04 independent model of the v0 image contract.

Written from docs/contracts.md and the "v0 input contract" section of
kernel/image/README.md, not from kernel/image/src. Two layers are judged apart:

* declaration: is the file a well-formed thin 64-bit Mach-O as declared (header
  present, commands inside sizeofcmds, cmdsize sane, segment file bytes inside the
  file)? An external reader (LLVM) judges the same layer in inspect_llvm.py.
* policy: does the declared image fit the v0 static profile and the mapping rules
  (16 KiB granules, W^X, overlap after rounding, 2^47, 64 MiB, one entry)?

`judge(bytes)` returns a dict: {"declaration": "ok"|category, "policy": "ok"|category,
"plan": {...} or None, "map": [...] or None}. Categories are B04's own names;
CATEGORY_TO_A05 lists which A05 error names are acceptable for each.
"""

import struct

PAGE = 0x4000
VA_LIMIT = 1 << 47
MAX_SEGMENTS = 8
MAX_MAPPED = 64 << 20
MAGIC64 = 0xFEEDFACF
CPU_ARM64 = 0x0100000C
MH_EXECUTE = 2
MH_NOUNDEFS = 1
LC_SEGMENT_64 = 0x19
LC_UNIXTHREAD = 0x5
ARM_THREAD_STATE64 = 6
ARM_THREAD_STATE64_COUNT = 68
SEG_CMD_SIZE = 72
THREAD_CMD_SIZE = 16 + 4 * ARM_THREAD_STATE64_COUNT  # 288
PC_IN_STATE = 32 * 8  # x0..x28, fp, lr, sp precede pc
R, W, X = 1, 2, 4
U64 = (1 << 64) - 1

# B04 category -> A05 error names that a correct parser may return for it.
CATEGORY_TO_A05 = {
    "HEADER_TRUNCATED": {"Truncated"},
    "MAGIC": {"Magic"},
    "CPU": {"Cpu"},
    "FILETYPE": {"Header"},
    "FLAGS": {"Header"},
    "RESERVED": {"Header"},
    "NCMDS": {"Commands"},
    "CMDS_PAST_EOF": {"Truncated", "Overflow"},
    "CMD_TRUNCATED": {"Truncated", "Commands"},
    "CMD_SIZE": {"Commands"},
    "CMD_ALIGN": {"Commands"},
    "CMDS_TRAILING": {"Commands"},
    "UNSUPPORTED_CMD": {"UnsupportedCommand"},
    "SEG_SHAPE": {"UnsupportedSegment"},
    "SEG_FILE_PAST_EOF": {"Range", "Overflow"},
    "SEG_ALIGN": {"Alignment"},
    "SEG_VA_RANGE": {"Range", "Overflow"},
    "SEG_EMPTY": {"Range"},
    "SEG_FILE_GT_MEM": {"Range"},
    "PERM_BITS": {"Permissions"},
    "PERM_SUBSET": {"Permissions"},
    "PERM_WX": {"Permissions"},
    "OVERLAP": {"Overlap"},
    "LIMIT_SEGMENTS": {"Limit", "Commands"},
    "LIMIT_BYTES": {"Limit", "Overflow"},
    "THREAD_SHAPE": {"Thread"},
    "THREAD_DUP": {"Thread"},
    "THREAD_MISSING": {"Thread", "Commands"},
    "ENTRY": {"Entry"},
}


class Reject(Exception):
    def __init__(self, layer, category, detail=""):
        super().__init__(f"{layer}:{category} {detail}")
        self.layer, self.category, self.detail = layer, category, detail


def _u32(b, at):
    return struct.unpack_from("<I", b, at)[0]


def _u64(b, at):
    return struct.unpack_from("<Q", b, at)[0]


def declaration(b):
    """Split the file into its declared parts. Only structural (well-formedness) checks."""
    if len(b) < 32:
        raise Reject("declaration", "HEADER_TRUNCATED")
    hdr = struct.unpack_from("<8I", b, 0)
    if hdr[0] != MAGIC64:
        raise Reject("declaration", "MAGIC", hex(hdr[0]))
    ncmds, sizeofcmds = hdr[4], hdr[5]
    if 32 + sizeofcmds > len(b):
        raise Reject("declaration", "CMDS_PAST_EOF")
    region = b[32 : 32 + sizeofcmds]
    cmds, pos = [], 0
    for i in range(ncmds):
        if pos + 8 > len(region):
            raise Reject("declaration", "CMD_TRUNCATED", f"command {i} header at {pos}")
        cmd, size = _u32(region, pos), _u32(region, pos + 4)
        if size < 8 or pos + size > len(region):
            raise Reject("declaration", "CMD_SIZE", f"command {i} cmdsize {size}")
        if size % 8:
            raise Reject("declaration", "CMD_ALIGN", f"command {i} cmdsize {size}")
        body = region[pos : pos + size]
        if cmd == LC_SEGMENT_64 and size >= SEG_CMD_SIZE:
            fileoff, filesize = _u64(body, 40), _u64(body, 48)
            if fileoff + filesize > len(b):  # Python ints: no wrap
                raise Reject("declaration", "SEG_FILE_PAST_EOF", f"command {i}")
        cmds.append((cmd, body))
        pos += size
    if pos != len(region):
        raise Reject("declaration", "CMDS_TRAILING", f"{len(region) - pos} bytes")
    return hdr, cmds, 32 + sizeofcmds


def policy(b, hdr, cmds, cmds_end):
    """The v0 static-profile rules on already well-formed declarations."""
    _, cpu, sub, ftype, ncmds, _, flags, reserved = hdr
    if cpu != CPU_ARM64 or sub != 0:
        raise Reject("policy", "CPU")
    if ftype != MH_EXECUTE:
        raise Reject("policy", "FILETYPE")
    if flags & ~MH_NOUNDEFS:
        raise Reject("policy", "FLAGS", hex(flags))
    if reserved:
        raise Reject("policy", "RESERVED")
    if not 2 <= ncmds <= MAX_SEGMENTS + 1:
        raise Reject("policy", "NCMDS", str(ncmds))
    segs, pc = [], None
    for cmd, body in cmds:
        if cmd == LC_SEGMENT_64:
            if len(body) != SEG_CMD_SIZE or _u32(body, 64) or _u32(body, 68):
                raise Reject("policy", "SEG_SHAPE")
            s = dict(
                va=_u64(body, 24),
                memory_size=_u64(body, 32),
                file_offset=_u64(body, 40),
                file_size=_u64(body, 48),
                maximum=_u32(body, 56),
                initial=_u32(body, 60),
            )
            if s["va"] % PAGE or s["memory_size"] % PAGE or s["file_offset"] % PAGE:
                raise Reject("policy", "SEG_ALIGN")
            if s["memory_size"] == 0:
                raise Reject("policy", "SEG_EMPTY")
            if s["va"] < PAGE or s["va"] + s["memory_size"] > VA_LIMIT:
                raise Reject("policy", "SEG_VA_RANGE")
            if s["file_size"] > s["memory_size"]:
                raise Reject("policy", "SEG_FILE_GT_MEM")
            if s["maximum"] & ~7 or s["initial"] & ~7:
                raise Reject("policy", "PERM_BITS")
            if s["initial"] & ~s["maximum"]:
                raise Reject("policy", "PERM_SUBSET")
            if s["maximum"] & (W | X) == W | X:
                raise Reject("policy", "PERM_WX")
            segs.append(s)
            if len(segs) > MAX_SEGMENTS:
                raise Reject("policy", "LIMIT_SEGMENTS")
            if sum(x["memory_size"] for x in segs) > MAX_MAPPED:
                raise Reject("policy", "LIMIT_BYTES")
        elif cmd == LC_UNIXTHREAD:
            if pc is not None:
                raise Reject("policy", "THREAD_DUP")
            if (
                len(body) != THREAD_CMD_SIZE
                or _u32(body, 8) != ARM_THREAD_STATE64
                or _u32(body, 12) != ARM_THREAD_STATE64_COUNT
            ):
                raise Reject("policy", "THREAD_SHAPE")
            pc = _u64(body, 16 + PC_IN_STATE)
        else:
            raise Reject("policy", "UNSUPPORTED_CMD", hex(cmd))
    if pc is None:
        raise Reject("policy", "THREAD_MISSING")
    pages = page_map(segs)  # raises OVERLAP
    if not entry_ok(pc, segs, cmds_end):
        raise Reject("policy", "ENTRY", hex(pc))
    return dict(pc=pc, segments=segs), pages


def entry_ok(pc, segs, cmds_end):
    if pc % 4:
        return False
    for s in segs:
        off = pc - s["va"]
        if s["initial"] & X and 0 <= off and off + 4 <= s["file_size"]:
            if s["file_offset"] + off >= cmds_end:
                return True
    return False


def page_map(segs):
    """Mapping policy, independent of the declaration rules: round every segment out to
    16 KiB granules and describe each page. Any page claimed twice is an overlap, even
    when the unrounded declarations are disjoint."""
    pages = {}
    for i, s in enumerate(segs):
        lo = s["va"] // PAGE * PAGE
        hi = -(-(s["va"] + s["memory_size"]) // PAGE) * PAGE
        for va in range(lo, hi, PAGE):
            if va in pages:
                raise Reject("policy", "OVERLAP", f"page {va:#x} in segments {pages[va]['segment']} and {i}")
            in_file = max(0, min(s["va"] + s["file_size"], va + PAGE) - max(s["va"], va))
            pages[va] = dict(
                segment=i,
                va=va,
                file_offset=s["file_offset"] + (va - s["va"]) if in_file else None,
                file_bytes=in_file,
                zero_bytes=PAGE - in_file,
                initial=s["initial"],
                maximum=s["maximum"],
            )
    return [pages[k] for k in sorted(pages)]


def judge(b):
    out = dict(declaration="ok", policy=None, plan=None, map=None, detail="")
    try:
        hdr, cmds, end = declaration(b)
    except Reject as r:
        out.update(declaration=r.category, detail=r.detail)
        return out
    try:
        plan, pages = policy(b, hdr, cmds, end)
    except Reject as r:
        out.update(policy=r.category, detail=r.detail)
        return out
    out.update(policy="ok", plan=plan, map=pages)
    return out


def verdict(j):
    """Single accept/reject category for comparison with A05."""
    if j["declaration"] != "ok":
        return j["declaration"]
    return j["policy"]


def plan_json(plan):
    """The A05 adapter's plan shape (kernel/image/README.md)."""
    return dict(
        cpu=f"{CPU_ARM64:08x}",
        image_kind=MH_EXECUTE,
        entry_kind=LC_UNIXTHREAD,
        pc=f"{plan['pc']:x}",
        segments=[
            dict(
                file_offset=f"{s['file_offset']:x}",
                file_size=f"{s['file_size']:x}",
                va=f"{s['va']:x}",
                memory_size=f"{s['memory_size']:x}",
                initial=s["initial"],
                maximum=s["maximum"],
            )
            for s in plan["segments"]
        ],
    )
