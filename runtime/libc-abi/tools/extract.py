#!/usr/bin/env python3
"""Turn probe output into an observed-layout record (v0 JSON).

  extract.py ir  PROBE.ll   [--label L]   # clang -S -emit-llvm output, any host
  extract.py run PROBE.out  [--label L]   # stdout of the probe run on a Mac
Writes JSON to stdout. Original (Apache-2.0)."""
import argparse, hashlib, json, pathlib, re, sys

IR_VAL = re.compile(r'^@"tirol\$([^"]+)" = (?:[a-z_]+ )*constant i64 (-?\d+), align')
IR_SYM = re.compile(r'^@"tirol_sym\$([^"]+)" = (?:[a-z_]+ )*constant ptr @("(?:[^"\\]|\\.)*"|[-\w.$]+), align')


def link_name(ref):
    """LLVM global reference -> Mach-O link name (leading \\01 means verbatim)."""
    if ref.startswith('"'):
        ref = ref[1:-1]
    if ref.startswith("\\01"):
        return ref[3:]
    return "_" + ref


def from_ir(text):
    values, symbols = {}, {}
    for line in text.splitlines():
        m = IR_VAL.match(line)
        if m:
            key = m.group(1).replace("$", ".")
            values[key] = int(m.group(2)) & 0xFFFFFFFFFFFFFFFF
            continue
        m = IR_SYM.match(line)
        if m:
            symbols[m.group(1)] = link_name(m.group(2))
    if not values:
        sys.exit("extract: no tirol$ constants found; is this probe IR?")
    return values, symbols


def from_run(text):
    values = {}
    for n, line in enumerate(text.splitlines(), 1):
        parts = line.split()
        if len(parts) != 2 or not re.fullmatch(r"\d+", parts[1]):
            sys.exit(f"extract: malformed probe line {n}: {line!r}")
        if parts[0] in values:
            sys.exit(f"extract: duplicate key {parts[0]}")
        values[parts[0]] = int(parts[1])
    return values, {}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("kind", choices=["ir", "run"])
    ap.add_argument("path")
    ap.add_argument("--label", default="")
    a = ap.parse_args()
    raw = pathlib.Path(a.path).read_bytes()
    text = raw.decode("utf-8")
    values, symbols = (from_ir if a.kind == "ir" else from_run)(text)
    rec = {"v": 0, "source": {"kind": a.kind, "label": a.label,
                              "sha256": hashlib.sha256(raw).hexdigest()},
           "values": dict(sorted(values.items())), "symbols": dict(sorted(symbols.items()))}
    json.dump(rec, sys.stdout, indent=1)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
