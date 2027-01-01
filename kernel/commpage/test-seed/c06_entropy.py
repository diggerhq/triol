"""Adapt #344's temporary C06 syscall route to the real commpage Source."""
from pathlib import Path
import os
import subprocess
import sys

out = Path(sys.argv[1])
stub = Path(os.environ["ARC4"]) / "stubs/c06_entropy.py"
subprocess.run([sys.executable, "-I", stub, out], check=True)


def edit(path, old, new):
    text = path.read_text()
    if text.count(old) != 1:
        raise SystemExit(f"K10-1 adapter drift in {path}: {old}")
    path.write_text(text.replace(old, new))


edit(out / "Cargo.toml", "k10-1-test-seed = []",
     'k10-1-test-seed = ["tirol-commpage/test-seed"]')
guest = out / "src/guest.rs"
text = guest.read_text()
# Remove the entire local Source, including its global cursor and reset.
edit(guest, text[text.index("static mut TEST_SEED_AT"):text.index("fn k10_1_getentropy")], "")
edit(guest, """        // SAFETY: single vCPU, no task is running.
        unsafe { *addr_of_mut!(TEST_SEED_AT) = 0 };
""", "")
cfg = '#[cfg(feature = "k10-1-test-seed")]'
edit(guest, "struct Running {", f"""struct Running {{
    {cfg}
    seed: tirol_commpage::entropy::TestSeed,""")
edit(guest, "launch: n,", f"""launch: n,
                {cfg}
                seed: Default::default(),""")
edit(guest, "k10_1_getentropy(r.launch,", "k10_1_getentropy(r,")
edit(guest, "fn k10_1_getentropy(\n    launch: u32,", "fn k10_1_getentropy(\n    task: &mut Running,")
edit(guest, '''    let r = if cfg!(feature = "k10-1-test-seed") {
        tirol_commpage::entropy::getentropy(&mut TestSeed, present, size, copy)
    } else {
        tirol_commpage::entropy::getentropy(&mut Rndr, present, size, copy)
    };''', f'''    let launch = task.launch;
    {cfg}
    let source = &mut task.seed;
    #[cfg(not(feature = "k10-1-test-seed"))]
    let source = &mut Rndr;
    let r = tirol_commpage::entropy::getentropy(source, present, size, copy);''')
