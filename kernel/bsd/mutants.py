#!/usr/bin/env python3
"""Plant one bug at a time in a temporary copy of the crate and require the tests to fail.

Run: python3 kernel/bsd/mutants.py   (exit 1 if any mutant survives)
"""
import os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))

MUTANTS = [
    ("skip kevent_qos", "src/calls.rs", "369 | 374 | 375", "369 | 375"),
    ("claim neighboring BSD call", "src/calls.rs", "369 | 374 | 375", "369 | 370 | 374 | 375"),
    ("success keeps a stale carry", "src/frame.rs", "self.w[SPSR_EL1] &= !SPSR_C;", ""),
    ("error returns -1 like libc", "src/frame.rs", "self.w[0] = errno;", "self.w[0] = u64::MAX;"),
    ("success leaves x1", "src/frame.rs", "self.w[0] = value;\n        self.w[1] = 0;", "self.w[0] = value;"),
    ("out-of-table fd writes stdout", "src/task.rs", ".unwrap_or(Descriptor::Closed)", ".unwrap_or(Descriptor::Write(Stream::Stdout))"),
    ("read-only fd is writable", "src/calls.rs", "Descriptor::Write(s) => s,", "Descriptor::Write(s) => s,\n        Descriptor::ReadOnly => Stream::Stdout,"),
    ("buffer not probed", "src/calls.rs", "if !matches!(space.probe(page, Access::Read), Probe::Mapped { .. }) {", "if false {"),
    ("wrapping end", "src/calls.rs", "let Some(end) = buf.checked_add(len) else {", "let Some(end) = Some(buf.wrapping_add(len)) else {"),
    ("zero length touches the sink", "src/calls.rs", "if len == 0 {", "if len == u64::MAX {"),
    ("no INT_MAX limit", "src/calls.rs", "if len > WRITE_MAX {", "if false {"),
    ("no sink budget check", "src/calls.rs", "if out.room(stream) < len {", "if false {"),
    ("unknown call succeeds", "src/calls.rs", "Request::Unsupported(u) => unsupported(f, u),", "Request::Unsupported(_) => {\n            f.set_ok(0);\n            Outcome::Resume\n        }"),
    ("calls after exit", "src/calls.rs", "if task.state() != RunState::Running {", "if false {"),
    ("wait code keeps 7 bits", "src/calls.rs", "code: rval as u8,", "code: rval as u8 & 0x7f,"),
    ("x16 truncated to 16 bits", "src/decode.rs", "match x16 {", "match x16 & 0xffff {"),
    ("svc immediate ignored", "src/decode.rs", "if imm != SVC_IMM {", "if false {"),
    ("exit keeps descriptors", "src/task.rs", "self.fds = [Descriptor::Closed; FDS];", ""),
    ("DATA records not split", "src/serial.rs", "if self.in_record == DATA_MAX {", "if self.in_record == DATA_MAX + 1 {"),
    ("upper-case hex", "src/serial.rs", 'b"0123456789abcdef"', 'b"0123456789ABCDEF"'),
]


def main():
    tmp = tempfile.mkdtemp(prefix="tirol-b02-mutants-")
    target = os.path.join(tmp, "target")
    try:
        shutil.copytree(os.path.join(ROOT, "spec", "arm64"), os.path.join(tmp, "spec", "arm64"))
        shutil.copytree(os.path.join(ROOT, "kernel", "memory"), os.path.join(tmp, "kernel", "memory"),
                        ignore=shutil.ignore_patterns("target"))
        crate = os.path.join(tmp, "kernel", "bsd")
        shutil.copytree(HERE, crate, ignore=shutil.ignore_patterns("target"))
        env = dict(os.environ, CARGO_TARGET_DIR=target)
        base = subprocess.run(["cargo", "test", "--quiet", "--locked"], cwd=crate, env=env,
                              capture_output=True)
        if base.returncode != 0:
            sys.exit("unmutated tests fail:\n" + base.stderr.decode()[-2000:])
        survivors = []
        for name, path, old, new in MUTANTS:
            p = os.path.join(crate, path)
            src = open(p).read()
            if src.count(old) != 1:
                sys.exit(f"mutant '{name}': pattern found {src.count(old)} times in {path}")
            open(p, "w").write(src.replace(old, new))
            r = subprocess.run(["cargo", "test", "--quiet", "--locked"], cwd=crate, env=env,
                               capture_output=True)
            open(p, "w").write(src)
            if r.returncode != 0 and b"test result: FAILED" not in r.stdout:
                sys.exit(f"{name} did not reach a failing test: {r.stderr.decode()[-2000:]}")
            status = "killed" if r.returncode != 0 else "SURVIVED"
            print(f"{status:8} {name}")
            if r.returncode == 0:
                survivors.append(name)
        print(f"{len(MUTANTS) - len(survivors)}/{len(MUTANTS)} mutants killed")
        sys.exit(1 if survivors else 0)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
