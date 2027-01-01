#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a copy of the crate; the tests must fail.

Each mutant replaces one exact snippet of src/. A mutant whose snippet is missing is an
error (the control would silently test nothing). Original code.
"""
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))

MUTANTS = [
    ("exit leaks its image (reap leaks a handle)",
     "src/lib.rs",
     "        if let Some(img) = self.procs[i].image.take() {\n            x.release(pid, img);\n        }\n        self.procs[i].block = Block::None;",
     "        core::mem::forget(self.procs[i].image.take());\n        let _ = &x;\n        self.procs[i].block = Block::None;"),
    ("exit keeps descriptors open",
     "src/lib.rs",
     "    fn terminate<X: Exec<Image = I>>(&mut self, vfs: &mut Vfs, x: &mut X, i: usize, st: i32) {\n        self.close_all(vfs, i);",
     "    fn terminate<X: Exec<Image = I>>(&mut self, vfs: &mut Vfs, x: &mut X, i: usize, st: i32) {\n        let _ = &vfs;"),
    ("reap leaves the zombie in the table",
     "src/lib.rs",
     "            self.procs[j] = Proc::free();\n            return Ok(Waited::Reaped {",
     "            return Ok(Waited::Reaped {"),
    ("orphans are not reparented",
     "src/lib.rs",
     "                c.ppid = INIT;\n",
     ""),
    ("oldest exited child reaped first (Linux order)",
     "src/lib.rs",
     "best.is_none_or(|b| self.procs[b].link < c.link)",
     "best.is_none_or(|b| self.procs[b].link > c.link)"),
    ("kill of a zombie is ESRCH",
     "src/lib.rs",
     "            State::Zombie(_) => return Ok(()),",
     "            State::Zombie(_) => return Err(Errno::ESRCH.into()),"),
    ("SIGPIPE does not kill the writer",
     "src/lib.rs",
     "                    self.terminate(vfs, x, i, status::signaled(sig::SIGPIPE));\n                    return Ok(Io::Killed);",
     "                    return Err(Errno::EPIPE.into());"),
    ("failed spawn is not rolled back",
     "src/lib.rs",
     "            Err(e) => {\n                self.close_all(vfs, ci);\n                self.procs[ci] = Proc::free();",
     "            Err(e) => {\n                self.procs[ci].state = State::Live;\n                self.procs[ci].image = None;\n                let _ = &vfs;"),
    ("close-on-exec descriptors survive spawn",
     "src/lib.rs",
     "        self.close_on_exec(vfs, ci);\n        let pid = self.procs[ci].pid;",
     "        let pid = self.procs[ci].pid;"),
    ("failed exec releases the old image first",
     "src/lib.rs",
     "        let image = x.load(pid, path, &args)?;\n        if let Some(old) = self.procs[i].image.replace(image) {\n            x.release(pid, old);\n        }",
     "        if let Some(old) = self.procs[i].image.take() {\n            x.release(pid, old);\n        }\n        let image = x.load(pid, path, &args)?;\n        self.procs[i].image = Some(image);"),
    ("last writer closing does not wake the reader",
     "src/lib.rs",
     "                if p.writers == 0 {\n                    self.wake(|b| b == Block::Read(n));\n                }",
     "                let _ = p.writers;"),
    ("exit status not shifted",
     "src/status.rs",
     "(code & 0xff) << 8",
     "code & 0xff"),
    ("wait4 does not sleep",
     "src/lib.rs",
     "        self.procs[pi].block = Block::Wait(sel);\n        Ok(Waited::Block)",
     "        let _ = pi;\n        Ok(Waited::Nothing)"),
    ("PSFA_CLOSE of a closed descriptor ignored (glibc behavior)",
     "src/lib.rs",
     "                if self.procs[ci].fds[f].fd == Fd::Free {\n                    return badf();\n                }\n                self.close_slot(vfs, ci, f);",
     "                if self.procs[ci].fds[f].fd != Fd::Free {\n                    self.close_slot(vfs, ci, f);\n                }"),
]


def main():
    target = os.environ.get("CARGO_TARGET_DIR", os.path.join(HERE, "target"))
    failed = []
    with tempfile.TemporaryDirectory() as tmp:
        kernel = os.path.join(tmp, "kernel")
        os.makedirs(kernel)
        # The crate's path dependencies are siblings; link them.
        for name in os.listdir(os.path.dirname(HERE)):
            if name != "process":
                os.symlink(os.path.join(os.path.dirname(HERE), name), os.path.join(kernel, name))
        work = os.path.join(kernel, "process")
        shutil.copytree(HERE, work, ignore=shutil.ignore_patterns("target", "evidence"))
        env = {**os.environ, "CARGO_TARGET_DIR": os.path.join(target, "mutants")}
        base = subprocess.run(["cargo", "test", "--quiet", "--locked"], cwd=work, env=env,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if base.returncode != 0:
            print("UNMUTATED COPY FAILS: controls would prove nothing")
            return 1
        print("unmutated copy passes")
        for title, path, old, new in MUTANTS:
            f = os.path.join(work, path)
            orig = open(f).read()
            if orig.count(old) != 1:
                print(f"MUTANT SNIPPET NOT FOUND ONCE: {title}")
                failed.append(title)
                continue
            open(f, "w").write(orig.replace(old, new))
            env = {**os.environ, "CARGO_TARGET_DIR": os.path.join(target, "mutants")}
            quiet = dict(cwd=work, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            # A mutant that does not build proves nothing about the tests.
            built = subprocess.run(["cargo", "test", "--quiet", "--locked", "--no-run"], **quiet)
            r = subprocess.run(["cargo", "test", "--quiet", "--locked"], **quiet) if built.returncode == 0 else None
            open(f, "w").write(orig)
            if r is None:
                print(f"DOES NOT BUILD: {title}")
                failed.append(title)
                continue
            verdict = "caught" if r.returncode != 0 else "SURVIVED"
            print(f"{verdict}: {title}")
            if r.returncode == 0:
                failed.append(title)
    print(f"{len(MUTANTS) - len(failed)}/{len(MUTANTS)} mutants caught")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
