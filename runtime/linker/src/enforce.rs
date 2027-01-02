//! Opt-in signed main loading. Only the concrete verifier can construct Verified.
use super::*;
use tirol_codesign::{find_signature, process::LoadError as SigningError, CsProcess};

#[derive(Debug, Default)]
pub struct Report {
    /// Code-signing state during preflight only. Launch status comes from Result.
    pub preflight_flags: u32,
    /// Presence only, never a grant. None until signature preflight completes.
    pub entitlements: Option<bool>,
    pub checked: u32,
    pub denied: Option<tirol_codesign::KillReason>,
    pub compared: u64,
}

pub(super) struct Verified<'a, 'r> {
    pub(super) process: alloc::boxed::Box<CsProcess<'a>>,
    bytes: &'a [u8],
    report: &'r mut Report,
}

// This is only structural and page integrity. It cannot construct Verified.
fn preflight<'a>(
    bytes: &'a [u8],
    path: &str,
    report: &mut Report,
    cpu_dependency: bool,
) -> Result<(macho::Image<'a>, CsProcess<'a>), LoadError> {
    let fail = |why| LoadError::Image {
        image: path.to_string(),
        why,
    };
    let img = macho::parse_dependency(bytes, cpu_dependency).map_err(|_| fail("malformed main"))?;
    let r = find_signature(bytes).map_err(|_| fail("signature command"))?;
    let mut links = img.segments.iter().filter(|s| s.name() == "__LINKEDIT");
    let link = links.next().ok_or_else(|| fail("missing linkedit"))?;
    if links.next().is_some()
        || u64::from(r.offset) < link.fileoff
        || Some(u64::from(r.offset) + u64::from(r.size)) != link.fileoff.checked_add(link.filesize)
        || link.maxprot != 1
        || link.initprot != 1
    {
        return Err(fail("signature range"));
    }
    let process = CsProcess::load_enforced(0, 0, bytes).map_err(|error| match error {
        SigningError::Signature(_) => fail("signature parse"),
        SigningError::Page(reason) => {
            report.denied = Some(reason);
            fail("signature preflight denied")
        }
    })?;
    report.entitlements = process
        .signature()
        .map(|sig| sig.entitlements.is_some() || sig.der_entitlements.is_some());
    Ok((img, process))
}

fn coverage(img: &macho::Image<'_>, process: &CsProcess<'_>, path: &str) -> Result<(), LoadError> {
    let fail = |why| LoadError::Image {
        image: path.to_string(),
        why,
    };
    let sig = process.signature().ok_or_else(|| fail("unsigned"))?;
    let cd = sig.cd;
    if cd.code_limit != u64::from(sig.range.offset) || cd.n_code_slots == 0 {
        return Err(fail("partial coverage"));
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
        covered = b;
    }
    if covered != cd.code_limit || process.pages_checked != u64::from(cd.n_code_slots) {
        return Err(fail("partial coverage"));
    }
    Ok(())
}

impl<'a, 'r> Verified<'a, 'r> {
    pub(super) fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    pub(super) fn check(
        bytes: &'a [u8],
        path: &str,
        report: &'r mut Report,
        cpu_dependency: bool,
    ) -> Result<Self, LoadError> {
        let (img, process) = preflight(bytes, path, report, cpu_dependency)?;
        let fail = |why| LoadError::Image {
            image: path.to_string(),
            why,
        };
        let sig = process.signature().ok_or_else(|| fail("unsigned"))?;
        let cd = sig.cd;
        // K08 also classifies absent CMS as ad hoc. The launcher requires
        // an explicit ad hoc bit and only the three measured profiles.
        use tirol_codesign::flags::{CS_ADHOC, CS_LINKER_SIGNED, CS_RUNTIME};
        if ![CS_ADHOC, CS_ADHOC | CS_LINKER_SIGNED, CS_ADHOC | CS_RUNTIME].contains(&cd.flags)
            || sig.cms.is_some_and(|c| !c.is_empty())
            || cd.code_limit != u64::from(sig.range.offset)
            || cd.n_code_slots == 0
        {
            return Err(fail("unsupported signing profile"));
        }
        if report.entitlements == Some(true) {
            return Err(fail("entitlement policy unavailable"));
        }
        coverage(&img, &process, path)?;
        report.checked = cd.n_code_slots;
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
        self.report.compared = compare_text(&plan.images[0], self.bytes, space, mem)?;
        Ok(())
    }
}

pub(super) fn compare_text<const P: usize>(
    im: &tirol_link_plan::PlannedImage,
    bytes: &[u8],
    space: &AddressSpace<P>,
    mem: &impl PhysMem,
) -> Result<u64, LoadError> {
    let mut compared = 0;
    let fail = || LoadError::Image {
        image: im.path.clone(),
        why: "staged text mismatch",
    };
    let mut buf = [0u8; 512];
    for s in im.segments.iter().filter(|s| s.maxprot & 4 != 0) {
        let start = s.fileoff as usize;
        for (i, chunk) in bytes[start..start + s.filesize as usize]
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
            compared += chunk.len() as u64;
        }
    }
    Ok(compared)
}

/// Inspect the original thin executable. Passing these integrity checks does
/// not authenticate the signer, authorize an image or construct a load token.
pub fn inspect_bundle_main<'a>(
    bytes: &'a [u8],
    path: &str,
    info: &[u8],
    resources: &[u8],
) -> Result<Signature<'a>, LoadError> {
    use tirol_codesign::blob::{CSSLOT_INFOSLOT, CSSLOT_RESOURCEDIR};
    let (img, process) = preflight(bytes, path, &mut Report::default(), false)?;
    let fail = |why| LoadError::Image {
        image: path.to_string(),
        why,
    };
    let sig = *process.signature().ok_or_else(|| fail("unsigned"))?;
    if img.kind != macho::Kind::Executable || sig.is_adhoc() {
        return Err(fail("expected CMS-signed executable"));
    }
    coverage(&img, &process, path)?;
    // K08 already checks embedded slots 2, 5 and 7. Never infer coverage
    // of external files from the presence of a CMS wrapper or strongest CD.
    for cd in sig.cds.iter().flatten() {
        for (slot, data, why) in [
            (CSSLOT_INFOSLOT, info, "Info.plist special slot mismatch"),
            (
                CSSLOT_RESOURCEDIR,
                resources,
                "CodeResources special slot mismatch",
            ),
        ] {
            if data.is_empty()
                || cd.special_slot(slot) != Some(cd.hash_type.digest(data).as_bytes())
            {
                return Err(fail(why));
            }
        }
        for slot in 1..=cd.n_special_slots {
            if !matches!(slot, 1 | 2 | 3 | 5 | 7)
                && cd
                    .special_slot(slot)
                    .is_none_or(|h| h.iter().any(|b| *b != 0))
            {
                return Err(fail("unsupported nonzero special slot"));
            }
        }
    }
    Ok(sig)
}

#[test]
#[ignore = "requires original ARM64 CMS main and dylib, see runtime/start README"]
fn cms_refusal_reports_presence_without_authority() {
    extern crate std;
    let read = |name| std::fs::read(std::env::var_os(name).unwrap()).unwrap();
    let main = read("C03_CMS_MAIN");
    let dylib = read("C03_CMS_DYLIB");
    assert_eq!(macho::parse(&dylib).unwrap().kind, macho::Kind::Dylib);
    let mut report = Report::default();
    for (bytes, dependency) in [(&main, false), (&main, true), (&dylib, true)] {
        let mut local = Report::default();
        let target = if dependency { &mut local } else { &mut report };
        let result = Verified::check(bytes, "/input", target, dependency);
        assert!(matches!(
            result,
            Err(LoadError::Image {
                why: "unsupported signing profile",
                ..
            })
        ));
        if dependency {
            assert_eq!(local.entitlements, Some(bytes == &main));
        }
        assert_eq!(report.entitlements, Some(true));
        assert_eq!(
            (report.checked, report.compared, report.preflight_flags),
            (0, 0, 0)
        );
    }
    assert!(matches!(
        inspect_bundle_main(&dylib, "/lib", b"plist", b"resources"),
        Err(LoadError::Image {
            why: "expected CMS-signed executable",
            ..
        })
    ));
    let mut malformed = main;
    let offset = find_signature(&malformed).unwrap().offset as usize;
    malformed[offset] ^= 1;
    let mut unknown = Report::default();
    assert!(matches!(
        Verified::check(&malformed, "/bad", &mut unknown, false),
        Err(LoadError::Image {
            why: "signature parse",
            ..
        })
    ));
    assert_eq!(unknown.entitlements, None);
}
