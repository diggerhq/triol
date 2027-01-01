//! Volumes and runs shared by the host tests and the QEMU guest.

use crate::fs::{Case, DarwinFs, VolInfo};
use crate::layout;
use crate::script::{Interp, Sink};

/// The guest root: case-insensitive, with the Darwin layout.
pub const ROOT_VOL: VolInfo = VolInfo {
    name: b"Tirol HD",
    mount_on: b"/",
    mount_from: b"/dev/vda",
    fsid: [0x7469_726f, 1],
    root: true,
};

/// A scratch volume for the case tests.
pub const CASE_VOL: VolInfo = VolInfo {
    name: b"Case",
    mount_on: b"/",
    mount_from: b"/dev/vdb",
    fsid: [0x7469_726f, 2],
    root: false,
};

/// Which scenario to run, and on what volume.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    /// `vectors/ops.txt` on the case-insensitive root with the layout.
    Ops,
    /// `vectors/case-ci.txt` on an empty case-insensitive volume.
    CaseCi,
    /// `vectors/case-cs.txt` on an empty case-sensitive volume.
    CaseCs,
    /// `vectors/unsup.txt` on an empty case-insensitive volume.
    Unsup,
}

impl Which {
    pub fn case(self) -> Case {
        match self {
            Which::CaseCs => Case::Sensitive,
            _ => Case::Insensitive,
        }
    }
    pub fn vol(self) -> VolInfo {
        match self {
            Which::Ops => ROOT_VOL,
            _ => CASE_VOL,
        }
    }
    /// A fresh volume for this scenario (the caller places it; it is large).
    pub const fn fresh(self) -> DarwinFs {
        match self {
            Which::Ops => DarwinFs::new(Case::Insensitive, ROOT_VOL),
            Which::CaseCs => DarwinFs::new(Case::Sensitive, CASE_VOL),
            _ => DarwinFs::new(Case::Insensitive, CASE_VOL),
        }
    }
}

/// Runs `script` on `fs`, a fresh volume from [`Which::fresh`]; `it` must be unused.
pub fn run(fs: &mut DarwinFs, it: &mut Interp, which: Which, script: &[u8], sink: &mut dyn Sink) {
    let mut p = fs.new_proc();
    if which == Which::Ops && layout::populate(fs, &mut p).is_err() {
        sink.line(b"0 err layout");
        return;
    }
    it.run(fs, &mut p, script, sink);
    fs.exit_proc(&mut p);
}
