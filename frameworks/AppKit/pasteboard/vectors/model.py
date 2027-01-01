#!/usr/bin/env python3
"""Independent model for U09 vectors (written from the public AppKit
documentation, not from src/). Writes vectors/*.tsv, or with --check compares
them with what it would write.

ops.tsv:  source_mask modifiers answer -> narrowed_mask final_op
uti.tsv:  type target -> conforms (0/1)
wire.tsv: item type -> wire name, and wire name -> item type or '-' (malformed)
"""
import itertools
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent

# NSDragOperation
COPY, LINK, GENERIC, PRIVATE, MOVE, DELETE = 1, 2, 4, 8, 16, 32
EVERY = 0xFFFFFFFF
CTRL, OPT, CMD = 1 << 18, 1 << 19, 1 << 20


def narrowed(mask, mods):
    """What the destination sees as draggingSourceOperationMask."""
    wants = None
    if mods & CTRL or (mods & OPT and mods & CMD):
        wants = LINK
    elif mods & OPT:
        wants = COPY
    elif mods & CMD:
        wants = GENERIC
    return mask if wants is None else mask & wants


def final(mask, answer):
    """A drop happens only for one operation inside the narrowed mask."""
    single = answer != 0 and (answer & (answer - 1)) == 0
    return answer if single and (answer | mask) == mask else 0


def ops_rows():
    masks = [0, COPY, COPY | MOVE, COPY | LINK | GENERIC, MOVE, EVERY]
    mods = [0, OPT, CMD, CTRL, OPT | CMD, CTRL | OPT]
    answers = [0, COPY, LINK, GENERIC, MOVE, DELETE, COPY | MOVE]
    for m, k, a in itertools.product(masks, mods, answers):
        n = narrowed(m, k)
        yield (m, k, a, n, final(n, a))


# Conformance: each type with the set of everything it conforms to.
ISA = {
    "public.utf8-plain-text": {"public.plain-text"},
    "public.utf16-plain-text": {"public.plain-text"},
    "public.plain-text": {"public.text"},
    "public.rtf": {"public.text"},
    "public.html": {"public.text"},
    "public.text": {"public.data", "public.content"},
    "com.adobe.pdf": {"public.data", "public.content"},
    "public.image": {"public.data", "public.content"},
    "public.png": {"public.image"},
    "public.tiff": {"public.image"},
    "public.jpeg": {"public.image"},
    "public.file-url": {"public.url"},
    "public.url": {"public.data"},
    "public.folder": {"public.directory"},
    "public.directory": {"public.item"},
    "public.data": {"public.item"},
}


def closure(t):
    seen, todo = {t}, [t]
    while todo:
        for p in ISA.get(todo.pop(), ()):
            if p not in seen:
                seen.add(p)
                todo.append(p)
    return seen


def uti_rows():
    names = sorted(set(ISA) | {p for s in ISA.values() for p in s} | {"org.example.unknown"})
    for a, b in itertools.product(names, names):
        yield (a, b, int(b in closure(a)))


def wire(i, t):
    return t if i == 0 else f"/{i}/{t}"


def unwire(w):
    if not w.startswith("/"):
        return (0, w)
    parts = w[1:].split("/", 1)
    if len(parts) != 2 or not parts[1]:
        return None
    n, t = parts
    if not (n.isascii() and n.isdigit()) or n.startswith("0") or not (0 < int(n) < 64):
        return None
    return (int(n), t)


def wire_rows():
    for i, t in [(0, "public.png"), (1, "public.png"), (63, "a/b"), (12, "public.file-url")]:
        yield ("enc", i, t, wire(i, t))
    for w in ["public.png", "/1/public.png", "/63/x", "/64/x", "/0/x", "/01/x", "/1/", "/x/y", "/1", "/+1/x", "/٣/x"]:
        r = unwire(w)
        yield ("dec", w, "-" if r is None else r[0], "-" if r is None else r[1])


def render():
    out = {}
    out["ops.tsv"] = "source_mask\tmodifiers\tanswer\tnarrowed\tfinal\n" + "".join(
        "\t".join(str(x) for x in r) + "\n" for r in ops_rows()
    )
    out["uti.tsv"] = "type\tto\tconforms\n" + "".join(
        "\t".join(str(x) for x in r) + "\n" for r in uti_rows()
    )
    out["wire.tsv"] = "op\ta\tb\tc\n" + "".join(
        "\t".join(str(x) for x in r) + "\n" for r in wire_rows()
    )
    return out


def main():
    check = "--check" in sys.argv
    bad = 0
    for name, text in render().items():
        p = HERE / name
        if check:
            if not p.exists() or p.read_text() != text:
                print(f"model: {name} differs from the model")
                bad += 1
        else:
            p.write_text(text)
    n = sum(t.count("\n") - 1 for t in render().values())
    print(f"model: {n} rows, {'ok' if not bad else 'MISMATCH'}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
