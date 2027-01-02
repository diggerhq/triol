// SPDX-License-Identifier: Apache-2.0
//! Pure host preflight. Never create an address space or launch descriptor.
use tirol_codesign::{find_signature, Signature};
use tirol_link_plan::{Action, ErrorKind, Request};
use tirol_linker::{plan_aliases_with_function, LoadError, LARGE_VERIFIED_ALIAS_FIXUPS};
use tirol_start::{
    handoff, interp,
    launch::{EXIT_IMAGE, EXIT_SYMBOL},
    GuestStore, Kind,
};

const PAGE: u64 = 16384;
const COMBINE: &str = "/System/Library/Frameworks/Combine.framework/Versions/A/Combine";

fn main() {
    let mut store = GuestStore::large();
    let args: Vec<_> = std::env::args().skip(1).collect();
    assert_eq!(args.len() % 3, 0);
    let mut slides = Vec::new();
    let mut combine = None;
    for t in args.chunks_exact(3) {
        let name = t[0].as_str();
        let bytes = std::fs::read(&t[1]).unwrap();
        if name == "/usr/lib/dyld" {
            // C05 resolves this separately. The Python driver pins its bytes.
            store.add(name, Kind::Interpreter, bytes).unwrap();
            continue;
        }
        let range = find_signature(&bytes).unwrap_or_else(|e| panic!("{name} {e:?}"));
        Signature::parse(&bytes, range)
            .unwrap_or_else(|e| panic!("{name} {e:?}"))
            .verify_all_pages(&bytes)
            .unwrap_or_else(|e| panic!("{name} page {e}"));
        let slide = u64::from_str_radix(t[2].trim_start_matches("0x"), 16).unwrap();
        if name == COMBINE {
            combine = Some((bytes, slide));
            continue;
        }
        let kind = if slides.is_empty() {
            Kind::Executable
        } else {
            Kind::Dylib
        };
        slides.push((name, slide));
        store.add(name, kind, bytes).unwrap();
    }
    let main = slides[0].0;
    let missing = plan_aliases_with_function(
        &store,
        &Request {
            main,
            slides: &slides,
        },
        EXIT_IMAGE,
        EXIT_SYMBOL,
    );
    assert!(
        matches!(missing,Err(LoadError::Plan(ref e)) if e.kind==ErrorKind::MissingDylib && e.detail==COMBINE),
        "{:?}",
        missing.err()
    );
    let (bytes, slide) = combine.unwrap();
    store.add(COMBINE, Kind::Dylib, bytes).unwrap();
    slides.push((COMBINE, slide));
    let (plan, exit) = plan_aliases_with_function(
        &store,
        &Request {
            main,
            slides: &slides,
        },
        EXIT_IMAGE,
        EXIT_SYMBOL,
    )
    .unwrap();
    assert!(exit.is_some());
    assert_eq!(plan.images.len(), slides.len());
    assert!(plan.init_order.len() <= handoff::MAX_INIT);
    let dyld = interp::resolve(plan.dylinker.as_deref(), &store).unwrap();
    let interpreter = interp::shape(dyld)
        .unwrap()
        .segments
        .iter()
        .map(|s| s.2.div_ceil(PAGE))
        .sum::<u64>();
    let mapped = plan
        .images
        .iter()
        .flat_map(|i| &i.segments)
        .filter(|s| s.initprot != 0)
        .map(|s| s.vmsize.div_ceil(PAGE))
        .sum::<u64>();
    let weak = plan
        .fixups
        .iter()
        .filter(|f| {
            matches!(
                f.action,
                Action::Bind {
                    resolved: false,
                    ..
                }
            )
        })
        .count();
    let bytes = store.blob().len();
    let catalog = (bytes as u64).div_ceil(PAGE);
    // Default 256 KiB stack, one handoff and one initial TSD. Guard is unmapped.
    let pages = mapped + interpreter + catalog + 16 + 1 + 1;
    println!("images={} inits={} fixups={} cap={} unresolved_weak={} mapped={} dyld={} store_bytes={} store_pages={} total_pages={}",plan.images.len(),plan.init_order.len(),plan.fixups.len(),LARGE_VERIFIED_ALIAS_FIXUPS,weak,mapped,interpreter,bytes,catalog,pages);
}
