#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a temporary copy of the crate and
require the tests to fail.

Run: python3 -I runtime/xpc/mutants.py   (exit 1 if any mutant survives)
"""
import os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))

C, K, M, S = "src/conn.rs", "src/codec.rs", "src/msg.rs", "src/service.rs"
MUTANTS = [
    ("failed look-up not INVALID", C, "Err(_) => return self.fail(XpcError::ConnectionInvalid),", "Err(_) => return,"),
    ("check-in sends a send right instead of the receive right", C, "e.port(send, MOVE_RECEIVE);", "e.port(send, MAKE_SEND);"),
    ("reply does not move the send-once right", C, "            MOVE_SEND_ONCE,", "            MAKE_SEND_ONCE,"),
    ("untaken rights kept", C, "            release(m, &left);\n", ""),
    ("peer death not noticed on poll", C, "                if is_dead(m, self.send) {", "                if false {"),
    ("named service death is INVALID, not INTERRUPTED", C, "    fn lost(&mut self) -> XpcError {\n        if self.kind == Kind::Named {", "    fn lost(&mut self) -> XpcError {\n        if false {"),
    ("cancel keeps the ports", C, "        release(m, &[(self.send, PORT_SEND), (self.recv, PORT_RECEIVE)]);\n", ""),
    ("no reconnect after interruption", C, "            self.activate(m, bootstrap_port, mig_reply);", "            let _ = (bootstrap_port, mig_reply);"),
    ("string length not checked", K, "if s.len() + 1 != len {", "if false {"),
    ("container count not bounded", K, "if count > len / 4 {", "if false {"),
    ("nesting bound off by one", K, "if depth > MAX_DEPTH {", "if depth > MAX_DEPTH + 1 {"),
    ("container length counts its own field", K, "        let start = self.buf.len();", "        let start = self.buf.len() - 4;"),
    ("two ports of one disposition sent inline", K, "if g.len() > OOL_PORT_THRESHOLD {", "if false {"),
    ("oversized data inlined", K, "                if d.len() > DATA_INLINE_MAX {", "                if false {"),
    ("dead names not detected", M, "m.mod_refs(name, RIGHT_DEAD_NAME, 0) == KERN_SUCCESS as u32", "false"),
    ("descriptor disposition misplaced", M, "(u32::from(p.disp) << 16)", "(u32::from(p.disp) << 24)"),
    ("xpc_main runs a non-service bundle", S, "if info.package_type != b\"XPC!\" {", "if false {"),
    ("dead peers kept", S, "            if self.peers[i].is_invalid() {", "            if false {"),
    ("message rights not released", S, "        m.deallocate(p);", "        let _ = (&m, p);"),
]


def main():
    tmp = tempfile.mkdtemp(prefix="tirol-l14-mutants-")
    target = os.path.join(tmp, "target")
    try:
        for dep in ("kernel/memory", "kernel/mach", "runtime/mig"):
            shutil.copytree(os.path.join(ROOT, dep), os.path.join(tmp, dep),
                            ignore=shutil.ignore_patterns("target", "evidence"))
        crate = os.path.join(tmp, "runtime", "xpc")
        shutil.copytree(HERE, crate, ignore=shutil.ignore_patterns("target", "evidence", "third_party"))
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
