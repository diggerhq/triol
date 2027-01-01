#!/usr/bin/env python3
"""C03 check: fixture hashes, llvm-objdump cross-check, loader outcomes versus vectors/v0.json.

Run after `cargo test` (which writes target/c03-outcomes.json). Exit 0 = pass.
llvm-objdump is an independent Mach-O reader and disassembler: it confirms the generator's
binds, rebases, exports and hand-encoded instructions, which the test interpreter decodes.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))


def fail(msg):
    print("FAIL", msg)
    sys.exit(1)


def objdump(path):
    r = subprocess.run(["llvm-objdump", "--macho", "--rebase", "--bind", "--exports-trie", "-d", path],
                       capture_output=True, text=True)
    if r.returncode != 0:
        fail(f"llvm-objdump {path}: {r.stderr.strip()}")
    rebase, bind, exports, text = [], [], [], []
    mode = None
    for line in r.stdout.splitlines():
        if line.startswith("Rebase table:"):
            mode = "rebase"
        elif line.startswith("Bind table:"):
            mode = "bind"
        elif line.startswith("Exports trie:"):
            mode = "exports"
        elif line.startswith("(__TEXT,__text)"):
            mode = "text"
        elif mode == "rebase" and line.startswith("__DATA"):
            f = line.split()
            rebase.append([f[1], f[2]])
        elif mode == "bind" and line.startswith("__DATA"):
            f = line.split()
            bind.append([f[2], f[5], f[6]])
        elif mode == "exports" and line.startswith("0x"):
            exports.append(line.split()[:2])
        elif mode == "text":
            m = re.match(r"\s*[0-9a-f]+:\s+(?:[0-9a-f]{2}\s){4}\s*(\w+)", line)
            if m:
                text.append(m.group(1))
    return {"rebase": rebase, "bind": bind, "exports": exports, "text": text}


def main():
    vec = json.load(open(os.path.join(HERE, "vectors/v0.json")))
    if vec.get("v") != 0:
        fail("vector version")
    tmp = tempfile.mkdtemp()
    try:
        subprocess.run([sys.executable, "-I", os.path.join(HERE, "fixtures/gen.py"), tmp], check=True)
        man = json.load(open(os.path.join(tmp, "manifest.json")))
        if man["cases"] != vec["fixtures"]:
            fail("fixture sha256 differ from vectors/v0.json (generator changed; review and re-pin)")
        print(f"PASS fixture hashes ({sum(len(c) for c in man['cases'].values())} files)")
        if shutil.which("llvm-objdump") is None:
            if os.environ.get("TIROL_LINKER_NO_LLVM") == "1":
                print("SKIPPED llvm-objdump cross-check (TIROL_LINKER_NO_LLVM=1)")
            else:
                fail("llvm-objdump not found")
        else:
            for name, want in sorted(vec["objdump"].items()):
                got = objdump(os.path.join(tmp, "base", name))
                if got != want:
                    fail(f"llvm-objdump {name}: got {got} want {want}")
            print("PASS llvm-objdump agrees on binds, rebases, exports and instructions")
    finally:
        shutil.rmtree(tmp)
    outp = os.path.join(HERE, "target/c03-outcomes.json")
    if not os.path.exists(outp):
        fail("target/c03-outcomes.json missing: run cargo test first")
    got = json.load(open(outp))["cases"]
    for case, want in sorted(vec["cases"].items()):
        g = got.get(case)
        if g is None:
            fail(f"case {case} has no recorded outcome")
        if (g["status"], g["reason"]) != (want["status"], want["reason"]) or \
                (want["detail"] and g["detail"] != want["detail"]):
            fail(f"case {case}: got {g} want {want}")
        print(f"PASS {case}: {g['status']} {g['reason']} {g['detail']}".rstrip())
    extra = set(got) - set(vec["cases"])
    if extra:
        fail(f"outcomes without a vector entry: {sorted(extra)}")
    print("PASS C03 vector")


if __name__ == "__main__":
    main()
