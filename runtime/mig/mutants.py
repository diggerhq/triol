#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a temporary copy of the crate and
require the tests to fail.

Run: python3 runtime/mig/mutants.py   (exit 1 if any mutant survives)
"""
import os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))

B, C, P = "src/bootstrap.rs", "src/codec.rs", "src/port.rs"
MUTANTS = [
    ("local port not checked", B, "if req.local != self.bootstrap || req.local_ty != PORT_SEND {",
     "if req.local_ty != PORT_SEND {"),
    ("local right type not checked", B, "if req.local != self.bootstrap || req.local_ty != PORT_SEND {",
     "if req.local != self.bootstrap {"),
    ("reply right type not checked", C, "self.reply.held() && matches!(self.reply.ty, PORT_SEND_ONCE | PORT_SEND)",
     "self.reply.held()"),
    ("descriptor rights not released", B, "            release: req.desc_rights(),", "            release: Default::default(),"),
    ("dropped request keeps its rights", B, "                release: req.rights(),", "                release: Default::default(),"),
    ("complex request accepted", B, "if req.complex || HEADER_SIZE", "if HEADER_SIZE"),
    ("NDR not checked", B, "        if !rd.ndr() {\n            return (MIG_BAD_ARGUMENTS", "        if !rd.ndr() && false {\n            return (MIG_BAD_ARGUMENTS"),
    ("unterminated name accepted", B, "b.iter().position(|&c| c == 0).map(|n| &b[..n])",
     "Some(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])"),
    ("look_up2 pid ignored", B, "        if pid != 0 {", "        if pid != 0 && false {"),
    ("look_up2 flags ignored", B, "        if !rd.done() || flags != 0 {", "        if !rd.done() {"),
    ("second check-in allowed", B, "            if self.svcs[n as usize].active {", "            if false {"),
    ("check-in committed before delivery", P, "        release(m, &[req.reply]);\n        return Served::Undelivered",
     "        s.commit(o.commit);\n        release(m, &[req.reply]);\n        return Served::Undelivered"),
    ("undelivered reply right kept", P, "        release(m, &[req.reply]);\n", ""),
    ("dead service still looked up", P, "if m.mod_refs(s.port(n), RIGHT_DEAD_NAME, 0) == KERN_SUCCESS as u32 {", "if false {"),
    ("receive rights released by deallocate", P, "        if c.ty == PORT_RECEIVE {", "        if false {"),
    ("shutdown leaks idle receive rights", P, "        if !s.active(n) {\n            m.mod_refs", "        if false {\n            m.mod_refs"),
    ("reply id not offset", C, "    put(out, 20, req.id.wrapping_add(REPLY_ID_DELTA) as u32);", "    put(out, 20, req.id as u32);"),
    ("client ignores reply id", C, "    if r.id != req_id.wrapping_add(REPLY_ID_DELTA) {", "    if false {"),
    ("client accepts wrong descriptor type", C, "if r.ndesc != 1 || d.ty != want_ty || r.body.len() != tail {",
     "if r.ndesc != 1 || r.body.len() != tail {"),
    ("unaligned size accepted", C, "            && size & 3 == 0", ""),
]


def main():
    tmp = tempfile.mkdtemp(prefix="tirol-f05-mutants-")
    target = os.path.join(tmp, "target")
    try:
        for dep in ("memory", "mach"):
            shutil.copytree(os.path.join(ROOT, "kernel", dep), os.path.join(tmp, "kernel", dep),
                            ignore=shutil.ignore_patterns("target"))
        crate = os.path.join(tmp, "runtime", "mig")
        shutil.copytree(HERE, crate, ignore=shutil.ignore_patterns("target", "evidence"))
        env = dict(os.environ, CARGO_TARGET_DIR=target)
        env.pop("TIROL_WRITE_VECTOR", None)
        test = ["cargo", "test", "--quiet", "--locked"]
        base = subprocess.run(test, cwd=crate, env=env, capture_output=True)
        if base.returncode != 0:
            sys.exit("unmutated tests fail:\n" + base.stderr.decode()[-2000:])
        survivors = []
        for name, path, old, new in MUTANTS:
            p = os.path.join(crate, path)
            src = open(p).read()
            if src.count(old) != 1:
                sys.exit(f"mutant '{name}': pattern found {src.count(old)} times in {path}")
            open(p, "w").write(src.replace(old, new))
            r = subprocess.run(test, cwd=crate, env=env, capture_output=True)
            open(p, "w").write(src)
            status = "killed" if r.returncode != 0 else "SURVIVED"
            print(f"{status:8} {name}", flush=True)
            if r.returncode == 0:
                survivors.append(name)
        print(f"{len(MUTANTS) - len(survivors)}/{len(MUTANTS)} mutants killed")
        sys.exit(1 if survivors else 0)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
