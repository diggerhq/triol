"""Stage the hooks only in a disposable C06-1 archive."""
from pathlib import Path
import subprocess

here = Path(__file__).resolve().parent
assert Path(".l056-stage").exists() and not Path(".git").exists()
kernel = Path("integration/dynamic/kernel")
owned = kernel / "mmap"
owned.mkdir(exist_ok=True)
manifest = kernel / "Cargo.toml"
cargo = manifest.read_text()


def replace(s, old, new):
    if s.count(old) != 1:
        raise ValueError(old)
    return s.replace(old, new)


# Compile read-only B07 and F02 with the two missing handoff methods
# appended in private scratch crates. No changes to kernel/*.
for name, module in [("launch", "lib"), ("vmapi", "vm")]:
    source = Path("kernel") / name
    dest = owned / name
    (dest / "src").mkdir(parents=True, exist_ok=True)
    for file in (source / "src").glob("*.rs"):
        code = file.read_text()
        if file.stem == module:
            code += "\n" + (here / ("launch.rs" if name == "launch" else "vm.rs")).read_text()
        (dest / "src" / file.name).write_text(code)
    config = (source / "Cargo.toml").read_text().split("[workspace]")[0]
    config = config.replace('version = "0.1.0"', 'version = "0.1.0-mmap"')
    (dest / "Cargo.toml").write_text(config.replace('path = "../', 'path = "../../../../../kernel/'))
cargo = replace(cargo, 'tirol-launch = { path = "../../../kernel/launch" }',
                'tirol-launch = { path = "mmap/launch" }\ntirol-vmapi = { path = "mmap/vmapi" }')
manifest.write_text(replace(cargo, '[features]', '[features]\nneg-mmap-leak = []'))
(owned / "hook.rs").write_text((here / "hook.rs").read_text())
src = kernel / "src/guest.rs"
s = replace(src.read_text(), 'mod signals;', 'mod signals;\n#[path = "../mmap/hook.rs"]\nmod mmap;')
s = replace(s, 'space: *const AddressSpace<SLOTS>,', 'maps: *mut (),')
s = replace(s, 'space: task.space() as *const _,', 'maps: core::ptr::null_mut(),')
s = replace(s, 'let mut frame = *task.frame();', '''let mut frame = *task.frame();
        let (space, task) = task.split();
        let mut maps = mmap::State::new(space, self);
        running().maps = core::ptr::from_mut(&mut maps).cast();''')
s = replace(s, 'self.cell.borrow_mut().deactivate();', '''running().maps = core::ptr::null_mut();
        let mut task = task.restore(maps.finish());
        self.cell.borrow_mut().deactivate();''')
s = replace(s, 'let (space, machine) = unsafe { (&*r.space, &*MACHINE) };',
            '''let (maps, machine) = unsafe { (&mut *r.maps.cast::<mmap::State>(), &*MACHINE) };
    if imm == 0x80 && rejected.is_none() && maps.dispatch(frame, r.launch) {
        return Outcome::Resume;
    }
    let space = maps.vm.space();''')
s = replace(s, 'let space = unsafe { &*r.space };', 'let space = unsafe { &*r.maps.cast::<mmap::State>() }.vm.space();')
src.write_text(s)
subprocess.run(["cargo", "generate-lockfile", "--offline", "--manifest-path", manifest], check=True)
subprocess.run(["cargo", "fmt", "--manifest-path", manifest], check=True)
# Avoid unoptimized copies of the page arrays exhausting C06's 128 KiB
# EL1 stack. Keep overflow checks, debug assertions and the guard page.
with manifest.open("a") as f:
    f.write('\n[profile.dev.package.tirol-dynamic]\nopt-level = 1\n')
