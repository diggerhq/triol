"""STUB (K10-1): a temporary copy of the C06 kernel that serves BSD 500 getentropy.

C06 (integration/dynamic/kernel) does not route getentropy to K10 yet, and K10 has no
test-seed source. This copies the kernel into OUT, points its path dependencies back
at the repository and inserts one SVC branch that calls K10's
tirol_commpage::entropy::getentropy. Nothing in the repository is changed.

Features of the copy:
  k10-1-test-seed  the K10 source is a fixed sequence (TEST_SEED below), restarted at
                   every launch: words 0..5 are the RFC 8439 section 2.3.2 key, counter
                   and nonce, later words are splitmix64(index). The guard seed still
                   comes from RNDR.
  k10-1-absent     getentropy reports no source even on FEAT_RNG (negative control).
Without k10-1-test-seed the source is RNDR, present only with FEAT_RNG.

Usage: c06_entropy.py OUT  (prints the manifest path)
"""
from pathlib import Path
import re
import shutil
import sys

repo = Path(__file__).resolve().parents[3]
src = repo / "integration/dynamic/kernel"
out = Path(sys.argv[1])
shutil.copytree(src, out, ignore=shutil.ignore_patterns("target"))


def edit(path, old, new):
    text = path.read_text()
    assert text.count(old) == 1, (path, old)
    path.write_text(text.replace(old, new))


manifest = out / "Cargo.toml"
text = manifest.read_text()
text = re.sub(r'path = "(\.\./[^"]+)"',
              lambda m: 'path = "%s"' % (src / m.group(1)).resolve(), text)
text = text.replace("[features]\n", "[features]\nk10-1-test-seed = []\nk10-1-absent = []\n", 1)
manifest.write_text(text)

guest = out / "src/guest.rs"
text = guest.read_text()
text = re.sub(r'#\[path = "(\.\./[^"]+)"\]',
              lambda m: '#[path = "%s"]' % (src / "src" / m.group(1)).resolve(), text)
guest.write_text(text)
edit(guest, "    } else if let Some(result) = r.files.handle(",
     "    } else if imm == 0x80 && x16 == 500 {\n"
     "        k10_1_getentropy(r.launch, &mut f, space, machine)\n"
     "    } else if let Some(result) = r.files.handle(")
edit(guest, '        out!("T0 START {n}");\n',
     '        out!("T0 START {n}");\n'
     '        // SAFETY: single vCPU, no task is running.\n'
     '        unsafe { *addr_of_mut!(TEST_SEED_AT) = 0 };\n')
guest.write_text(guest.read_text() + r'''
// ---- K10-1 stub: BSD 500 getentropy through K10 (not part of C06) ----
static mut TEST_SEED_AT: u64 = 0;
const TEST_SEED: [u64; 6] = [
    0x0706050403020100, 0x0f0e0d0c0b0a0908, 0x1716151413121110, 0x1f1e1d1c1b1a1918,
    0x0900000000000001, 0x000000004a000000,
];

struct TestSeed;
impl tirol_commpage::entropy::Source for TestSeed {
    fn next(&mut self) -> Option<u64> {
        // SAFETY: single vCPU; only the SVC handler and run() touch it.
        let k = unsafe {
            let k = *addr_of!(TEST_SEED_AT);
            *addr_of_mut!(TEST_SEED_AT) = k + 1;
            k
        };
        if (k as usize) < TEST_SEED.len() {
            return Some(TEST_SEED[k as usize]);
        }
        let mut z = k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        Some(z ^ (z >> 31))
    }
}

fn k10_1_getentropy(
    launch: u32,
    f: &mut tirol_bsd::TrapFrame,
    space: &AddressSpace<SLOTS>,
    machine: &RefCell<Mach>,
) -> tirol_bsd::Outcome {
    let isa: u64;
    // SAFETY: ID_AA64ISAR0_EL1 is readable by the kernel at EL1.
    unsafe {
        asm!("mrs {}, id_aa64isar0_el1", out(reg) isa, options(nostack, nomem));
    }
    let present = isa >> 60 != 0 && !cfg!(feature = "k10-1-absent");
    let (va, size) = (f.x(0), f.x(1) as usize);
    let copy = |b: &[u8]| space.copy_out(&mut Phys(machine), va, b).map_err(|_| ());
    let r = if cfg!(feature = "k10-1-test-seed") {
        tirol_commpage::entropy::getentropy(&mut TestSeed, present, size, copy)
    } else {
        tirol_commpage::entropy::getentropy(&mut Rndr, present, size, copy)
    };
    match r {
        Ok(()) => f.set_ok(0),
        Err(tirol_commpage::Fail::Errno(e)) => f.set_err(e as u64),
        Err(tirol_commpage::Fail::Unsupported { what, errno }) => {
            out!("T0 UNSUPPORTED {launch} {what}");
            f.set_err(errno as u64);
        }
    }
    tirol_bsd::Outcome::Resume
}
''')
print(manifest)
