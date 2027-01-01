#!/usr/bin/env python3
"""Independent v0 SegmentPlan vectors for kernel/image (ticket A05).

Builds synthetic thin arm64 Mach-O inputs from field values written here,
independently of the Rust parser and its inline test helper. Expected
results are stated by hand from the v0 contract in ../README.md; they are
never produced by running the parser.

    python3 gen.py          # rewrite v0.json and v0.txt
    python3 gen.py --check  # fail if the checked-in files are stale

Original code, no external sources. Field layouts: public Mach-O
structure facts (mach_header_64, segment_command_64, thread_command,
arm_thread_state64) as listed in ../README.md.
"""
import json
import pathlib
import struct
import sys

PAGE = 0x4000
TOP = 1 << 47
BASE = 0x1_0000_0000
MAGIC, ARM64, EXECUTE = 0xFEEDFACF, 0x0100000C, 2
LC_SEGMENT_64, LC_UNIXTHREAD = 0x19, 5
NOP, RET = 0xD503201F, 0xD65F03C0
HERE = pathlib.Path(__file__).resolve().parent


def seg(va, memsz, fileoff=0, filesz=0, maxp=5, initp=None, nsects=0, flags=0, name=b"__SEG"):
    initp = maxp if initp is None else initp
    return struct.pack("<II16sQQQQIIII", LC_SEGMENT_64, 72, name, va, memsz,
                       fileoff, filesz, maxp, initp, nsects, flags)


def thread(pc, flavor=6, count=68, words=68):
    state = bytearray(4 * words)
    # x0-x28, fp, lr, sp, pc: pc is the 33rd 64-bit word.
    if len(state) >= 33 * 8:
        struct.pack_into("<Q", state, 32 * 8, pc)
        struct.pack_into("<Q", state, 31 * 8, 0xDEAD_BEEF_0000)  # hostile SP, must be ignored
    return struct.pack("<IIII", LC_UNIXTHREAD, 16 + len(state), flavor, count) + bytes(state)


def raw_cmd(tag, body=b""):
    body = body + bytes(-(8 + len(body)) % 8)
    return struct.pack("<II", tag, 8 + len(body)) + body


def image(cmds, size, code_at=None, code=(NOP, RET), cpu=ARM64, sub=0, kind=EXECUTE,
          flags=1, reserved=0, ncmds=None, sizeofcmds=None, magic=MAGIC):
    blob = b"".join(cmds)
    hdr = struct.pack("<IIIIIIII", magic, cpu, sub, kind,
                      len(cmds) if ncmds is None else ncmds,
                      len(blob) if sizeofcmds is None else sizeofcmds, flags, reserved)
    out = bytearray(size)
    out[:32 + len(blob)] = (hdr + blob)[:size]
    if code_at is not None:
        for i, w in enumerate(code):
            if code_at + 4 * i + 4 <= size:
                struct.pack_into("<I", out, code_at + 4 * i, w)
    return bytes(out)


CODE = 0x400          # file offset of the entry instruction, past the largest command list
FILE = 0x408          # two instructions
PC = BASE + CODE


def std(**kw):
    """Text RX mapping the file from offset 0, plus a zero-fill RW page."""
    text = kw.pop("text", seg(BASE, PAGE, 0, FILE, 5, name=b"__TEXT"))
    data = kw.pop("data", seg(BASE + PAGE, PAGE, 0, 0, 3, name=b"__DATA"))
    pc = kw.pop("pc", PC)
    extra = kw.pop("extra", [])
    th = kw.pop("thread", thread(pc))
    size = kw.pop("size", FILE)
    return image([text, data, th] + extra, size, code_at=CODE, **kw)


def ok(pc, *segs):
    return {"ok": {"cpu": "%08x" % ARM64, "image_kind": EXECUTE, "entry_kind": LC_UNIXTHREAD,
                   "pc": "%x" % pc,
                   "segments": [{"file_offset": "%x" % s[0], "file_size": "%x" % s[1],
                                 "va": "%x" % s[2], "memory_size": "%x" % s[3],
                                 "initial": s[4], "maximum": s[5]} for s in segs]}}


def err(name, cmd=None):
    return {"err": name} if cmd is None else {"err": name, "cmd": "%x" % cmd}


STD_OK = ok(PC, (0, FILE, BASE, PAGE, 5, 5), (0, 0, BASE + PAGE, PAGE, 3, 3))


def vectors():
    v = []
    add = lambda name, data, exp, why: v.append((name, data, exp, why))

    # ---- positive
    add("ok_text_zerofill", std(), STD_OK, "minimal RX text plus adjacent zero-fill RW page")
    add("ok_three_segments",
        image([seg(BASE, PAGE, 0, 0x100, 1, name=b"__RO"),
               seg(BASE + PAGE, PAGE, PAGE, 8, 5, name=b"__TEXT"),
               seg(BASE + 4 * PAGE, 2 * PAGE, 0, 0, 3, 1, name=b"__BSS"),
               thread(BASE + PAGE)], PAGE + 8, code_at=PAGE),
        ok(BASE + PAGE, (0, 0x100, BASE, PAGE, 1, 1), (PAGE, 8, BASE + PAGE, PAGE, 5, 5),
           (0, 0, BASE + 4 * PAGE, 2 * PAGE, 1, 3)),
        "read-only, text at file offset 16 KiB, gap, RW max with R initial")
    add("ok_va_end_at_2_47", std(data=seg(TOP - PAGE, PAGE, 0, 0, 3)),
        ok(PC, (0, FILE, BASE, PAGE, 5, 5), (0, 0, TOP - PAGE, PAGE, 3, 3)),
        "exclusive VA bound exactly 2^47")
    add("ok_va_lowest_page", std(data=seg(PAGE, PAGE, 0, 0, 3)),
        ok(PC, (0, FILE, BASE, PAGE, 5, 5), (0, 0, PAGE, PAGE, 3, 3)), "lowest VA 16 KiB")
    add("ok_mapped_exactly_64mib", std(data=seg(BASE + PAGE, 64 * 2**20 - PAGE, 0, 0, 3)),
        ok(PC, (0, FILE, BASE, PAGE, 5, 5), (0, 0, BASE + PAGE, 64 * 2**20 - PAGE, 3, 3)),
        "aggregate mapping exactly at the 64 MiB limit")
    add("ok_execute_only", std(text=seg(BASE, PAGE, 0, FILE, 4)),
        ok(PC, (0, FILE, BASE, PAGE, 4, 4), (0, 0, BASE + PAGE, PAGE, 3, 3)),
        "X without R is a permitted subset")
    add("ok_entry_last_instruction", std(pc=BASE + FILE - 4),
        ok(BASE + FILE - 4, (0, FILE, BASE, PAGE, 5, 5), (0, 0, BASE + PAGE, PAGE, 3, 3)),
        "entry is the last four initialized bytes")
    add("ok_no_flags", std(flags=0), STD_OK, "MH_NOUNDEFS is optional")
    eight = [seg(BASE + i * PAGE, PAGE, 0, FILE if i == 0 else 0, 5 if i == 0 else 1) for i in range(8)]
    add("ok_eight_segments", image(eight + [thread(PC)], FILE, code_at=CODE),
        ok(PC, (0, FILE, BASE, PAGE, 5, 5), *[(0, 0, BASE + i * PAGE, PAGE, 1, 1) for i in range(1, 8)]),
        "maximum segment count")
    add("ok_thread_first", image([thread(PC), seg(BASE, PAGE, 0, FILE, 5)], FILE, code_at=CODE),
        ok(PC, (0, FILE, BASE, PAGE, 5, 5)), "thread before the only segment")

    # ---- truncated
    base = std()
    add("trunc_empty", b"", err("Truncated"), "empty input")
    add("trunc_header", base[:31], err("Truncated"), "header one byte short")
    add("trunc_commands", base[:32 + 72], err("Truncated"), "file ends inside load commands")
    add("trunc_code", base[:FILE - 1], err("Range"), "segment file range extends past EOF")
    add("trunc_sizeofcmds_short", std(sizeofcmds=72 * 2 + 288 - 8), err("Commands"),
        "sizeofcmds cuts the last command")

    # ---- overflow / integer limits
    add("ovf_sizeofcmds_max", std(sizeofcmds=0xFFFFFFFF), err("Truncated"), "sizeofcmds = u32::MAX")
    add("ovf_ncmds_max", std(ncmds=0xFFFFFFFF), err("Commands"), "ncmds = u32::MAX")
    add("ovf_cmdsize_max", std(thread=struct.pack("<II", 5, 0xFFFFFFF8) + thread(PC)[8:]),
        err("Commands"), "cmdsize far beyond the command area")
    add("ovf_va_plus_size", std(data=seg(0xFFFFFFFFFFFFC000, PAGE, 0, 0, 3)), err("Overflow"),
        "largest aligned VA plus one page wraps")
    add("ovf_memsize", std(data=seg(BASE + PAGE, 0xFFFFFFFFFFFFC000, 0, 0, 3)), err("Overflow"),
        "memory size wraps VA sum")
    add("ovf_fileoff_plus_size", std(data=seg(BASE + PAGE, PAGE, 0xFFFFFFFFFFFFC000, PAGE, 3)),
        err("Overflow"), "file offset plus size wraps")
    add("ovf_mapped_total", std(data=seg(BASE + PAGE, 64 * 2**20, 0, 0, 3)), err("Limit"),
        "aggregate mapping one page over 64 MiB")
    add("ovf_va_past_2_47", std(data=seg(TOP, PAGE, 0, 0, 3)), err("Range"), "VA at 2^47")

    # ---- CPU / header
    add("cpu_x86_64", std(cpu=0x01000007), err("Cpu"), "x86_64")
    add("cpu_arm64_32", std(cpu=0x0200000C), err("Cpu"), "arm64_32")
    add("cpu_arm", std(cpu=12), err("Cpu"), "32-bit arm")
    add("cpu_arm64e", std(sub=2), err("Cpu"), "arm64e subtype")
    add("cpu_subtype_caps", std(sub=0x80000000), err("Cpu"), "capability bit in subtype")
    add("magic_fat", std(magic=0xCAFEBABE), err("Magic"), "universal header")
    add("magic_big_endian", std(magic=0xCFFAEDFE), err("Magic"), "byte-swapped magic")
    add("magic_32bit", std(magic=0xFEEDFACE), err("Magic"), "32-bit Mach-O")
    add("header_reserved", std(reserved=1), err("Header"), "reserved word nonzero")

    # ---- dynamic inputs
    add("dyn_flag_dyldlink", std(flags=5), err("Header"), "MH_DYLDLINK")
    add("dyn_flag_pie", std(flags=0x200001), err("Header"), "MH_PIE")
    add("dyn_flag_twolevel", std(flags=0x81), err("Header"), "MH_TWOLEVEL")
    for kind, n in [(1, "object"), (6, "dylib"), (7, "dylinker"), (8, "bundle")]:
        add("dyn_filetype_" + n, std(kind=kind), err("Header"), "filetype " + n)
    for tag, n in [(0xE, "load_dylinker"), (0xC, "load_dylib"), (0x80000018, "load_weak_dylib"),
                   (0x80000022, "dyld_info_only"), (0x80000028, "main"), (0x1D, "code_signature"),
                   (0x2, "symtab")]:
        add("dyn_cmd_" + n, std(extra=[raw_cmd(tag, b"/usr/lib/dyld\0")]),
            err("UnsupportedCommand", tag), "static profile rejects " + n)

    # ---- unknown commands
    add("unknown_required_command", std(extra=[raw_cmd(0x800000FF)]),
        err("UnsupportedCommand", 0x800000FF), "unknown command with LC_REQ_DYLD bit")
    add("unknown_optional_command", std(extra=[raw_cmd(0xFF)]),
        err("UnsupportedCommand", 0xFF), "unknown command, not marked required; still rejected in v0")
    add("segment_32bit", std(extra=[raw_cmd(1, bytes(48))]), err("UnsupportedCommand", 1), "LC_SEGMENT")

    # ---- overlapping pages
    add("overlap_identical", std(data=seg(BASE, PAGE, 0, 0, 3)), err("Overlap"), "same page twice")
    add("overlap_partial", std(data=seg(BASE - PAGE, 2 * PAGE, 0, 0, 3)), err("Overlap"),
        "second segment's last page is the text page")
    add("overlap_contains", std(data=seg(BASE - PAGE, 3 * PAGE, 0, 0, 3)), err("Overlap"),
        "second segment contains the first")
    add("overlap_adjacent_below_ok", std(data=seg(BASE - PAGE, PAGE, 0, 0, 3)),
        ok(PC, (0, FILE, BASE, PAGE, 5, 5), (0, 0, BASE - PAGE, PAGE, 3, 3)), "control: adjacent is fine")

    # ---- permissions
    add("wx_maximum", std(text=seg(BASE, PAGE, 0, FILE, 7, 5)), err("Permissions"), "max RWX, initial RX")
    add("wx_initial", std(text=seg(BASE, PAGE, 0, FILE, 7)), err("Permissions"), "initial RWX")
    add("wx_data", std(data=seg(BASE + PAGE, PAGE, 0, 0, 6)), err("Permissions"), "WX data without R")
    add("perm_not_subset", std(data=seg(BASE + PAGE, PAGE, 0, 0, 1, 3)), err("Permissions"),
        "initial RW above maximum R")
    add("perm_high_bits", std(data=seg(BASE + PAGE, PAGE, 0, 0, 0x13, 3)), err("Permissions"),
        "undefined protection bit")

    # ---- entry
    add("entry_nonexec", std(text=seg(BASE, PAGE, 0, FILE, 1)), err("Entry"), "entry in read-only segment")
    add("entry_initial_not_exec", std(text=seg(BASE, PAGE, 0, FILE, 5, 1)), err("Entry"),
        "X only in maximum protection")
    add("entry_zerofill", std(pc=BASE + PAGE), err("Entry"), "entry in zero-fill page")
    add("entry_past_file", std(pc=BASE + FILE), err("Entry"), "entry in zero-filled tail of text")
    add("entry_partial", std(pc=BASE + FILE - 2), err("Entry"), "entry unaligned near end")
    add("entry_straddles_file_end", std(text=seg(BASE, PAGE, 0, FILE - 2, 5), size=FILE - 2, pc=BASE + FILE - 4),
        err("Entry"), "aligned pc with only two initialized bytes left")
    add("entry_unaligned", std(pc=PC + 1), err("Entry"), "pc not 4-aligned")
    add("entry_in_header", std(pc=BASE), err("Entry"), "pc at file offset 0")
    add("entry_in_commands", std(pc=BASE + 32 + 72 * 2 + 288 - 4), err("Entry"),
        "last word of load commands")
    add("entry_unmapped", std(pc=BASE - PAGE), err("Entry"), "pc below every segment")
    add("entry_max", std(pc=0xFFFFFFFFFFFFFFFC), err("Entry"), "pc near u64::MAX")

    # ---- file larger than memory / ranges
    add("file_larger_than_memory", std(text=seg(BASE, PAGE, 0, PAGE + 4, 5), size=PAGE + 4),
        err("Range"), "file size one instruction over memory size")
    add("file_beyond_eof", std(data=seg(BASE + PAGE, PAGE, PAGE, 4, 3)), err("Range"),
        "aligned file range starts past EOF")
    add("va_zero_page", std(data=seg(0, PAGE, 0, 0, 3)), err("Range"), "VA below 16 KiB")
    add("memsize_zero", std(data=seg(BASE + PAGE, 0, 0, 0, 3)), err("Range"), "empty segment")
    add("align_va", std(data=seg(BASE + PAGE + 0x1000, PAGE, 0, 0, 3)), err("Alignment"), "4 KiB-aligned VA")
    add("align_memsize", std(data=seg(BASE + PAGE, 0x1000, 0, 0, 3)), err("Alignment"), "4 KiB size")
    add("align_fileoff", std(data=seg(BASE + PAGE, PAGE, 0x1000, 0, 3)), err("Alignment"), "4 KiB offset")

    # ---- command structure
    add("seg_sections", std(data=seg(BASE + PAGE, PAGE, 0, 0, 3, nsects=1)), err("UnsupportedSegment"), "nsects 1")
    add("seg_flags", std(data=seg(BASE + PAGE, PAGE, 0, 0, 3, flags=4)), err("UnsupportedSegment"), "SG_NORELOC")
    add("seg_long", std(data=seg(BASE + PAGE, PAGE, 0, 0, 3)[:4] + struct.pack("<I", 80)
                     + seg(BASE + PAGE, PAGE, 0, 0, 3)[8:] + bytes(8)),
        err("UnsupportedSegment"), "segment cmdsize 80")
    add("thread_twice", std(extra=[thread(PC)]), err("Thread"), "two LC_UNIXTHREAD")
    add("thread_missing", image([seg(BASE, PAGE, 0, FILE, 5), seg(BASE + PAGE, PAGE, 0, 0, 3)], FILE, code_at=CODE),
        err("Thread"), "no entry command")
    add("thread_flavor", std(thread=thread(PC, flavor=1)), err("Thread"), "ARM_THREAD_STATE (32-bit)")
    add("thread_count", std(thread=thread(PC, count=66)), err("Thread"), "count disagrees with size")
    add("thread_short", std(thread=thread(PC, count=66, words=66)), err("Thread"), "state too short")
    add("ncmds_one", image([seg(BASE, PAGE, 0, FILE, 5)], FILE, code_at=CODE), err("Commands"), "single command")
    nine = [seg(BASE + i * PAGE, PAGE, 0, 0, 1) for i in range(9)]
    add("segments_nine_no_thread", image(nine, FILE), err("Limit"), "nine segments")
    add("ncmds_ten", image(nine + [thread(PC)], FILE), err("Commands"), "ten commands")
    add("cmdsize_unaligned", std(extra=[struct.pack("<II", 0xFF, 12) + bytes(4)]), err("Commands"),
        "cmdsize not a multiple of 8")
    add("cmdsize_tiny", std(extra=[struct.pack("<II", 0xFF, 0)]), err("Commands"), "cmdsize 0")
    add("trailing_command_bytes", std(sizeofcmds=72 * 2 + 288 + 8, size=FILE), err("Commands"),
        "sizeofcmds larger than the commands it counts")
    return v


def render(v):
    js = {"v": 0, "profile": "tirol-static-v0", "page_size": PAGE,
          "generator": "kernel/image/vectors/gen.py",
          "note": "input is lower-case hex; addresses and offsets lower-case hex; protections are RWX bits",
          "vectors": [{"name": n, "why": w, "input": d.hex(), "expect": e} for n, d, e, w in v]}
    lines = ["# v0 A05 vectors; generated by gen.py from the same data as v0.json. Do not edit."]
    for n, d, e, _ in v:
        if "ok" in e:
            p = e["ok"]
            segs = " ".join("%s:%s:%s:%s:%x:%x" % (s["file_offset"], s["file_size"], s["va"],
                                                  s["memory_size"], s["initial"], s["maximum"])
                            for s in p["segments"])
            res = "ok %s %s" % (p["pc"], segs)
        else:
            res = "err " + e["err"] + (" " + e["cmd"] if "cmd" in e else "")
        lines.append("%s %s %s" % (n, d.hex() or "-", res))
    return json.dumps(js, indent=1) + "\n", "\n".join(lines) + "\n"


def main():
    v = vectors()
    names = [n for n, *_ in v]
    assert len(names) == len(set(names)), "duplicate vector names"
    out = dict(zip(["v0.json", "v0.txt"], render(v)))
    if "--check" in sys.argv:
        stale = [f for f, t in out.items() if (HERE / f).read_text() != t]
        if stale:
            sys.exit("stale: " + ", ".join(stale) + " (run gen.py)")
        print("vectors up to date: %d" % len(v))
        return
    for f, t in out.items():
        (HERE / f).write_text(t)
    print("wrote %d vectors" % len(v))


if __name__ == "__main__":
    main()
