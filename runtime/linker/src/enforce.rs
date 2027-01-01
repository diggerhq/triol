//! Isolated K08 prototype. Only the concrete verifier can construct Verified.
use super::*;
use tirol_codesign::{find_signature, CsProcess, Mode, PageVerdict};

#[derive(Debug, Default)]
pub struct Report {
    /// Code-signing state during preflight only. Launch status comes from Result.
    pub preflight_flags: u32,
    pub entitlements: bool,
    pub checked: u32,
    pub denied: Option<tirol_codesign::KillReason>,
    pub compared: u64,
}

pub(super) struct Verified<'a, 'r> {
    pub(super) process: alloc::boxed::Box<CsProcess<'a>>,
    bytes: &'a [u8],
    report: &'r mut Report,
}

impl<'a, 'r> Verified<'a, 'r> {
    pub(super) fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    pub(super) fn check(
        bytes: &'a [u8],
        path: &str,
        report: &'r mut Report,
    ) -> Result<Self, LoadError> {
        let fail = |why| LoadError::Image {
            image: path.to_string(),
            why,
        };
        let img = macho::parse(bytes).map_err(|_| fail("malformed main"))?;
        let r = find_signature(bytes).map_err(|_| fail("signature command"))?;
        let mut links = img.segments.iter().filter(|s| s.name() == "__LINKEDIT");
        let link = links.next().ok_or_else(|| fail("missing linkedit"))?;
        if links.next().is_some()
            || u64::from(r.offset) < link.fileoff
            || Some(u64::from(r.offset) + u64::from(r.size))
                != link.fileoff.checked_add(link.filesize)
            || link.maxprot != 1
            || link.initprot != 1
        {
            return Err(fail("signature range"));
        }
        let mut process =
            CsProcess::exec(0, 0, bytes, Mode::Enforce).map_err(|_| fail("signature parse"))?;
        let sig = process.signature().ok_or_else(|| fail("unsigned"))?;
        let cd = sig.cd;
        if !sig.is_adhoc()
            || sig.cms.is_some_and(|c| !c.is_empty())
            || cd.code_limit != u64::from(r.offset)
            || cd.n_code_slots == 0
        {
            return Err(fail("unsupported signing profile"));
        }
        report.entitlements = sig.entitlements.is_some() || sig.der_entitlements.is_some();
        if report.entitlements {
            return Err(fail("entitlement policy unavailable"));
        }
        let mut executable = false;
        for s in &img.segments {
            if (s.maxprot | s.initprot) & 4 == 0 {
                continue;
            }
            if s.maxprot != 5
                || s.initprot != 5
                || s.filesize == 0
                || s.filesize != s.vmsize
                || s.fileoff
                    .checked_add(s.vmsize)
                    .is_none_or(|end| end > cd.code_limit)
            {
                return Err(fail("executable coverage"));
            }
            executable = true;
        }
        if !executable {
            return Err(fail("no executable text"));
        }
        let mut covered = 0;
        for slot in 0..cd.n_code_slots {
            let (a, b) = cd.page_range(slot).ok_or_else(|| fail("invalid slot"))?;
            if a != covered || b <= a || b > cd.code_limit {
                return Err(fail("noncontiguous slots"));
            }
            let code = img
                .segments
                .iter()
                .any(|s| s.maxprot & 4 != 0 && a < s.fileoff + s.filesize && b > s.fileoff);
            let page = bytes
                .get(a as usize..b as usize)
                .ok_or_else(|| fail("slot bounds"))?;
            if process.on_map(a, page, code) != PageVerdict::Valid {
                report.denied = process.killed();
                report.preflight_flags = process.flags();
                return Err(fail("signature preflight denied"));
            }
            covered = b;
            report.checked += 1;
        }
        if covered != cd.code_limit {
            return Err(fail("partial coverage"));
        }
        report.preflight_flags = process.flags();
        Ok(Self {
            bytes,
            report,
            process: alloc::boxed::Box::new(process),
        })
    }

    pub(super) fn compare<const P: usize>(
        &mut self,
        plan: &LinkPlan,
        space: &AddressSpace<P>,
        mem: &impl PhysMem,
    ) -> Result<(), LoadError> {
        let im = &plan.images[0];
        let fail = || LoadError::Image {
            image: im.path.clone(),
            why: "staged text mismatch",
        };
        let mut buf = [0u8; 512];
        for s in im.segments.iter().filter(|s| s.maxprot & 4 != 0) {
            let start = s.fileoff as usize;
            for (i, chunk) in self.bytes[start..start + s.filesize as usize]
                .chunks(512)
                .enumerate()
            {
                let dst = &mut buf[..chunk.len()];
                space
                    .copy_in(mem, s.va + (i * 512) as u64, dst)
                    .map_err(|_| fail())?;
                if dst != chunk {
                    return Err(fail());
                }
                self.report.compared += chunk.len() as u64;
            }
        }
        Ok(())
    }
}
