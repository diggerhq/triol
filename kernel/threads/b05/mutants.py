"""Glue mutants for the B05 pre-integration: each must fail `cargo test`.

Run by run.sh inside its temporary tree (it edits src/lib.rs there and restores it).
"""
import pathlib
import subprocess
import sys

LIB = pathlib.Path("src/lib.rs")
MUTANTS = [
    ("copy-in error ignored",
     "self.space.copy_in(self.mem, va, &mut b).ok()?;",
     "let _ = self.space.copy_in(self.mem, va, &mut b);"),
    ("entry frame replaced (x0/x1 lost)",
     "ThreadContext::from_entry(*task.frame())",
     "ThreadContext::new_user(task.frame().elr_el1, task.frame().sp_el0, Default::default())"),
    ("teardown skipped",
     "let reaped = s.teardown();",
     "let reaped = 0;"),
    ("thread releases not drained",
     "while let Some(r) = s.take_released() {",
     "while let Some(r) = None::<Resources> {"),
    ("task not ended",
     "let task = task.exit(be)?;",
     "let _ = be; let task = tirol_tasks::Exit { pid: task.pid(), closed: [0; tirol_tasks::HANDLES], closed_count: 0, frames_released: 0, handles_left: 0 }; core::mem::forget(task);"),
    ("F03-2: second stack has no guard",
     "if let Err(e) = task.space_mut().map_guard(top - 2 * page, page) {",
     "if let Err(e) = Ok::<(), tirol_memory::Error>(()) {"),
    ("F03-2: second stack never unmapped",
     "be.unmap(task.space_mut(), r.stack - 2 * page, 2 * page)",
     "{ let _ = (be, task); Ok(()) }"),
]

orig = LIB.read_text()
survived = []
try:
    for name, old, new in MUTANTS:
        assert orig.count(old) == 1, f"mutant site not unique: {name}"
        LIB.write_text(orig.replace(old, new))
        r = subprocess.run(["cargo", "test", "--quiet"], capture_output=True, text=True)
        built = "error[" not in r.stderr
        killed = r.returncode != 0 and built
        print(f"glue mutant {name}: {'killed' if killed else 'SURVIVED' if built else 'DID NOT BUILD'}")
        if not killed:
            survived.append(name)
finally:
    LIB.write_text(orig)
print(f"glue mutants: {len(MUTANTS) - len(survived)}/{len(MUTANTS)} killed")
sys.exit(1 if survived else 0)
