#!/usr/bin/env python3
"""Planted-bug controls for the F03 QEMU harness: one bug per scenario.

Each bug is patched into a temporary copy of kernel/threads (the shipped code
has no bug hooks), the harness is built and booted, and the transcript must
differ from expect/pass.txt with its first difference inside the scenario the
bug targets. A bug that is missed, or caught by the wrong scenario, fails.

Run: python3 kernel/threads/qemu/planted.py   (exit 1 unless every bug is caught where expected)
"""
import os, shutil, subprocess, sys, tempfile

QEMU_DIR = os.path.dirname(os.path.abspath(__file__))
HERE = os.path.dirname(QEMU_DIR)
KERNEL = os.path.dirname(HERE)
T = "aarch64-unknown-none-softfloat"

# (scenario, description, file relative to kernel/threads, old, new)
BUGS = [
    ("preserve", "switch does not save FP/SIMD state", "qemu/src/main.rs",
     "    unsafe { save_fp(&mut ctx.fp) };\n", "    let _ = save_fp;\n"),
    ("handoff", "ulock wake wakes nobody", "src/sched.rs",
     "while let Some(w) = self.oldest(Wait::Ulock(addr)) {",
     "while let Some(w) = self.oldest(Wait::Ulock(addr)).filter(|_| false) {"),
    ("wake_before_wait", "unpark before park leaves no permit", "src/sched.rs",
     "self.slots[slot as usize].permit = true;", ""),
    ("cancel", "cancel does not interrupt a blocked thread", "src/sched.rs",
     "if let State::Blocked(w) = self.slots[slot as usize].state {",
     "if let (true, State::Blocked(w)) = (false, self.slots[slot as usize].state) {"),
    ("capacity", "failed spawn keeps its stack", "qemu/src/main.rs",
     "                self.stack_free[idx] = true;\n                self.failed_spawns += 1;",
     "                self.failed_spawns += 1;"),
    ("teardown_on_fault", "a fault kills only the faulting thread", "qemu/src/main.rs",
     "                out!(\"F03Q FAULT ec={ec:02x}\");\n                end_process(\"fault\", f)",
     "                out!(\"F03Q FAULT ec={ec:02x}\");\n"
     "                let _ = k().s.exit(ExitStatus::Canceled);\n                dispatch(f)"),
    ("last_thread_exit", "detach frees a live thread", "src/sched.rs",
     "if matches!(t.state, State::Exited(_)) {\n            self.free(slot);",
     "if true {\n            self.free(slot);"),
    ("deadlock", "all-blocked reported as a normal process exit", "src/sched.rs",
     "        if self.live() == 0 {\n            Pick::ProcessExit", "        if true {\n            Pick::ProcessExit"),
]


def section_of_first_diff(want, got):
    """Scenario (START name) in which the observed transcript first differs."""
    section = "(boot)"
    for i in range(max(len(want), len(got))):
        w = want[i] if i < len(want) else None
        g = got[i] if i < len(got) else None
        if w != g:
            return section, w, g
        if w.startswith("F03Q START "):
            section = w.split()[2]
    return None, None, None


def main():
    want = open(os.path.join(QEMU_DIR, "expect", "pass.txt")).read().splitlines()
    bad = 0
    with tempfile.TemporaryDirectory() as tmp:
        # Fresh target dir per run: build.rs bakes the (temporary) link.ld path
        # into cached link args.
        target = os.path.join(tmp, "target")
        shutil.copytree(os.path.join(KERNEL, "traps"), os.path.join(tmp, "traps"),
                        ignore=shutil.ignore_patterns("target", "build"))
        crate = os.path.join(tmp, "threads")
        shutil.copytree(HERE, crate, ignore=shutil.ignore_patterns("target", "build"))
        for scenario, name, rel, old, new in BUGS:
            path = os.path.join(crate, rel)
            orig = open(path).read()
            if orig.count(old) != 1:
                print(f"BROKEN   {scenario}: {name}: pattern found {orig.count(old)} times")
                bad += 1
                continue
            open(path, "w").write(orig.replace(old, new))
            b = subprocess.run(["cargo", "build", "-q", "--offline", "--target", T,
                                "--target-dir", target],
                               cwd=os.path.join(crate, "qemu"), capture_output=True, text=True)
            open(path, "w").write(orig)
            if b.returncode != 0:
                print(f"BROKEN   {scenario}: {name}: does not build\n{b.stderr[-2000:]}")
                bad += 1
                continue
            elf = os.path.join(target, T, "debug", "tirol-threads-qemu")
            r = subprocess.run([sys.executable, "-I", os.path.join(QEMU_DIR, "run.py"), elf,
                                "--timeout", "20"], capture_output=True, text=True)
            got = r.stdout.splitlines()
            where, w, g = section_of_first_diff(want, got)
            if where is None:
                print(f"MISSED   {scenario}: {name}")
                bad += 1
            elif where != scenario:
                print(f"WRONG    {scenario}: {name}: first difference in {where}")
                bad += 1
            else:
                print(f"caught   {scenario}: {name}: expected {w!r}, observed {g!r}")
    print(f"{len(BUGS) - bad}/{len(BUGS)} planted bugs caught in their scenario")
    sys.exit(1 if bad else 0)


main()
