"""Facts N01-1 takes from A02 (spec/arm64/facts.json), derived, never restated."""
import json, os

FACTS = os.path.join(os.path.dirname(__file__), "..", "..", "..", "spec", "arm64", "facts.json")
CPU_ARCH_ABI64 = 0x01000000   # mach/machine.h bit A02 reads in image.cputype
MH_MAGIC_64 = 0xfeedfacf


def load(path=FACTS):
    with open(path) as fh:
        d = json.load(fh)
    return d, {f["id"]: f for f in d["facts"]}


def derived(path=FACTS):
    """Return {name: (value, citation)} for the questions A02 answers."""
    d, f = load(path)
    out = {}
    bo = d["target"]["byte_order"]
    out["target.byte_order"] = (bo, "A02 facts.json target.byte_order = %s" % bo)
    cpu = int(f["image.cputype"]["value"], 16)
    magic = int(f["image.consts"]["value"], 16)
    ptr = 8 if (cpu & CPU_ARCH_ABI64) and magic == MH_MAGIC_64 else 4
    out["ptr64"] = (ptr, "A02 image.cputype %#x has CPU_ARCH_ABI64 and image.consts magic %#x is MH_MAGIC_64: 64-bit pointers" % (cpu, magic))
    # Darwin arm64 is LP64: long has pointer width (apple-arm64 doc); A02 gives the pointer width.
    out["lp64"] = (ptr, "LP64 on a 64-bit Mach-O target: sizeof(long) == pointer width from A02 (%d)" % ptr)
    return out
