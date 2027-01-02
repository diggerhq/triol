"""Build a private C06 kernel with the proc dispatch hook. Fail on upstream drift."""
from pathlib import Path
import shutil
import sys

here = Path(__file__).resolve().parent
root = here.parents[2]
out = Path(sys.argv[1])
for name in ("runtime", "kernel"):
    (out / name).symlink_to(root / name)
kernel = out / "integration/dynamic/kernel"
threads = out / "pin/integration/dynamic/kernel"
shutil.copytree(threads if threads.exists() else here.parent / "kernel", kernel, ignore=shutil.ignore_patterns("target"))
shutil.copy(here / "route.rs", kernel / "src/route.rs")


def replace(file, old, new):
    path = kernel / file
    text = path.read_text()
    if text.count(old) != 1:
        sys.exit(f"expected one {old!r} in {file}")
    path.write_text(text.replace(old, new))


deps = ["bsd-proc", "process", "spawn", "threads", "tty", "vfs"]
replace("Cargo.toml", "[dependencies]", "[dependencies]\n" + "".join(
    f'tirol-{d} = {{ path = "../../../kernel/{d}" }}\n' for d in deps
) + 'tirol-signals = { path = "../../../pin/kernel/signals" }')
# F06 pipe buffers and K14 terminal tables are constructed by value.
replace("link.ld", ". += 0x20000;", ". += 0x400000;")
src = "src/guest.rs"
replace(src, "struct Running {", '''#[path = "route.rs"]
mod route;
struct Running {
    proc: Option<alloc::boxed::Box<route::State>>,''')
replace(src, "Some(Running {", "Some(Running { proc: None,")
replace(src, "    let pid = r.bsd.pid().get() as u32;", '''
    if imm == 0x80 {
        // Same live, single-vCPU borrows as the Files fallback below.
        let (space, machine) = unsafe { (&*r.space, &*MACHINE) };
        if let Some(out) = route::dispatch(r, frame, esr, space, machine) {
            return out;
        }
    }
    let pid = r.proc.as_ref().map_or(r.bsd.pid().get(), |p| p.pid) as u32;''')
replace("Cargo.toml", "[features]", "[features]\nwrong-wait = []")
