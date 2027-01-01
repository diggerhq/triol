//! No physical frame may be writable through one mapping while executable
//! through another (or the same one), at any exception level.
use crate::desc::{self, Access, KOFF};
use crate::table::{self, Memory, Walk};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Violation {
    /// One leaf is both writable and executable.
    Leaf { va: u64, pa: u64 },
    /// `pa` is writable at `va_w` and executable at `va_x`.
    Alias { pa: u64, va_w: u64, va_x: u64 },
    /// A kernel leaf breaks KVA = PA + KOFF, so the alias lookup would be unsound.
    Nonlinear { va: u64, pa: u64 },
    /// More user leaves than the checker's fixed buffer.
    TooMany,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    pub kernel_pages: usize,
    pub user_pages: usize,
}

pub const MAX_USER: usize = 128;

fn conflict(a: Access, b: Access) -> bool {
    (a.writable() && b.executable()) || (a.executable() && b.writable())
}

/// Check the kernel root (linear) and every user root.
pub fn check(m: &impl Memory, kroot: u64, users: &[u64]) -> Result<Stats, Violation> {
    let mut st = Stats::default();
    let mut bad = None;
    table::for_each_page(m, kroot, true, |va, d| {
        let a = desc::access(d);
        let pa = desc::oa(d);
        if bad.is_none() && a.writable() && a.executable() {
            bad = Some(Violation::Leaf { va, pa });
        }
        if bad.is_none() && va.wrapping_sub(KOFF) != pa {
            bad = Some(Violation::Nonlinear { va, pa });
        }
        st.kernel_pages += 1;
    });
    if let Some(v) = bad {
        return Err(v);
    }
    let mut leaves = [(0u64, 0u64, Access::default()); MAX_USER];
    let mut n = 0usize;
    for &root in users {
        table::for_each_page(m, root, false, |va, d| {
            if n < MAX_USER {
                leaves[n] = (va, desc::oa(d), desc::access(d));
            }
            n += 1;
        });
    }
    if n > MAX_USER {
        return Err(Violation::TooMany);
    }
    st.user_pages = n;
    for (i, &(va, pa, a)) in leaves[..n].iter().enumerate() {
        if a.writable() && a.executable() {
            return Err(Violation::Leaf { va, pa });
        }
        if let Walk::Page { desc: kd, .. } = table::walk(m, kroot, pa.wrapping_add(KOFF)) {
            let k = desc::access(kd);
            if conflict(a, k) {
                let (va_w, va_x) = if a.writable() {
                    (va, pa + KOFF)
                } else {
                    (pa + KOFF, va)
                };
                return Err(Violation::Alias { pa, va_w, va_x });
            }
        }
        for &(vb, pb, b) in &leaves[i + 1..n] {
            if pb == pa && conflict(a, b) {
                let (va_w, va_x) = if a.writable() { (va, vb) } else { (vb, va) };
                return Err(Violation::Alias { pa, va_w, va_x });
            }
        }
    }
    Ok(st)
}
