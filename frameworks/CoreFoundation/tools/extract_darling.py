"""Extract CF ABI facts from the pinned Darling CoreFoundation (CF-1153.18 base).

Same keys as extract_upstream.py where the two sources share a fact, so the
layout checker and compare_bases.py read either. Darling differs in form:
- type IDs are assigned at run time in __CFInitialize order; only the
  positions it pins by hand are facts (NotAType 0, CFType 1, CFAllocator 2,
  CFString 7, then 16.. for the "See above for hard-coding" run);
- CFString flags are masks, converted here to bit numbers / field values;
- ___CFConstantStringClassReference is a linker alias of the
  __NSCFConstantString class (CMakeLists.txt), not an int array;
- the toll-free table is the list of _CFRuntimeBridgeClasses calls.
Reads the checkout as data only.
"""
import json
import os
import re
import sys


def read(root, rel):
    with open(os.path.join(root, rel), encoding="utf-8", errors="replace") as fh:
        return fh.read()


def one(pattern, text, what, flags=re.M):
    m = re.findall(pattern, text, flags)
    if len(m) != 1:
        raise SystemExit(f"extract-darling: {what}: expected 1 match, got {len(m)}")
    return m[0]


def init_body(root):
    text = read(root, "CFRuntime.c")
    a = text.index("__kCFNotATypeTypeID = _CFRuntimeRegisterClass(&__CFNotATypeClass);")
    b = text.index("__CFAttributedStringInitialize();", a)
    return text[a:b + 200]


GETTER = {  # type-ID getter / initializer in __CFInitialize -> runtime type name
    "CFStringGetTypeID": "CFString", "__CFStringInitialize": "CFString",
    "CFNullGetTypeID": "CFNull", "CFSetGetTypeID": "CFSet",
    "CFDictionaryGetTypeID": "CFDictionary", "CFArrayGetTypeID": "CFArray",
    "CFDataGetTypeID": "CFData", "CFBooleanGetTypeID": "CFBoolean",
    "CFNumberGetTypeID": "CFNumber", "CFCharacterSetGetTypeID": "CFCharacterSet",
    "CFErrorGetTypeID": "CFError", "CFURLGetTypeID": "CFURL",
    "CFAttributedStringGetTypeID": "CFAttributedString", "CFLocaleGetTypeID": "CFLocale",
}


def runtime_ids(root):
    body = init_body(root)
    ids = {"CFNotAType": 0, "CFType": 1}
    if "__CFAllocatorInitialize();" not in body or "gets index 2" not in body:
        raise SystemExit("extract-darling: allocator index 2 comment missing")
    ids["CFAllocator"] = 2
    if not re.search(r"__CFRuntimeClassTableCount = 7;\s*__CFStringInitialize\(\);\s*// CFString's TypeID must be 0x7", body):
        raise SystemExit("extract-darling: CFString position 7 not found")
    ids["CFString"] = 7
    m = re.search(r"__CFRuntimeClassTableCount = (\d+);\s*CFNullGetTypeID(.*?)CFBinaryHeapGetTypeID", body, re.S)
    if not m:
        raise SystemExit("extract-darling: hard-coded run not found")
    nxt = int(m.group(1))
    for fn in ["CFNullGetTypeID"] + re.findall(r"^\s*(\w+)\(\);\s*// See above for hard-coding", m.group(2), re.M):
        ids[GETTER[fn]] = nxt
        nxt += 1
    if len(set(ids.values())) != len(ids):
        raise SystemExit("extract-darling: runtime id values not unique")
    return ids


def bridge_table(root, ids):
    body = init_body(root)
    rows = []
    # _CFRuntimeBridgeClasses(__CFRuntimeClassTableCount, "X"); followed by the getter it precedes
    for m in re.finditer(r"_CFRuntimeBridgeClasses\((\w+)(?:\(\))?,\s*\"(\w+)\"\);(\s*(\w+)\(\);)?", body):
        arg, cls, nextfn = m.group(1), m.group(2), m.group(4)
        if arg == "__CFRuntimeClassTableCount":
            arg = nextfn
        if arg == "0":
            continue
        rows.append({"cf": GETTER[arg], "isa": cls, "type_id": ids.get(GETTER[arg])})
    fallback = one(r"_CFRuntimeBridgeClasses\(0, \"(\w+)\"\);", read(root, "CFRuntime.c"), "fallback class")
    return rows, fallback


def string_facts(root):
    text = read(root, "CFString.c")
    def mask(name):
        return int(one(r"^\s*" + name + r"\s*=\s*(0x[0-9a-fA-F]+),", text, name), 16)
    contents = mask("__kCFContentsMask")
    lo = (contents & -contents).bit_length() - 1
    hi = contents.bit_length() - 1
    bits = {n: mask(n).bit_length() - 1 for n in ("__kCFIsMutable", "__kCFIsUnicode", "__kCFHasNullByte", "__kCFHasLengthByte")}
    bits["__kCFIsMutable"] = 0 if mask("__kCFIsMutable") == 1 else None
    inline = {n: mask(n) >> lo for n in ("__kCFHasInlineContents", "__kCFNotInlineContentsNoFree",
                                         "__kCFNotInlineContentsDefaultFree", "__kCFNotInlineContentsCustomFree")}
    return bits, inline, {"hi": hi, "lo": lo}


def type_id_field(root):
    text = read(root, "include/CoreFoundation/CFInternal.h")
    shift, m = one(r"CFTypeID typeID = \(cfinfo >> (\d+)\) & (0x[0-9A-Fa-f]+);", text, "type id field")
    shift, m = int(shift), int(m, 16)
    return {"lo": shift, "hi": shift + m.bit_length() - 1}


def init_cfinfo(root):
    text = read(root, "CFRuntime.h")
    # the little-endian branch is the second definition: {0, {0x80, 0, 0, 0}}
    vals = re.findall(r"#define INIT_CFRUNTIME_BASE\(\.\.\.\) \{0, \{(\w+), (\w+), (\w+), (\w+)\}\}", text)
    if len(vals) != 2:
        raise SystemExit("extract-darling: INIT_CFRUNTIME_BASE variants")
    b = [int(x, 0) for x in vals[1]]
    return b[0] | b[1] << 8 | b[2] << 16 | b[3] << 24


def const_string_literal(root):
    text = read(root, "include/CoreFoundation/CFInternal.h")
    le = set(re.findall(r"&__CFConstantStringClassReference, \{(0x\w+), (0x\w+), (0x\w+), (0x\w+)\}\}", text))
    words = set()
    for b in le:
        v = [int(x, 16) for x in b]
        if v[0]:  # little-endian spelling
            words.add(v[0] | v[1] << 8 | v[2] << 16 | v[3] << 24)
    if len(words) != 1:
        raise SystemExit(f"extract-darling: CONST_STRING_DECL LE words {words}")
    return words.pop()


def const_class(root):
    text = read(root, "CMakeLists.txt")
    if not re.search(r"-alias,_OBJC_CLASS_\\\\\$___NSCFConstantString,___CFConstantStringClassReference", text):
        raise SystemExit("extract-darling: constant string class alias not found")
    return "linker-alias:_OBJC_CLASS_$___NSCFConstantString"


def dispatch_sites(root):
    n = 0
    for name in sorted(os.listdir(root)):
        if name.endswith(".c"):
            for line in read(root, name).splitlines():
                s = line.strip()
                if s.startswith("CF_OBJC_FUNCDISPATCHV(") or s.startswith("CF_OBJC_RETAINED_FUNCDISPATCHV("):
                    n += 1
    return n


def facts(root):
    ids = runtime_ids(root)
    bits, inline, field = string_facts(root)
    rows, fallback = bridge_table(root, ids)
    return {
        "v": 0,
        "base": "darling-corefoundation",
        "runtime_ids": ids,
        "type_id_field": type_id_field(root),
        "init_cfinfo_64": init_cfinfo(root),
        "string_flag_bits": bits,
        "string_inline_values": inline,
        "string_inline_field": field,
        "constant_string_literal_info": const_string_literal(root),
        "constant_string_class": const_class(root),
        "class_table_size": int(one(r"^#define __CFRuntimeClassTableSize (\d+)", read(root, "include/CoreFoundation/CFInternal.h"), "class table size")),
        "objc_dispatch_sites": dispatch_sites(root),
        "toll_free": {"fallback": fallback, "pairs": rows},
    }


if __name__ == "__main__":
    mode, root = sys.argv[1], sys.argv[2]
    got = facts(root)
    if mode == "print":
        print(json.dumps(got, indent=1, sort_keys=True))
    elif mode == "check":
        want = json.load(open(sys.argv[3]))
        if got != want:
            for k in sorted(set(got) | set(want)):
                if got.get(k) != want.get(k):
                    print(f"facts differ at {k}: vector={want.get(k)!r} darling={got.get(k)!r}")
            print("R03 darling facts: FAIL")
            sys.exit(1)
        print(f"R03 darling facts: PASS ({len(got['runtime_ids'])} pinned type ids, {len(got['toll_free']['pairs'])} toll-free pairs)")
    else:
        raise SystemExit("usage: extract_darling.py print|check ROOT [VECTOR]")
