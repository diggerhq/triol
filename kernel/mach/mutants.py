#!/usr/bin/env python3
"""Plant one bug at a time in a temporary copy of the crate and require the tests to fail.

Run: python3 kernel/mach/mutants.py   (exit 1 if any mutant survives)
"""
import os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))

I, T, M = "src/ipc.rs", "src/trap.rs", "src/msg.rs"
MUTANTS = [
    ("failed send keeps partial copyin", I,
     "            self.spaces[ti] = saved_space;\n            self.ports = saved_ports;\n            self.kmsgs[k] = KMSG0;",
     "            self.kmsgs[k] = KMSG0;"),
    ("failed copyout keeps partial names", I,
     "            self.spaces[ti] = saved_space;\n            self.ports = saved_ports;\n            return Err(MsgErr::Ret(RCV_INVALID_DATA));",
     "            return Err(MsgErr::Ret(RCV_INVALID_DATA));"),
    ("COPY_SEND not counted", I, "            COPY_SEND if e.send > 0 => {\n                port.srights += 1;",
     "            COPY_SEND if e.send > 0 => {"),
    ("MOVE_SEND of one of several urefs not counted", I,
     "                if e.send > 1 {\n                    port.srights += 1;\n                }\n", ""),
    ("send-once right reusable", I, "            MOVE_SEND_ONCE if e.once => {\n                self.free_entry(t, i);",
     "            MOVE_SEND_ONCE if e.once => {"),
    ("copyout merge double-counts", I,
     "                    e.send = (e.send + 1).min(UREFS_MAX);\n                    self.ports[p as usize].srights -= 1;",
     "                    e.send = (e.send + 1).min(UREFS_MAX);"),
    ("task_self right not counted", I,
     "        self.ports[p as usize].srights += 1;\n        let r = self.copyout(t, p, Right::Send);",
     "        let r = self.copyout(t, p, Right::Send);"),
    ("stale names not detected", I, "let gen = e.gen.wrapping_add(4);", "let gen = e.gen;"),
    ("no dead names", I, "                    if dead == 0 {\n                        self.free_entry",
     "                    if true {\n                        self.free_entry"),
    ("queued messages outlive their port", I,
     "            while let Some(k) = self.dequeue(p) {\n                self.destroy_kmsg(k, &mut work, &mut n);\n            }",
     "            while let Some(k) = self.dequeue(p) {\n                let _ = k;\n            }"),
    ("receive waiter misses port death", I, "                    w.died = true;", ""),
    ("circular receive rights accepted", I, "if self.circular(dest, p) {", "if false {"),
    ("kernel-object messages queued", I, "if self.ports[dest as usize].kobject.is_some() {", "if false {"),
    ("queue limit off by one", I, "if port.qlen as usize == QLIMIT_DEFAULT {", "if port.qlen as usize == QLIMIT_DEFAULT - 1 {"),
    ("too-large message left queued", I,
     "            self.dequeue(p);\n            self.destroy_kmsg(k, &mut work, &mut n);\n            while n > 0 {",
     "            while n > 0 {"),
    ("voucher field dropped", I, "put(16, m.voucher);", "put(16, 0);"),
    ("kernelrpc on any task", T, "Some(x) if x == t => Ok(()),", "Some(_) => Ok(()),"),
    ("unknown mach_msg options ignored", T, "if opt & !KNOWN_OPTIONS != 0 {", "if false {"),
    ("deadline off by one", T, "            || w.deadline.is_some_and(|d| d <= now)", "            || w.deadline.is_some_and(|d| d < now)"),
    ("unaligned size accepted", M, "if size < HEADER_SIZE || size & 3 != 0 {", "if size < HEADER_SIZE {"),
    ("MOVE_RECEIVE accepted as reply", M, "        !send_disp(local_disp)", "        !(send_disp(local_disp) || local_disp == MOVE_RECEIVE)"),
    ("bad voucher disposition ignored", M, "        _ => return bad(SEND_INVALID_VOUCHER),", "        _ => {}"),
]


def main():
    tmp = tempfile.mkdtemp(prefix="tirol-f04-mutants-")
    target = os.path.join(tmp, "target")
    try:
        shutil.copytree(os.path.join(ROOT, "kernel", "memory"), os.path.join(tmp, "kernel", "memory"),
                        ignore=shutil.ignore_patterns("target"))
        crate = os.path.join(tmp, "kernel", "mach")
        shutil.copytree(HERE, crate, ignore=shutil.ignore_patterns("target"))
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
