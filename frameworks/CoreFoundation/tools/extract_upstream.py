"""Extract CF ABI facts from the pinned upstream source.

Reads only the checkout given on the command line (data, never executed).
Prints a JSON document; `check` mode compares it with vectors/upstream-facts.json.
"""
import json
import re
import sys

CF = "Sources/CoreFoundation"


def read(root, rel):
    with open(f"{root}/{CF}/{rel}", encoding="utf-8") as fh:
        return fh.read()


def one(pattern, text, what):
    m = re.findall(pattern, text, re.M)
    if len(m) != 1:
        raise SystemExit(f"extract: {what}: expected 1 match, got {len(m)}")
    return m[0]


def runtime_ids(root):
    text = read(root, "internalInclude/CFRuntime_Internal.h")
    ids = {}
    for name, val in re.findall(r"^\s*_kCFRuntimeID(\w+)\s*=\s*(\d+)\s*,", text, re.M):
        if name in ids:
            raise SystemExit(f"extract: duplicate runtime id {name}")
        ids[name] = int(val)
    if len(set(ids.values())) != len(ids):
        raise SystemExit("extract: runtime id values not unique")
    return ids


def string_bits(root):
    text = read(root, "CFString.c")
    m = re.search(r"// These are bit numbers - do not use them as masks(.*?)\};", text, re.S)
    if not m:
        raise SystemExit("extract: CFString bit-number enum not found")
    bits = {k: int(v) for k, v in re.findall(r"(__kCF\w+)\s*=\s*(\d+)", m.group(1))}
    m = re.search(r"// These are values in bit numbers 5 & 6(.*?)\}", text, re.S)
    if not m:
        raise SystemExit("extract: inline-contents enum not found")
    inline = {k: int(v) for k, v in re.findall(r"(__kCF\w+)\s*=\s*(\d+)", m.group(1))}
    get = one(r"__CFStrIsInline\(CFStringRef str\)\s*\{return __CFRuntimeGetValue\(str, (\d+), (\d+)\)", text, "inline field")
    return bits, inline, [int(get[0]), int(get[1])]


def type_id_field(root):
    text = read(root, "CFRuntime.c")
    start = int(one(r"^#define TYPE_ID_START (\d+)", text, "TYPE_ID_START"))
    end = int(one(r"^#define TYPE_ID_END (\d+)", text, "TYPE_ID_END"))
    return start, end


def init_base(root):
    text = read(root, "include/CFRuntime.h")
    # The non-Swift 64-bit initializer: {0, 0x...ULL}
    vals = re.findall(r"#define INIT_CFRUNTIME_BASE\(\.\.\.\) \{0, (0x[0-9A-Fa-f]+)ULL\}", text)
    if len(vals) != 1:
        raise SystemExit(f"extract: non-Swift 64-bit INIT_CFRUNTIME_BASE: {len(vals)} matches")
    return int(vals[0], 16)


def const_class_ref(root):
    text = read(root, "CFRuntime.c")
    sizes = set(re.findall(r"^int __CFConstantStringClassReference\[(\d+)\] = \{0\};", text, re.M))
    # 64-bit size is the first declared under TARGET_RT_64_BIT; both branches list 24 then 12.
    if sizes != {"24", "12"}:
        raise SystemExit(f"extract: constant string class reference sizes {sizes}")
    return 24 * 4


def class_table_size(root):
    text = read(root, "internalInclude/CFInternal.h")
    return int(one(r"^#define __CFRuntimeClassTableSize (\d+)", text, "class table size"))


def dispatch_sites(root):
    import os
    n = 0
    for name in sorted(os.listdir(f"{root}/{CF}")):
        if name.endswith(".c"):
            for line in read(root, name).splitlines():
                s = line.strip()
                if s.startswith("CF_OBJC_FUNCDISPATCHV(") or s.startswith("CF_OBJC_RETAINED_FUNCDISPATCHV("):
                    n += 1
    return n


def facts(root):
    ids = runtime_ids(root)
    bits, inline, inline_field = string_bits(root)
    start, end = type_id_field(root)
    return {
        "v": 0,
        "runtime_ids": ids,
        "type_id_field": {"lo": start, "hi": end},
        "init_cfinfo_64": init_base(root),
        "string_flag_bits": bits,
        "string_inline_values": inline,
        "string_inline_field": {"hi": inline_field[0], "lo": inline_field[1]},
        "constant_string_class_ref_bytes": const_class_ref(root),
        "class_table_size": class_table_size(root),
        "objc_dispatch_sites": dispatch_sites(root),
    }


if __name__ == "__main__":
    mode, root = sys.argv[1], sys.argv[2]
    got = facts(root)
    if mode == "print":
        print(json.dumps(got, indent=2, sort_keys=True))
    elif mode == "check":
        with open(sys.argv[3]) as fh:
            want = json.load(fh)
        if got != want:
            for k in sorted(set(got) | set(want)):
                if got.get(k) != want.get(k):
                    print(f"facts differ at {k}: vector={want.get(k)!r} upstream={got.get(k)!r}")
            print("R03 comparator facts: FAIL")
            sys.exit(1)
        print(f"R03 comparator facts: PASS ({len(got['runtime_ids'])} runtime ids)")
    else:
        raise SystemExit("usage: extract_upstream.py print|check ROOT [VECTOR]")
